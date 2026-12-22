//! WhatsApp Business in the window: a business's profile in a person's info
//! panel, and on Settings > Business tools our own number's profile (shown,
//! and edited in place) and its catalog.
//!
//! A profile is asked for once a session, the first time it is drawn
//! (`Command::FetchBusinessProfile`); a number that is no business answers
//! with nothing and shows nothing. Saving our own profile asks for it again,
//! so what is shown is what WhatsApp kept. The catalog is asked for when
//! View catalog is pressed. Nothing here is automated: every change is one
//! the person makes by hand.

use std::cell::RefCell;
use std::collections::{HashMap, HashSet};

use gpui::AppContext as _;
use gpui::prelude::FluentBuilder as _;
use gpui::{
    AnyElement, ClickEvent, Context, Entity, FontWeight, InteractiveElement as _, IntoElement,
    ObjectFit, ParentElement, SharedString, StatefulInteractiveElement as _, Styled,
    StyledImage as _, Subscription, Window, div, img,
};
use gpui_component::input::{Input, InputEvent, InputState, Textarea, TextareaState};
use gpui_component::{h_flex, v_flex};
use gpui_kit_assets::IconName;

use chirpy_core::backend::{Command, Event, LinkStatus};
use chirpy_core::i18n::Locale;
use chirpy_core::model::{
    AccountId, BusinessDay, BusinessFailure, BusinessProfile, BusinessProfileEdit, CatalogFailure,
    DayHours, OpenNow, Product, clock,
};
use chirpy_core::store::ChatKey;

use crate::number_settings::limited_input;
use crate::scale::px;
use crate::shell::{Overlay, Shell};
use crate::theme::{Tokens, size};
use crate::widgets::{Look, button, icon_of, translated};

/// WhatsApp Business's limits, in characters.
const DESCRIPTION_LIMIT: usize = 512;
const LINE_LIMIT: usize = 256;

/// What the window knows of business profiles and catalogs.
#[derive(Default)]
pub(crate) struct Business {
    /// Profiles asked for this session, so each is asked once.
    asked: RefCell<HashSet<ChatKey>>,
    /// What WhatsApp answered, `None` for a number that is no business.
    profiles: HashMap<ChatKey, Result<Option<BusinessProfile>, BusinessFailure>>,
    /// Our own profile being edited.
    form: Option<ProfileForm>,
    /// A save on its way.
    saving: bool,
    /// Our own catalog, once asked for: `None` while it loads.
    catalogs: HashMap<AccountId, Option<Result<Vec<Product>, CatalogFailure>>>,
    /// The profiles whose whole week of hours is unfolded.
    week_shown: HashSet<ChatKey>,
    /// The Catalog page: the number whose catalog it shows, and the product
    /// open beside the list.
    page: Option<AccountId>,
    product: Option<String>,
}

/// The fields of our own profile while it is edited.
struct ProfileForm {
    account: AccountId,
    description: Entity<TextareaState>,
    address: Entity<InputState>,
    email: Entity<InputState>,
    websites: [Entity<InputState>; 2],
    _subscriptions: Vec<Subscription>,
}

impl Business {
    /// Takes `answer` as what WhatsApp said about `key`.
    fn file(&mut self, key: ChatKey, answer: Result<Option<BusinessProfile>, BusinessFailure>) {
        self.profiles.insert(key, answer);
    }

    /// Forgets `key`'s profile, so the next drawing asks again.
    fn forget(&mut self, key: &ChatKey) {
        self.profiles.remove(key);
        self.asked.get_mut().remove(key);
    }
}

impl Shell {
    /// What is known of `key`'s business profile, asking WhatsApp the first
    /// time: `None` until it answers.
    fn business_answer(
        &self,
        key: &ChatKey,
    ) -> Option<&Result<Option<BusinessProfile>, BusinessFailure>> {
        if let Some(answer) = self.business.profiles.get(key) {
            return Some(answer);
        }
        if self.business.asked.borrow_mut().insert(key.clone()) {
            self.manager.send(
                &key.account,
                Command::FetchBusinessProfile(key.chat.clone()),
            );
        }
        None
    }

    /// Our own number as a chat key, to ask for its own profile.
    fn own_key(&self, account: &AccountId) -> Option<ChatKey> {
        let me = self.manager.store().account(account)?.me.clone()?;
        Some(ChatKey::new(account.clone(), me))
    }

    /// Takes the worker's business answers.
    pub(crate) fn follow_business(
        &mut self,
        account: &AccountId,
        event: &Event,
        cx: &mut Context<Self>,
    ) {
        match event {
            Event::BusinessProfile { chat, result } => {
                self.business
                    .file(ChatKey::new(account.clone(), chat.clone()), result.clone());
            }
            Event::BusinessProfileSaved(result) => {
                self.business.saving = false;
                match result {
                    Ok(()) => {
                        self.business.form = None;
                        if let Some(own) = self.own_key(account) {
                            self.business.forget(&own);
                        }
                        self.toast(translated(self.locale, "Business profile saved."), cx);
                    }
                    Err(failure) => {
                        let said = failure_text(self.locale, *failure);
                        self.toast(said, cx);
                    }
                }
            }
            Event::Catalog(result) => {
                self.business
                    .catalogs
                    .insert(account.clone(), Some(result.clone()));
            }
            _ => return,
        }
        cx.notify();
    }

    /// The business part of a person's info panel, when they are a business.
    pub(crate) fn business_info(
        &self,
        key: &ChatKey,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let Ok(Some(profile)) = self.business_answer(key)? else {
            return None;
        };
        let hours = self.business_hours(key, profile, tokens, cx);
        Some(
            v_flex()
                .w_full()
                .gap(px(6.))
                .pt(px(8.))
                .pb(px(12.))
                .px(px(8.))
                .child(
                    h_flex()
                        .gap(px(6.))
                        .text_size(size::meta())
                        .text_color(tokens.muted_foreground)
                        .child(icon_of(IconName::Briefcase, tokens.muted_foreground))
                        .child(translated(self.locale, "Business account")),
                )
                .child(profile_details(profile, hours, tokens))
                .into_any_element(),
        )
    }

    /// A business's hours folded to where today stands ("Open now ·
    /// closes 17:00"), its whole week under it once clicked, today's in
    /// bold. Nothing when it lists no hours.
    fn business_hours(
        &self,
        key: &ChatKey,
        profile: &BusinessProfile,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let locale = self.locale;
        let at = chirpy_core::util::now();
        let now = profile.open_now(at)?;
        let today = profile.clock_at(at).map(|(day, _)| day);
        let at_time = |text: SharedString, minute: u32| {
            SharedString::from(chirpy_core::i18n::fill(&text, &[("time", &clock(minute))]))
        };
        let (state, color) = match now {
            OpenNow::AllDay => (translated(locale, "Open 24 hours"), tokens.accent),
            OpenNow::ByAppointment => {
                (translated(locale, "By appointment only"), tokens.foreground)
            }
            OpenNow::OpenUntil(until) => (
                at_time(translated(locale, "Open now · closes {time}"), until),
                tokens.accent,
            ),
            OpenNow::OpensAt(from) => (
                at_time(translated(locale, "Closed now · opens {time}"), from),
                tokens.danger,
            ),
            OpenNow::ClosedToday => (translated(locale, "Closed today"), tokens.danger),
        };
        let unfolded = self.business.week_shown.contains(key);
        let toggle = key.clone();
        Some(
            v_flex()
                .gap(px(4.))
                .child(
                    h_flex()
                        .id(SharedString::from(format!(
                            "business-hours-{}-{}",
                            key.account.as_str(),
                            key.chat
                        )))
                        .gap(px(8.))
                        .cursor_pointer()
                        .child(icon_of(IconName::Clock, tokens.muted_foreground))
                        .child(div().flex_1().min_w_0().text_color(color).child(state))
                        .child(icon_of(
                            if unfolded {
                                IconName::ChevronUp
                            } else {
                                IconName::ChevronDown
                            },
                            tokens.muted_foreground,
                        ))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            let shown = &mut this.business.week_shown;
                            if !shown.remove(&toggle) {
                                shown.insert(toggle.clone());
                            }
                            cx.notify();
                        })),
                )
                .when(unfolded, |column| {
                    column.child(v_flex().pl(px(24.)).gap(px(2.)).children(
                        week(&profile.hours).into_iter().map(|(day, hours)| {
                            h_flex()
                                .gap(px(8.))
                                .when(today == Some(day), |row| {
                                    row.font_weight(FontWeight::SEMIBOLD)
                                })
                                .child(div().w(px(110.)).child(day_name(locale, day)))
                                .child(
                                    div()
                                        .text_color(tokens.muted_foreground)
                                        .child(hours_text(locale, &hours)),
                                )
                        }),
                    ))
                })
                .into_any_element(),
        )
    }

    /// Makes the profile form, filled with what our profile says now.
    fn edit_business_profile(
        &mut self,
        account: AccountId,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let profile = self
            .own_key(&account)
            .and_then(|own| self.business.profiles.get(&own).cloned())
            .and_then(Result::ok)
            .flatten()
            .unwrap_or_default();
        let locale = self.locale;
        let save = |this: &mut Shell, cx: &mut Context<Shell>| this.save_business_profile(cx);
        let mut subscriptions = Vec::new();
        // The description runs to several lines, so it gets a box that
        // grows with it; Enter there starts a line rather than saving.
        let description = cx.new(|cx| {
            TextareaState::new(window, cx)
                .auto_grow(3, 8)
                .placeholder(translated(locale, "Description"))
                .default_value(profile.description.clone())
        });
        subscriptions.push(cx.subscribe_in(
            &description,
            window,
            |_, state, event: &InputEvent, window, cx| {
                if let InputEvent::Change = event {
                    let value = state.read(cx).value();
                    if value.chars().count() > DESCRIPTION_LIMIT {
                        let cut: String = value.chars().take(DESCRIPTION_LIMIT).collect();
                        state.update(cx, |field, cx| field.set_value(cut, window, cx));
                    }
                }
            },
        ));
        let mut field = |text: String, limit: usize, hint: SharedString| {
            let (input, subscription) = limited_input(text, limit, Some(hint), save, window, cx);
            subscriptions.push(subscription);
            input
        };
        let address = field(
            profile.address.clone().unwrap_or_default(),
            LINE_LIMIT,
            translated(locale, "Address"),
        );
        let email = field(
            profile.email.clone().unwrap_or_default(),
            LINE_LIMIT,
            translated(locale, "Email"),
        );
        let site = |index: usize| profile.websites.get(index).cloned().unwrap_or_default();
        let websites = [
            field(site(0), LINE_LIMIT, translated(locale, "Website")),
            field(site(1), LINE_LIMIT, translated(locale, "Website")),
        ];
        self.business.form = Some(ProfileForm {
            account,
            description,
            address,
            email,
            websites,
            _subscriptions: subscriptions,
        });
        cx.notify();
    }

    /// Sends what the form holds as our whole profile.
    fn save_business_profile(&mut self, cx: &mut Context<Self>) {
        let Some(form) = &self.business.form else {
            return;
        };
        if self.business.saving {
            return;
        }
        let value = |field: &Entity<InputState>| field.read(cx).value().trim().to_owned();
        let edit = BusinessProfileEdit {
            description: form.description.read(cx).value().trim().to_owned(),
            address: value(&form.address),
            email: value(&form.email),
            websites: form.websites.iter().map(value).collect(),
        };
        let account = form.account.clone();
        self.business.saving = true;
        self.manager
            .send(&account, Command::SaveBusinessProfile(edit));
        cx.notify();
    }

    /// Settings > Business tools: our number's business profile and catalog.
    pub(crate) fn business_section(
        &self,
        account: &AccountId,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let locale = self.locale;
        let note = |text: SharedString| {
            div()
                .text_size(size::meta())
                .text_color(tokens.muted_foreground)
                .child(text)
        };
        let title = |text: SharedString| crate::settings::heading(text, tokens);
        let labelled = |label: SharedString, field: AnyElement| {
            v_flex()
                .gap(px(2.))
                .pt(px(4.))
                .child(
                    div()
                        .text_size(size::meta())
                        .text_color(tokens.muted_foreground)
                        .child(label),
                )
                .child(field)
        };
        let Some(own) = self.own_key(account) else {
            return note(translated(locale, "Loading…")).into_any_element();
        };
        let column = v_flex()
            .gap(px(8.))
            .child(title(translated(locale, "Business profile")));
        let profile = match self.business_answer(&own) {
            None => {
                return column
                    .child(note(translated(locale, "Loading…")))
                    .into_any_element();
            }
            Some(Err(failure)) => {
                return column
                    .child(note(failure_text(locale, *failure)))
                    .into_any_element();
            }
            Some(Ok(None)) => {
                return column
                    .child(note(failure_text(locale, BusinessFailure::NotBusiness)))
                    .into_any_element();
            }
            Some(Ok(Some(profile))) => profile,
        };
        let form = self
            .business
            .form
            .as_ref()
            .filter(|form| &form.account == account);
        let column = match form {
            Some(form) => column.child(
                v_flex()
                    .gap(px(6.))
                    .child(labelled(
                        translated(locale, "Description"),
                        Textarea::new(&form.description).into_any_element(),
                    ))
                    .child(labelled(
                        translated(locale, "Address"),
                        Input::new(&form.address).into_any_element(),
                    ))
                    .child(labelled(
                        translated(locale, "Email"),
                        Input::new(&form.email).into_any_element(),
                    ))
                    .child(labelled(
                        translated(locale, "Websites"),
                        Input::new(&form.websites[0]).into_any_element(),
                    ))
                    .child(Input::new(&form.websites[1]))
                    .child(
                        h_flex()
                            .gap(px(8.))
                            .child(div().flex_1())
                            .child(
                                button(
                                    "business-cancel",
                                    translated(locale, "Cancel"),
                                    Look::Plain,
                                    tokens,
                                )
                                .on_click(cx.listener(
                                    |this, _: &ClickEvent, _, cx| {
                                        this.business.form = None;
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                button(
                                    "business-save",
                                    translated(locale, "Save"),
                                    Look::Primary,
                                    tokens,
                                )
                                .when(self.business.saving, |it| it.opacity(0.6))
                                .on_click(cx.listener(
                                    |this, _: &ClickEvent, _, cx| this.save_business_profile(cx),
                                )),
                            ),
                    ),
            ),
            None => {
                let edit_account = account.clone();
                let hours = self.business_hours(&own, profile, tokens, cx);
                column.child(profile_details(profile, hours, tokens)).child(
                    h_flex().child(
                        button(
                            "business-edit",
                            translated(locale, "Edit"),
                            Look::Plain,
                            tokens,
                        )
                        .on_click(cx.listener(
                            move |this, _: &ClickEvent, window, cx| {
                                this.edit_business_profile(edit_account.clone(), window, cx)
                            },
                        )),
                    ),
                )
            }
        };
        // The catalog is a page of the sidebar; this is a way to it.
        let shown = account.clone();
        column
            .child(div().h(px(8.)))
            .child(title(translated(locale, "Catalog")))
            .child(
                h_flex().child(
                    button(
                        "business-catalog",
                        translated(locale, "View catalog"),
                        Look::Plain,
                        tokens,
                    )
                    .on_click(cx.listener(
                        move |this, _: &ClickEvent, _, cx| {
                            this.open_catalog(Some(shown.clone()), cx)
                        },
                    )),
                ),
            )
            .into_any_element()
    }

    /// The linked numbers that are WhatsApp Business accounts, in the
    /// sidebar's order. Each connected number is asked once a session, the
    /// question Settings asks.
    pub(crate) fn business_numbers(&self) -> Vec<AccountId> {
        self.manager
            .roster()
            .shown()
            .filter(|profile| {
                let Some(own) = self.own_key(&profile.id) else {
                    return false;
                };
                let connected = self
                    .store()
                    .account(&profile.id)
                    .is_some_and(|state| state.link == LinkStatus::Connected);
                // A number that is away is not asked: it would answer that it
                // is away, and that answer would be kept as the last word.
                let answer = if connected {
                    self.business_answer(&own)
                } else {
                    self.business.profiles.get(&own)
                };
                matches!(answer, Some(Ok(Some(_))))
            })
            .map(|profile| profile.id.clone())
            .collect()
    }

    /// Opens the Catalog page on `account`, else on the number it showed
    /// last, else on the first business number, and reads that catalog if it
    /// has not been read this session.
    pub(crate) fn open_catalog(&mut self, account: Option<AccountId>, cx: &mut Context<Self>) {
        let numbers = self.business_numbers();
        let last = self
            .business
            .page
            .take()
            .filter(|last| numbers.contains(last));
        let shown = account.or(last).or_else(|| numbers.first().cloned());
        if let Some(account) = &shown
            && !self.business.catalogs.contains_key(account)
        {
            self.fetch_catalog(account);
        }
        self.business.page = shown;
        self.business.product = None;
        self.overlay = Some(Overlay::Catalog);
        cx.notify();
    }

    fn fetch_catalog(&mut self, account: &AccountId) {
        self.business.catalogs.insert(account.clone(), None);
        self.manager.send(account, Command::FetchCatalog);
    }

    /// The Catalog page's column: the number's products, one of which opens
    /// beside it.
    pub(crate) fn catalog_panel(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let locale = self.locale;
        let note = |text: SharedString| {
            div()
                .text_size(size::meta())
                .text_color(tokens.muted_foreground)
                .child(text)
        };
        let account = self.business.page.as_ref();
        let read = account.and_then(|account| self.business.catalogs.get(account));
        let loading = matches!(read, Some(None));
        // Reads the catalog, the first time or again.
        let ask = |id: &'static str, label: SharedString, cx: &mut Context<Self>| {
            button(id, label, Look::Plain, tokens).on_click(cx.listener(
                |this, _: &ClickEvent, _, cx| {
                    if let Some(account) = this.business.page.clone() {
                        this.fetch_catalog(&account);
                        this.business.product = None;
                    }
                    cx.notify();
                },
            ))
        };
        let numbers = self.business_numbers();
        let head = h_flex()
            .pb(px(8.))
            .items_center()
            .child(
                div()
                    .flex_1()
                    .text_size(size::title())
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(translated(locale, "Catalog")),
            )
            .when(matches!(read, Some(Some(Ok(_)))), |row| {
                row.child(ask("catalog-refresh", translated(locale, "Refresh"), cx))
            });
        // Whose catalog, when more than one number has one.
        let chips = (numbers.len() > 1).then(|| {
            h_flex()
                .id("catalog-numbers")
                .gap(px(4.))
                .pb(px(8.))
                .overflow_x_scroll()
                .children(
                    self.manager
                        .roster()
                        .shown()
                        .filter(|profile| numbers.contains(&profile.id))
                        .map(|profile| {
                            let chosen = profile.id.clone();
                            div()
                                .id(SharedString::from(format!("catalog-number-{}", profile.id)))
                                .flex_shrink_0()
                                .p(px(2.))
                                .rounded_full()
                                .cursor_pointer()
                                .when(account == Some(&profile.id), |chip| {
                                    chip.bg(tokens.selected)
                                })
                                .hover(|style| style.bg(tokens.muted))
                                .child(crate::widgets::account_chip(
                                    self.account_name(profile),
                                    tokens.tint(profile.tint),
                                    tokens,
                                ))
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    this.open_catalog(Some(chosen.clone()), cx)
                                }))
                        }),
                )
        });
        let body = match read {
            _ if account.is_none() => {
                note(failure_text(locale, BusinessFailure::NotBusiness)).into_any_element()
            }
            None => h_flex()
                .child(ask("catalog-read", translated(locale, "View catalog"), cx))
                .into_any_element(),
            Some(None) => note(translated(locale, "Loading…")).into_any_element(),
            // What to do about it, the library's own words for what failed,
            // which a bug report needs, and a way to ask again.
            Some(Some(Err(failed))) => v_flex()
                .gap(px(8.))
                .child(note(failure_text(locale, failed.failure)))
                .when_some(failed.detail.clone(), |column, detail| {
                    column.child(note(detail.into()))
                })
                .child(h_flex().child(ask("catalog-again", translated(locale, "Try again"), cx)))
                .into_any_element(),
            Some(Some(Ok(products))) if products.is_empty() => {
                note(translated(locale, "No products in the catalog yet.")).into_any_element()
            }
            Some(Some(Ok(products))) => v_flex()
                .gap(px(2.))
                .children(products.iter().enumerate().map(|(index, product)| {
                    let id = product.id.clone();
                    let open = self.business.product.as_ref() == Some(&product.id);
                    div()
                        .id(("catalog-product", index))
                        .rounded(size::radius())
                        .cursor_pointer()
                        .when(open, |row| row.bg(tokens.selected))
                        .hover(|style| style.bg(tokens.muted))
                        .child(self.with_images(product_row(locale, product, tokens)))
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.business.product = Some(id.clone());
                            cx.notify();
                        }))
                }))
                .into_any_element(),
        };
        v_flex()
            .gap(px(4.))
            .child(head)
            .children(chips)
            .child(body)
            .when(!loading && account.is_some(), |column| {
                column.child(div().pt(px(12.)).child(note(translated(
                    locale,
                    "Products are added and changed in the WhatsApp Business app.",
                ))))
            })
            .into_any_element()
    }

    /// Beside the Catalog page's column: the product picked there, whole.
    pub(crate) fn catalog_stage(&self, tokens: &Tokens) -> AnyElement {
        let locale = self.locale;
        let product = self.business.page.as_ref().and_then(|account| {
            let products = self
                .business
                .catalogs
                .get(account)?
                .as_ref()?
                .as_ref()
                .ok()?;
            let open = self.business.product.as_ref()?;
            products.iter().find(|product| &product.id == open)
        });
        let Some(product) = product else {
            return div()
                .flex_1()
                .min_w_0()
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .text_color(tokens.muted_foreground)
                .child(translated(locale, "Choose a product to see it here."))
                .into_any_element();
        };
        let tag = |text: SharedString| {
            div()
                .px(px(6.))
                .rounded(px(4.))
                .bg(tokens.muted)
                .text_size(size::meta())
                .text_color(tokens.muted_foreground)
                .child(text)
        };
        let picture = product.image.clone().map(|path| {
            self.with_images(
                img(path)
                    .size(px(240.))
                    .rounded(size::radius())
                    .object_fit(ObjectFit::Cover),
            )
        });
        let site = product.url.clone().map(|url| {
            let shown: SharedString = url.clone().into();
            h_flex()
                .id("catalog-product-site")
                .gap(px(8.))
                .cursor_pointer()
                .child(icon_of(IconName::Globe, tokens.muted_foreground))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(tokens.accent)
                        .child(shown),
                )
                .on_click(move |_: &ClickEvent, window, cx| {
                    crate::invite::open_url(&url, window, cx)
                })
        });
        div()
            .id("catalog-stage")
            .flex_1()
            .min_w_0()
            .h_full()
            .overflow_y_scroll()
            .flex()
            .justify_center()
            .child(
                v_flex()
                    .w_full()
                    .max_w(px(560.))
                    .p(px(24.))
                    .gap(px(8.))
                    .children(picture.map(|picture| div().w(px(240.)).pb(px(8.)).child(picture)))
                    .child(
                        div()
                            .text_size(size::title())
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(product.name.clone()),
                    )
                    .children(product.price.clone())
                    .when(product.hidden || product.out_of_stock, |column| {
                        column.child(
                            h_flex()
                                .gap(px(4.))
                                .when(product.hidden, |row| {
                                    row.child(tag(translated(locale, "Hidden")))
                                })
                                .when(product.out_of_stock, |row| {
                                    row.child(tag(translated(locale, "Out of stock")))
                                }),
                        )
                    })
                    .children(product.description.clone().map(|about| {
                        div()
                            .pt(px(4.))
                            .text_color(tokens.muted_foreground)
                            .child(about)
                    }))
                    .children(site),
            )
            .into_any_element()
    }
}

/// A profile's details: what it says, its category, address, hours, email
/// and websites, each on its own row.
fn profile_details(
    profile: &BusinessProfile,
    hours: Option<AnyElement>,
    tokens: &Tokens,
) -> AnyElement {
    let row = |icon: IconName, text: SharedString| {
        h_flex()
            .gap(px(8.))
            .items_start()
            .child(icon_of(icon, tokens.muted_foreground))
            .child(div().flex_1().min_w_0().child(text))
    };
    v_flex()
        .w_full()
        .gap(px(8.))
        .when(!profile.description.is_empty(), |column| {
            column.child(div().child(profile.description.clone()))
        })
        .when(!profile.categories.is_empty(), |column| {
            column.child(row(IconName::Store, profile.categories.join(", ").into()))
        })
        .when_some(profile.address.clone(), |column, address| {
            column.child(row(IconName::MapPin, address.into()))
        })
        .children(hours)
        .when_some(profile.email.clone(), |column, email| {
            column.child(row(IconName::Mail, email.into()))
        })
        .children(profile.websites.iter().enumerate().map(|(index, site)| {
            let url = if site.starts_with("http://") || site.starts_with("https://") {
                site.clone()
            } else {
                format!("https://{site}")
            };
            h_flex()
                .id(("business-site", index))
                .gap(px(8.))
                .cursor_pointer()
                .child(icon_of(IconName::Globe, tokens.muted_foreground))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(tokens.accent)
                        .child(site.clone()),
                )
                .on_click(move |_: &ClickEvent, window, cx| {
                    crate::invite::open_url(&url, window, cx)
                })
        }))
        .into_any_element()
}

/// Every day of the week from Monday with its hours; a day with none is
/// closed.
fn week(days: &[BusinessDay]) -> Vec<(u8, Vec<DayHours>)> {
    (0..7)
        .map(|day| {
            let hours = days
                .iter()
                .filter(|open| open.day == day)
                .map(|open| open.hours)
                .collect();
            (day, hours)
        })
        .collect()
}

fn day_name(locale: Locale, day: u8) -> SharedString {
    match day {
        0 => translated(locale, "Monday"),
        1 => translated(locale, "Tuesday"),
        2 => translated(locale, "Wednesday"),
        3 => translated(locale, "Thursday"),
        4 => translated(locale, "Friday"),
        5 => translated(locale, "Saturday"),
        _ => translated(locale, "Sunday"),
    }
}

/// A day's hours as the profile shows them.
fn hours_text(locale: Locale, hours: &[DayHours]) -> SharedString {
    if hours.is_empty() {
        return translated(locale, "Closed");
    }
    if hours.contains(&DayHours::AllDay) {
        return translated(locale, "Open 24 hours");
    }
    if hours.contains(&DayHours::ByAppointment) {
        return translated(locale, "By appointment only");
    }
    hours
        .iter()
        .filter_map(|hours| match hours {
            DayHours::Open { from, until } => Some(format!("{}–{}", clock(*from), clock(*until))),
            _ => None,
        })
        .collect::<Vec<_>>()
        .join(", ")
        .into()
}

/// One product: its picture, name, price, a line of what it says, and
/// whether customers can see it or buy it.
fn product_row(locale: Locale, product: &Product, tokens: &Tokens) -> AnyElement {
    let picture = match &product.image {
        Some(path) => img(path.clone())
            .size(px(56.))
            .rounded(size::radius())
            .object_fit(ObjectFit::Cover)
            .into_any_element(),
        None => div()
            .size(px(56.))
            .rounded(size::radius())
            .bg(tokens.muted)
            .flex()
            .items_center()
            .justify_center()
            .child(icon_of(IconName::ShoppingBag, tokens.muted_foreground))
            .into_any_element(),
    };
    let tag = |text: SharedString| {
        div()
            .px(px(6.))
            .rounded(px(4.))
            .bg(tokens.muted)
            .text_size(size::meta())
            .text_color(tokens.muted_foreground)
            .child(text)
    };
    h_flex()
        .gap(px(12.))
        .p(px(6.))
        .rounded(size::radius())
        .child(picture)
        .child(
            v_flex()
                .flex_1()
                .min_w_0()
                .gap(px(2.))
                .child(
                    div()
                        .font_weight(FontWeight::MEDIUM)
                        .truncate()
                        .child(product.name.clone()),
                )
                .when_some(product.price.clone(), |column, price| {
                    column.child(div().text_size(size::meta()).child(price))
                })
                .when_some(product.description.clone(), |column, about| {
                    column.child(
                        div()
                            .text_size(size::meta())
                            .text_color(tokens.muted_foreground)
                            .truncate()
                            .child(about),
                    )
                })
                .when(product.hidden || product.out_of_stock, |column| {
                    column.child(
                        h_flex()
                            .gap(px(4.))
                            .when(product.hidden, |row| {
                                row.child(tag(translated(locale, "Hidden")))
                            })
                            .when(product.out_of_stock, |row| {
                                row.child(tag(translated(locale, "Out of stock")))
                            }),
                    )
                }),
        )
        .into_any_element()
}

/// What a failed business request says.
fn failure_text(locale: Locale, failure: BusinessFailure) -> SharedString {
    match failure {
        BusinessFailure::Offline => translated(
            locale,
            "This number is not connected right now. Try again once it is online.",
        ),
        BusinessFailure::NotBusiness => translated(
            locale,
            "This number is not a WhatsApp Business account. A business profile and catalog are set up in the WhatsApp Business app.",
        ),
        BusinessFailure::Failed => translated(locale, "WhatsApp did not answer. Try again later."),
        BusinessFailure::Refused => translated(
            locale,
            "WhatsApp refused this request. The line below names the step that failed.",
        ),
        BusinessFailure::Recovery => translated(
            locale,
            "WhatsApp wants this account recovered first. Open WhatsApp Business on the phone, follow what it asks, then try again.",
        ),
        BusinessFailure::Unreachable => translated(
            locale,
            "Could not reach Meta's catalog service. Check the connection or the proxy, then try again.",
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_week_lists_every_day_and_reads_its_hours() {
        let days = [
            BusinessDay {
                day: 0,
                hours: DayHours::Open {
                    from: 8 * 60,
                    until: 12 * 60,
                },
            },
            BusinessDay {
                day: 0,
                hours: DayHours::Open {
                    from: 13 * 60,
                    until: 17 * 60 + 30,
                },
            },
            BusinessDay {
                day: 6,
                hours: DayHours::AllDay,
            },
        ];
        let week = week(&days);
        assert_eq!(week.len(), 7);
        let locale = Locale::English;
        assert_eq!(
            hours_text(locale, &week[0].1).as_ref(),
            "08:00–12:00, 13:00–17:30"
        );
        assert_eq!(hours_text(locale, &week[1].1).as_ref(), "Closed");
        assert_eq!(hours_text(locale, &week[6].1).as_ref(), "Open 24 hours");
    }
}
