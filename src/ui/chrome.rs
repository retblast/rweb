use super::browser_view::{BrowserView, CHROME_INSET, TabState, truncate_label};
use crate::{backend::ViewCommand, startpage::NEWTAB_URL};
use gpui::{AnyElement, Context, Focusable, Window, div, prelude::*, px};
use meniscus_core::theme::Tokens;
use meniscus_ui::{
    button, controls,
    icons::{self, IconName},
    materials,
    row::Row,
    text_input::Input,
};

impl BrowserView {
    pub(super) fn render_toolbar(
        &mut self,
        tokens: &Tokens,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (ink, muted) = materials::bar_inks(tokens);
        let omnibox_focused = self.omnibox.read(cx).focus_handle(cx).is_focused(window);
        let active_url = self
            .active_tab_ref()
            .map(|t| t.url.clone())
            .unwrap_or_default();
        let is_loading = self.active_tab_ref().is_some_and(|t| t.is_loading);
        let is_secure = self.active_tab_ref().is_some_and(TabState::is_secure);
        let can_back = self.active_tab_ref().is_some_and(|t| t.can_go_back);
        let can_fwd = self.active_tab_ref().is_some_and(|t| t.can_go_forward);
        let is_bookmarked = self.data.is_bookmarked(&active_url);

        let lock_btn = button::icon_button(
            "rweb-site-info-btn",
            "Site information",
            icons::sized_icon(
                if is_secure {
                    IconName::Lock
                } else {
                    IconName::Info
                },
                14.,
                ink,
            ),
            Some(self.site_info_open),
            true,
            tokens,
            cx.listener(|this, _, _, cx| {
                this.site_info_open = !this.site_info_open;
                cx.notify();
            }),
        );
        let bookmark_inline = button::icon_button(
            "rweb-bookmark-btn",
            "Bookmark",
            icons::sized_icon(IconName::Star, 14., ink),
            Some(is_bookmarked),
            true,
            tokens,
            cx.listener(|this, _, _, cx| this.toggle_bookmark(cx)),
        );

        let omnibox_field = controls::field("rweb-omnibox".into(), omnibox_focused, tokens)
            .text_color(ink)
            .flex_1()
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(8.))
            .h(px(34.))
            .child(lock_btn)
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(Input::new(&self.omnibox).with_tokens(tokens).w_full()),
            )
            .child(bookmark_inline);

        let reload_icon = icons::sized_icon(
            if is_loading {
                IconName::X
            } else {
                IconName::RotateCw
            },
            14.,
            ink,
        );

        let toolbar = div()
            .id("rweb-toolbar")
            .flex()
            .items_center()
            .gap(px(4.))
            .child(button::icon_button(
                "rweb-nav-back",
                "Back",
                icons::sized_icon(IconName::ArrowLeft, 14., if can_back { ink } else { muted }),
                None,
                can_back,
                tokens,
                cx.listener(|this, _, _, _| {
                    if let Some(tab) = this.active_tab_ref() {
                        let _ = this.engine.send(ViewCommand::GoBack { view_id: tab.id });
                    }
                }),
            ))
            .child(button::icon_button(
                "rweb-nav-forward",
                "Forward",
                icons::sized_icon(IconName::ArrowRight, 14., if can_fwd { ink } else { muted }),
                None,
                can_fwd,
                tokens,
                cx.listener(|this, _, _, _| {
                    if let Some(tab) = this.active_tab_ref() {
                        let _ = this.engine.send(ViewCommand::GoForward { view_id: tab.id });
                    }
                }),
            ))
            .child(button::icon_button(
                "rweb-nav-reload",
                if is_loading { "Stop" } else { "Reload" },
                reload_icon,
                None,
                true,
                tokens,
                cx.listener(|this, _, _, _| {
                    if let Some(tab) = this.active_tab_ref() {
                        if tab.is_loading {
                            let _ = this.engine.send(ViewCommand::Stop { view_id: tab.id });
                        } else {
                            let _ = this.engine.send(ViewCommand::Reload {
                                view_id: tab.id,
                                bypass_cache: false,
                            });
                        }
                    }
                }),
            ))
            .child(button::icon_button(
                "rweb-nav-home",
                "Home",
                icons::sized_icon(IconName::House, 14., ink),
                None,
                true,
                tokens,
                cx.listener(|this, _, window, cx| {
                    this.navigate_active(NEWTAB_URL, window, cx);
                }),
            ))
            .child(omnibox_field)
            .child(button::icon_button(
                "rweb-palette-btn",
                "Quick switcher",
                icons::sized_icon(IconName::PanelsTopLeft, 14., ink),
                Some(self.palette.read(cx).is_open()),
                true,
                tokens,
                cx.listener(|this, _, window, cx| {
                    this.toggle_palette(window, cx);
                }),
            ))
            .child(button::icon_button(
                "rweb-find-toggle",
                "Find in page",
                icons::sized_icon(IconName::Search, 14., ink),
                Some(self.find_open),
                true,
                tokens,
                cx.listener(|this, _, window, cx| {
                    if this.find_open {
                        this.close_find(window, cx);
                    } else {
                        this.find_open = true;
                        window.focus(&this.find_input.read(cx).focus_handle(cx), cx);
                        cx.notify();
                    }
                }),
            ))
            .child(button::icon_button(
                "rweb-drawer-btn",
                "History and bookmarks",
                icons::sized_icon(IconName::Library, 14., ink),
                Some(self.drawer_open),
                true,
                tokens,
                cx.listener(|this, _, window, cx| {
                    this.drawer_open = !this.drawer_open;
                    if this.drawer_open {
                        window.focus(&this.library_filter.read(cx).focus_handle(cx), cx);
                    } else {
                        window.focus(&this.viewport_focus, cx);
                    }
                    cx.notify();
                }),
            ));

        let mut chrome = div()
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(CHROME_INSET))
            .child(toolbar);

        if self.data.show_bookmarks_bar && !self.data.bookmarks.is_empty() {
            let mut bar = div()
                .id("rweb-bookmarks-bar")
                .flex()
                .items_center()
                .gap(px(4.))
                .pt(px(2.))
                .overflow_hidden();
            for (i, bm) in self.data.bookmarks.iter().take(12).enumerate() {
                let url = bm.url.clone();
                let label = truncate_label(&bm.title, 20);
                bar = bar.child(
                    Row::new(format!("rweb-bm-bar-{i}"), label)
                        .aria_label(bm.url.clone())
                        .full_width(false)
                        .on_click(cx.listener(move |this, _, window, cx| {
                            this.navigate_active(&url, window, cx)
                        }))
                        .build(tokens),
                );
            }
            chrome = chrome.child(bar);
        }

        // Loading is shown per-tab via the tab status slot; no animated
        // progress bar here (Ladybird reports only is_loading, no percent).
        let _ = is_loading;
        materials::ambient_chrome(chrome, tokens.radii.container, tokens)
            .id("rweb-chrome")
            .flex_shrink_0()
            .into_any_element()
    }
}
