//! WhatsApp Business: a person's business profile for the info panel, and
//! our own profile and catalog for Settings > Business tools.
//!
//! Each request goes to whatsapp-rust on a task of its own and comes back as
//! `Command::BusinessAnswered`, which the worker hands on as an event. A
//! catalog's product pictures are downloaded small into the media cache
//! before the catalog is reported, so the window shows them from disk.
//! Nothing here is stored in the archive: a profile is asked again when the
//! panel next opens.

use super::*;
use crate::backend::BusinessAnswer;
use crate::model::{
    BusinessDay, BusinessFailure, BusinessProfileEdit, CatalogFailure, DayHours, Product,
};
use whatsapp_rust::{BusinessHourMode, CatalogOptions, DayOfWeek, ProductAvailability};

/// The most products shown from a catalog.
const CATALOG_LIMIT: u32 = 60;
/// The side, in pixels, product pictures are asked for and kept at.
const PRODUCT_PICTURE: u32 = 240;
/// The most bytes read for one product picture.
const PRODUCT_PICTURE_BYTES: u64 = 4 * 1024 * 1024;

impl Worker {
    /// Asks for the business profile of `chat`, a person or our own number.
    pub(super) fn fetch_business_profile(&mut self, chat: ChatId) {
        let chat = self.canonical_id(&chat);
        let Some(jid) = Self::jid_of(&chat) else {
            return self.business_answered(BusinessAnswer::Profile {
                chat,
                result: Err(BusinessFailure::Failed),
            });
        };
        let Some(client) = self.client.clone() else {
            return self.business_answered(BusinessAnswer::Profile {
                chat,
                result: Err(BusinessFailure::Offline),
            });
        };
        let commands = self.commands.clone();
        let waker = self.waker.clone();
        tokio::spawn(async move {
            let result = match client.get_business_profile(&jid).await {
                Ok(profile) => Ok(profile.map(|profile| profile_of(&profile))),
                Err(error) => {
                    tracing::warn!("could not read a business profile: {error}");
                    Err(BusinessFailure::Failed)
                }
            };
            let _ = commands.send(Command::BusinessAnswered(BusinessAnswer::Profile {
                chat,
                result,
            }));
            waker.wake();
        });
    }

    /// Writes our own business profile: every field replaces what is there.
    pub(super) fn save_business_profile(&mut self, edit: BusinessProfileEdit) {
        let Some(client) = self.client.clone() else {
            return self.business_answered(BusinessAnswer::Saved(Err(BusinessFailure::Offline)));
        };
        let commands = self.commands.clone();
        let waker = self.waker.clone();
        tokio::spawn(async move {
            let update = update_of(&edit);
            let result = client
                .business()
                .update_profile(&update)
                .await
                .map_err(|error| {
                    tracing::warn!("could not save the business profile: {error}");
                    BusinessFailure::Failed
                });
            let _ = commands.send(Command::BusinessAnswered(BusinessAnswer::Saved(result)));
            waker.wake();
        });
    }

    /// Asks for our own catalog, with each product's first picture.
    pub(super) fn fetch_catalog(&mut self) {
        let own = self.me_pn.as_deref().and_then(Self::jid_of);
        let lid = self.me_lid.as_deref().and_then(Self::jid_of);
        let (Some(client), Some(own)) = (self.client.clone(), own) else {
            return self.business_answered(BusinessAnswer::Catalog(Err(
                BusinessFailure::Offline.into()
            )));
        };
        let dir = self.dirs.media_cache_dir().join("catalog");
        let commands = self.commands.clone();
        let waker = self.waker.clone();
        tokio::spawn(async move {
            let result = own_catalog(&client, own, lid, dir).await;
            let _ = commands.send(Command::BusinessAnswered(BusinessAnswer::Catalog(result)));
            waker.wake();
        });
    }

    /// Hands a business answer on to the window.
    pub(super) fn business_answered(&mut self, answer: BusinessAnswer) {
        self.emit(match answer {
            BusinessAnswer::Profile { chat, result } => Event::BusinessProfile { chat, result },
            BusinessAnswer::Saved(result) => Event::BusinessProfileSaved(result),
            BusinessAnswer::Catalog(result) => Event::Catalog(result),
        });
    }
}

/// Our own catalog's first page, its pictures downloaded into `dir`.
///
/// WhatsApp's "no catalog" answer is believed only after the catalog was
/// asked for in each way other clients ask for it: under the privacy id as
/// well as the number, and for the number's own products alone.
async fn own_catalog(
    client: &Client,
    own: Jid,
    lid: Option<Jid>,
    dir: PathBuf,
) -> Result<Vec<Product>, CatalogFailure> {
    let options = CatalogOptions::default()
        .with_limit(CATALOG_LIMIT)
        .with_image_dimensions(PRODUCT_PICTURE, PRODUCT_PICTURE);
    let own_only = options.clone().with_allow_shop_source(false);
    let business = client.business();
    let mut read = business.get_catalog(&own, &options).await;
    let others = lid
        .iter()
        .map(|lid| (lid, &options))
        .chain([(&own, &own_only)]);
    for (jid, options) in others {
        if !read.as_ref().is_err_and(no_catalog) {
            break;
        }
        read = business.get_catalog(jid, options).await;
    }
    let listed = match read {
        Ok(catalog) => catalog.products,
        Err(error) if no_catalog(&error) => Vec::new(),
        Err(error) => {
            // The cause too: "IQ request failed" alone names no reason.
            let cause = std::error::Error::source(&error)
                .map(|cause| format!(" ({cause})"))
                .unwrap_or_default();
            let detail = format!("{error}{cause}");
            tracing::warn!("could not read the catalog: {detail}");
            return Err(CatalogFailure {
                failure: catalog_failure(&error),
                detail: Some(detail),
            });
        }
    };
    let products: Vec<(Product, Option<String>)> = listed.iter().map(product_of).collect();
    let pictures = tokio::task::spawn_blocking(move || {
        products
            .into_iter()
            .map(|(mut product, url)| {
                product.image = url.and_then(|url| product_picture(&dir, &url));
                product
            })
            .collect()
    })
    .await
    .map_err(|_| CatalogFailure::from(BusinessFailure::Failed))?;
    Ok(pictures)
}

/// The code WhatsApp's catalog service answers for a number that has no
/// catalog yet. It is an answer, not a failure: an empty catalog.
const NO_CATALOG: i64 = 2_498_052;

/// Whether a refused catalog read only says the number has no catalog.
fn no_catalog(error: &whatsapp_rust::BusinessError) -> bool {
    matches!(
        error,
        whatsapp_rust::BusinessError::CatalogGraphQl {
            code: Some(NO_CATALOG)
        }
    )
}

/// What a failed catalog read tells the person: whether to wait, to look at
/// the phone, or to look at the network.
fn catalog_failure(error: &whatsapp_rust::BusinessError) -> BusinessFailure {
    use whatsapp_rust::BusinessError as E;
    use whatsapp_rust::request::IqError;
    match error {
        E::OwnCatalogUnsupported => BusinessFailure::NotBusiness,
        E::CatalogOwnerRecoveryRequired => BusinessFailure::Recovery,
        E::CatalogTransport | E::CatalogHttp(_) => BusinessFailure::Unreachable,
        E::Request(IqError::Timeout | IqError::NotConnected) => BusinessFailure::Failed,
        // The nonce WhatsApp sends after the request never came.
        E::CatalogOwnerAuthentication {
            stage: "nonce notification",
        } => BusinessFailure::Failed,
        _ => BusinessFailure::Refused,
    }
}

/// Downloads a product picture once into `dir`, named by its address.
fn product_picture(dir: &Path, url: &str) -> Option<PathBuf> {
    if !url.starts_with("https://") {
        return None;
    }
    let name = format!(
        "{}.jpg",
        crate::backend::sticker_store::content_hash(url.as_bytes())
    );
    let path = dir.join(name);
    if path.exists() {
        return Some(path);
    }
    let bytes = crate::proxy::agent()
        .get(url)
        .call()
        .ok()?
        .body_mut()
        .with_config()
        .limit(PRODUCT_PICTURE_BYTES)
        .read_to_vec()
        .ok()?;
    let picture = image::load_from_memory(&bytes).ok()?;
    let picture = picture
        .thumbnail(PRODUCT_PICTURE, PRODUCT_PICTURE)
        .to_rgb8();
    std::fs::create_dir_all(dir).ok()?;
    picture.save(&path).ok()?;
    Some(path)
}

/// The library's profile as ours.
fn profile_of(profile: &whatsapp_rust::BusinessProfile) -> crate::model::BusinessProfile {
    let hours = profile
        .business_hours
        .business_config
        .iter()
        .flatten()
        .filter_map(|config| {
            let day = match config.day_of_week {
                DayOfWeek::Monday => 0,
                DayOfWeek::Tuesday => 1,
                DayOfWeek::Wednesday => 2,
                DayOfWeek::Thursday => 3,
                DayOfWeek::Friday => 4,
                DayOfWeek::Saturday => 5,
                DayOfWeek::Sunday => 6,
                DayOfWeek::Other(_) => return None,
            };
            let hours = match (&config.mode, config.open_time, config.close_time) {
                (BusinessHourMode::Open24H, ..) => DayHours::AllDay,
                (BusinessHourMode::AppointmentOnly, ..) => DayHours::ByAppointment,
                (BusinessHourMode::SpecificHours, Some(from), Some(until)) => {
                    DayHours::Open { from, until }
                }
                _ => return None,
            };
            Some(BusinessDay { day, hours })
        })
        .collect::<Vec<_>>();
    let mut hours = hours;
    hours.sort_by_key(|day| {
        (
            day.day,
            match day.hours {
                DayHours::Open { from, .. } => from,
                _ => 0,
            },
        )
    });
    crate::model::BusinessProfile {
        timezone: profile.business_hours.timezone.clone(),
        description: profile.description.trim().to_owned(),
        categories: profile
            .categories
            .iter()
            .map(|category| category.name.clone())
            .filter(|name| !name.trim().is_empty())
            .collect(),
        address: filled(profile.address.as_deref()),
        email: filled(profile.email.as_deref()),
        websites: profile
            .website
            .iter()
            .filter_map(|site| filled(Some(site)))
            .collect(),
        hours,
    }
}

/// A product as ours, with the address of its first picture.
fn product_of(product: &whatsapp_rust::Product) -> (Product, Option<String>) {
    let price = product
        .sale_price
        .as_ref()
        .map(|sale| &sale.price)
        .or(product.price.as_ref())
        .map(|price| crate::model::price(price.amount_1000, price.currency.as_deref()));
    let picture = product.images.first().and_then(|image| {
        image
            .request_image_url
            .clone()
            .or_else(|| image.original_image_url.clone())
    });
    (
        Product {
            id: product.id.clone(),
            name: filled(product.name.as_deref()).unwrap_or_default(),
            description: filled(product.description.as_deref()),
            price,
            image: None,
            url: filled(product.url.as_deref()),
            hidden: product.is_hidden == Some(true),
            out_of_stock: product.availability == Some(ProductAvailability::OutOfStock),
        },
        picture,
    )
}

/// What we write to our own profile, every field replacing what is there.
fn update_of(edit: &BusinessProfileEdit) -> whatsapp_rust::BusinessProfileUpdate {
    whatsapp_rust::BusinessProfileUpdate {
        description: Some(edit.description.trim().to_owned()),
        address: Some(edit.address.trim().to_owned()),
        email: Some(edit.email.trim().to_owned()),
        websites: Some(
            edit.websites
                .iter()
                .map(|site| site.trim().to_owned())
                .filter(|site| !site.is_empty())
                .take(whatsapp_rust::BUSINESS_PROFILE_MAX_WEBSITES)
                .collect(),
        ),
        ..Default::default()
    }
}

/// The text with its edges trimmed, when anything is left.
fn filled(text: Option<&str>) -> Option<String> {
    text.map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_failed_catalog_read_says_what_to_look_at() {
        use whatsapp_rust::BusinessError as E;
        use whatsapp_rust::request::IqError;
        let authentication = |stage| E::CatalogOwnerAuthentication { stage };
        for (error, failure) in [
            (E::OwnCatalogUnsupported, BusinessFailure::NotBusiness),
            (E::CatalogOwnerRecoveryRequired, BusinessFailure::Recovery),
            (E::CatalogTransport, BusinessFailure::Unreachable),
            (E::Request(IqError::Timeout), BusinessFailure::Failed),
            (
                authentication("nonce notification"),
                BusinessFailure::Failed,
            ),
            (authentication("nonce request"), BusinessFailure::Refused),
            (
                E::CatalogGraphQl { code: Some(190) },
                BusinessFailure::Refused,
            ),
        ] {
            assert_eq!(catalog_failure(&error), failure, "{error}");
        }
    }

    /// WhatsApp's "no catalog" answer is an empty catalog; any other
    /// refusal, an expired token included, stays a failure.
    #[test]
    fn a_number_without_a_catalog_is_not_a_failure() {
        use whatsapp_rust::BusinessError as E;
        assert!(no_catalog(&E::CatalogGraphQl {
            code: Some(2_498_052)
        }));
        for other in [
            E::CatalogGraphQl { code: Some(190) },
            E::CatalogGraphQl { code: None },
            E::CatalogTransport,
        ] {
            assert!(!no_catalog(&other), "{other}");
        }
    }

    #[test]
    fn a_profile_keeps_its_open_days_in_order_and_drops_blanks() {
        let mut profile = whatsapp_rust::BusinessProfile::default();
        profile.description = "  Fresh bread  ".into();
        profile.address = Some(" ".into());
        profile.website = vec!["https://example.com".into(), String::new()];
        profile.business_hours.business_config = Some(vec![
            whatsapp_rust::BusinessHoursConfig::new(DayOfWeek::Sunday, BusinessHourMode::Open24H),
            whatsapp_rust::BusinessHoursConfig::with_hours(
                DayOfWeek::Monday,
                BusinessHourMode::SpecificHours,
                13 * 60,
                17 * 60,
            ),
            whatsapp_rust::BusinessHoursConfig::with_hours(
                DayOfWeek::Monday,
                BusinessHourMode::SpecificHours,
                8 * 60,
                12 * 60,
            ),
            whatsapp_rust::BusinessHoursConfig::new(
                DayOfWeek::Other("hol".into()),
                BusinessHourMode::Open24H,
            ),
        ]);
        let ours = profile_of(&profile);
        assert_eq!(ours.description, "Fresh bread");
        assert_eq!(ours.address, None);
        assert_eq!(ours.websites, vec!["https://example.com".to_owned()]);
        assert_eq!(
            ours.hours,
            vec![
                BusinessDay {
                    day: 0,
                    hours: DayHours::Open {
                        from: 480,
                        until: 720
                    }
                },
                BusinessDay {
                    day: 0,
                    hours: DayHours::Open {
                        from: 780,
                        until: 1020
                    }
                },
                BusinessDay {
                    day: 6,
                    hours: DayHours::AllDay
                },
            ]
        );
    }

    #[test]
    fn an_edit_replaces_every_field_and_keeps_two_websites() {
        let update = update_of(&BusinessProfileEdit {
            description: " Open late ".into(),
            address: String::new(),
            email: "shop@example.com".into(),
            websites: vec![
                " https://a.example ".into(),
                String::new(),
                "https://b.example".into(),
                "https://c.example".into(),
            ],
        });
        assert_eq!(update.description.as_deref(), Some("Open late"));
        assert_eq!(update.address.as_deref(), Some(""));
        assert_eq!(
            update.websites,
            Some(vec![
                "https://a.example".to_owned(),
                "https://b.example".to_owned()
            ])
        );
        assert_eq!(update.categories, None);
    }
}
