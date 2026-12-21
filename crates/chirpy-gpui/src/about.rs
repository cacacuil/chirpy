//! About Chirpy: the version this copy is, who makes it, what it is built
//! on, and where its source, release notes, licence and notices are.
//!
//! Opened from Settings, the command palette and, on macOS, the application
//! menu. It reads nothing from the network: an update appears here only when
//! the daily check the person turned on has found one.

use std::sync::{Arc, LazyLock};

use gpui::{
    AnyElement, ClickEvent, ClipboardItem, Context, FontWeight, Image, ImageFormat,
    InteractiveElement, IntoElement, ObjectFit, ParentElement, SharedString,
    StatefulInteractiveElement as _, Styled, StyledImage as _, Window, div, img,
};
use gpui_component::{h_flex, v_flex};
use gpui_kit_assets::IconName;

use crate::scale::px;
use crate::shell::{Overlay, Shell};
use crate::theme::{Tokens, size};
use crate::widgets::{Look, Reachable as _, button, icon_of, translated};

/// The repository the source, releases and issues live in.
const REPOSITORY: &str = env!("CARGO_PKG_REPOSITORY");

/// The app's icon, drawn from the same picture the packages install.
static ICON: LazyLock<Arc<Image>> = LazyLock::new(|| {
    Arc::new(Image::from_bytes(
        ImageFormat::Svg,
        include_bytes!("../../../packaging/icons/chirpy.svg").to_vec(),
    ))
});

/// This copy's version and the platform it was built for, as a bug report
/// wants them.
pub(crate) fn version_line() -> String {
    format!(
        "Chirpy {} ({} {})",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH
    )
}

/// The page under `path` in the repository.
fn repository_page(path: &str) -> String {
    format!("{REPOSITORY}/{path}")
}

impl Shell {
    /// Opens the About page over the window.
    pub(crate) fn open_about(
        &mut self,
        _: &crate::shell::OpenAbout,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.palette = None;
        self.overlay = Some(Overlay::About);
        cx.notify();
    }

    pub(crate) fn about_panel(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let locale = self.locale;
        let links = [
            (
                "about-source",
                IconName::Github,
                translated(locale, "Source code"),
                REPOSITORY.to_owned(),
            ),
            (
                "about-releases",
                IconName::FileText,
                translated(locale, "Release notes"),
                repository_page("releases"),
            ),
            (
                "about-issue",
                IconName::TriangleAlert,
                translated(locale, "Report a problem"),
                repository_page("issues/new"),
            ),
            (
                "about-licence",
                IconName::FileText,
                translated(locale, "Licence (MIT)"),
                repository_page("blob/main/LICENSE"),
            ),
            (
                "about-notices",
                IconName::BookOpen,
                translated(locale, "Third-party notices"),
                repository_page("blob/main/THIRD-PARTY-NOTICES.md"),
            ),
        ];
        v_flex()
            .gap(px(12.))
            .child(
                v_flex()
                    .items_center()
                    .gap(px(4.))
                    .pt(px(8.))
                    .child(
                        img(ICON.clone())
                            .size(px(88.))
                            .object_fit(ObjectFit::Contain),
                    )
                    .child(
                        div()
                            .pt(px(8.))
                            .text_size(size::title())
                            .font_weight(FontWeight::SEMIBOLD)
                            .child("Chirpy"),
                    )
                    .child(
                        div()
                            .text_color(tokens.muted_foreground)
                            .child(chirpy_core::i18n::fill(
                                &translated(locale, "Version {version}"),
                                &[("version", env!("CARGO_PKG_VERSION"))],
                            )),
                    )
                    .child(
                        div()
                            .text_size(size::meta())
                            .text_color(tokens.muted_foreground)
                            .child(format!(
                                "{} · {}",
                                std::env::consts::OS,
                                std::env::consts::ARCH
                            )),
                    )
                    .child(
                        div().pt(px(4.)).child(
                            button(
                                "about-copy-version",
                                translated(locale, "Copy version info"),
                                Look::Plain,
                                tokens,
                            )
                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                cx.write_to_clipboard(ClipboardItem::new_string(version_line()));
                                this.toast(translated(this.locale, "Copied").to_string(), cx);
                            })),
                        ),
                    ),
            )
            .child(
                div()
                    .text_center()
                    .child(translated(
                        locale,
                        "A small native client for your WhatsApp accounts: several numbers in one window, no browser engine, no telemetry.",
                    )),
            )
            .children(self.update_panel(tokens, cx))
            .child(rule(tokens))
            .child(fact(
                translated(locale, "Developer"),
                translated(locale, "The Chirpy contributors, on GitHub as cacacuil"),
                tokens,
            ))
            .child(fact(
                translated(locale, "Based on"),
                translated(locale, "ZapFast 0.22.1 by Carmine Paolino, under the MIT licence"),
                tokens,
            ))
            .child(fact(
                translated(locale, "Built with"),
                "Rust, GPUI, gpui-component, whatsapp-rust, Lucide".into(),
                tokens,
            ))
            .child(rule(tokens))
            .child(v_flex().gap(px(2.)).children(links.into_iter().map(
                |(id, icon, label, url)| {
                    h_flex()
                        .id(id)
                        .gap(px(10.))
                        .px(px(8.))
                        .py(px(7.))
                        .rounded(size::radius())
                        .reachable(tokens)
                        .cursor_pointer()
                        .hover(|style| style.bg(tokens.muted))
                        .on_click(move |_: &ClickEvent, _, cx| cx.open_url(&url))
                        .child(icon_of(icon, tokens.muted_foreground))
                        .child(div().flex_1().child(label))
                        .child(icon_of(IconName::ExternalLink, tokens.muted_foreground).size(px(14.)))
                },
            )))
            .child(
                div()
                    .pt(px(4.))
                    .text_size(size::meta())
                    .text_color(tokens.muted_foreground)
                    .text_center()
                    .child(translated(
                        locale,
                        "Chirpy is an unofficial client for WhatsApp accounts. It is not affiliated with Meta.",
                    )),
            )
            .into_any_element()
    }
}

/// A labelled line of the page.
fn fact(label: SharedString, value: SharedString, tokens: &Tokens) -> impl IntoElement {
    h_flex()
        .gap(px(12.))
        .items_start()
        .child(
            div()
                .w(px(96.))
                .flex_shrink_0()
                .text_color(tokens.muted_foreground)
                .child(label),
        )
        .child(div().flex_1().min_w_0().child(value))
}

/// The thin line between the page's parts.
fn rule(tokens: &Tokens) -> impl IntoElement {
    div().w_full().h(px(1.)).bg(tokens.border)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_version_line_names_the_version_and_platform() {
        let line = version_line();
        assert!(line.starts_with(&format!("Chirpy {}", env!("CARGO_PKG_VERSION"))));
        assert!(line.contains(std::env::consts::OS));
    }

    #[test]
    fn links_stay_inside_the_repository() {
        assert!(REPOSITORY.starts_with("https://github.com/"));
        assert_eq!(
            repository_page("releases"),
            format!("{REPOSITORY}/releases")
        );
    }
}
