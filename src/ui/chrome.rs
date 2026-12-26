use super::browser_view::{BrowserView, TabState, truncate_label};
use crate::{backend::ViewCommand, startpage::NEWTAB_URL};
use gpui::{AnyElement, Context, Focusable, Window, div, prelude::*, px};
use meniscus_core::theme::{SurfaceTag, Tokens};
use meniscus_ui::{
    button, compositor, controls,
    icons::{self, IconName},
    level, materials,
    row::Row,
    text_input::Input,
};

impl BrowserView {
    pub(super) fn render_chrome(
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

        let top_bar = self.render_tabs(tokens, window, cx);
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
            div()
                .text_sm()
                .text_color(ink)
                .child(if is_bookmarked { "★" } else { "☆" }),
            Some(is_bookmarked),
            true,
            tokens,
            cx.listener(|this, _, _, cx| this.toggle_bookmark(cx)),
        );

        let omnibox_field = controls::field("rweb-omnibox".into(), omnibox_focused, tokens)
            .flex_1()
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(8.))
            .h(px(34.))
            .child(lock_btn)
            .child(div().flex_1().min_w_0().child(Input::new(&self.omnibox)))
            .child(bookmark_inline);

        let reload_icon = if is_loading {
            icons::sized_icon(IconName::X, 13., ink).into_any_element()
        } else {
            div()
                .text_sm()
                .text_color(ink)
                .child("↻")
                .into_any_element()
        };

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
                icons::sized_icon(
                    IconName::ChevronRight,
                    14.,
                    if can_fwd { ink } else { muted },
                ),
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
                icons::sized_icon(IconName::LayoutDashboard, 14., ink),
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
                icons::sized_icon(IconName::Grid2x2, 14., ink),
                Some(self.palette_open),
                true,
                tokens,
                cx.listener(|this, _, window, cx| {
                    this.palette_open = !this.palette_open;
                    if this.palette_open {
                        let focus = this.palette_input.read(cx).focus_handle(cx);
                        window.focus(&focus, cx);
                    } else {
                        window.focus(&this.viewport_focus, cx);
                    }
                    cx.notify();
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
                    this.find_open = !this.find_open;
                    if this.find_open {
                        let focus = this.find_input.read(cx).focus_handle(cx);
                        window.focus(&focus, cx);
                    } else if let Some(tab) = this.active_tab_ref() {
                        window.focus(&this.viewport_focus, cx);
                        let _ = this.engine.send(ViewCommand::FindEnd { view_id: tab.id });
                    }
                    cx.notify();
                }),
            ))
            .child(button::icon_button(
                "rweb-drawer-btn",
                "History and bookmarks",
                icons::sized_icon(IconName::Settings, 14., ink),
                Some(self.drawer_open),
                true,
                tokens,
                cx.listener(|this, _, window, cx| {
                    this.drawer_open = !this.drawer_open;
                    window.focus(&this.viewport_focus, cx);
                    cx.notify();
                }),
            ));

        let prefs = tokens.preferences();
        let mut chrome = div()
            .id("rweb-chrome")
            .relative()
            .flex()
            .flex_col()
            .gap(px(6.))
            .px(px(10.))
            .pt(px(8.))
            .pb(px(8.))
            .border_b_1()
            .border_color(materials::bar_edge(tokens))
            .bg(materials::bar_background(tokens))
            .child(compositor::surface_hint(0., SurfaceTag::Glass, prefs))
            .child(top_bar)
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

        chrome
            .when(is_loading, |el| {
                el.child(level::loading_bar("rweb-progress", tokens))
            })
            .into_any_element()
    }
}
