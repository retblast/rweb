use super::browser_view::{BrowserView, TabState, truncate_label};
use crate::backend::ViewCommand;
use gpui::{AnyElement, ClipboardItem, Context, Focusable, Window, div, prelude::*, px};
use meniscus_core::theme::Tokens;
use meniscus_ui::{
    button, controls,
    icons::{self, IconName},
    materials,
    menu::{SimpleMenuItem, simple_menu_panel},
    panel,
    text_input::Input,
};

impl BrowserView {
    pub(super) fn render_site_info(
        &self,
        tab: &TabState,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (_, ink, muted) = materials::frost_palette(tokens);
        let url = tab.url.clone();
        let secure_text = if tab.is_secure() {
            "Secure connection"
        } else {
            "Not HTTPS"
        };
        div()
            .absolute()
            .occlude()
            .left(px(12.))
            .top(px(12.))
            .child(panel::frost_panel(
                "rweb-site-info",
                1.,
                div()
                    .w(px(280.))
                    .p(px(12.))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .child(div().text_xs().text_color(ink).child(secure_text))
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child(truncate_label(&url, 48)),
                    )
                    .child(button::button(
                        "rweb-site-zoom-reset",
                        "Reset site zoom",
                        div().text_xs().text_color(ink).child("Reset zoom (100%)"),
                        None,
                        true,
                        tokens,
                        cx.listener(|this, _, _, cx| {
                            this.set_active_zoom(1.0, cx);
                            this.site_info_open = false;
                        }),
                    )),
                tokens,
            ))
            .into_any_element()
    }

    pub(super) fn close_find(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.find_open = false;
        self.find_status.clear();
        if let Some(tab) = self.active_tab_ref() {
            let _ = self.engine.send(ViewCommand::FindEnd { view_id: tab.id });
        }
        window.focus(&self.viewport_focus, cx);
        cx.notify();
    }

    pub(super) fn render_find(
        &self,
        tokens: &Tokens,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (_, ink, muted) = materials::frost_palette(tokens);
        let focused = self.find_input.read(cx).focus_handle(cx).is_focused(window);
        div()
            .absolute()
            .occlude()
            .right(px(12.))
            .top(px(12.))
            .child(panel::frost_panel(
                "rweb-find-bar",
                1.,
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .p(px(6.))
                    .child(
                        controls::field("rweb-find-input".into(), focused, tokens)
                            .text_color(ink)
                            .w(px(200.))
                            .h(px(30.))
                            .px(px(10.))
                            .flex()
                            .items_center()
                            .child(
                                div().flex_1().min_w_0().h_full().child(
                                    Input::new(&self.find_input).with_tokens(tokens).w_full(),
                                ),
                            ),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child(self.find_status.clone()),
                    )
                    .child(button::icon_button(
                        "rweb-find-prev",
                        "Previous match",
                        icons::sized_icon(IconName::ChevronUp, 14., ink),
                        None,
                        true,
                        tokens,
                        cx.listener(|this, _, _, _| {
                            if let Some(tab) = this.active_tab_ref() {
                                let _ = this.engine.send(ViewCommand::FindPrev { view_id: tab.id });
                            }
                        }),
                    ))
                    .child(button::icon_button(
                        "rweb-find-next",
                        "Next match",
                        icons::sized_icon(IconName::ChevronDown, 14., ink),
                        None,
                        true,
                        tokens,
                        cx.listener(|this, _, _, _| {
                            if let Some(tab) = this.active_tab_ref() {
                                let _ = this.engine.send(ViewCommand::FindNext { view_id: tab.id });
                            }
                        }),
                    ))
                    .child(button::icon_button(
                        "rweb-find-close",
                        "Close find bar",
                        icons::sized_icon(IconName::X, 12., ink),
                        None,
                        true,
                        tokens,
                        cx.listener(|this, _, window, cx| {
                            this.close_find(window, cx);
                        }),
                    )),
                tokens,
            ))
            .into_any_element()
    }

    pub(super) fn render_context_menu(
        &self,
        mx: f32,
        my: f32,
        tokens: &Tokens,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let weak = cx.weak_entity();
        let mut items = Vec::new();
        if let Some(link) = self.active_tab_ref().and_then(|t| t.hover_link.clone()) {
            let weak_item = weak.clone();
            items.push(
                SimpleMenuItem::action("rweb-ctx-open-tab", "Open link in new tab").on_click(
                    move |_, window, cx| {
                        if let Err(err) = weak_item.update(cx, |this, cx| {
                            this.context_menu_pos = None;
                            this.create_tab_internal(link.clone(), false, false, window, cx);
                        }) {
                            log::warn!("context menu action failed: {err}");
                        }
                    },
                ),
            );
        }
        let weak_item = weak.clone();
        items.push(
            SimpleMenuItem::action("rweb-ctx-reload", "Reload")
                .aria_keyshortcuts("Control+R")
                .on_click(move |_, _, cx| {
                    if let Err(err) = weak_item.update(cx, |this, cx| {
                        this.context_menu_pos = None;
                        if let Some(tab) = this.active_tab_ref() {
                            let _ = this.engine.send(ViewCommand::Reload {
                                view_id: tab.id,
                                bypass_cache: false,
                            });
                        }
                        cx.notify();
                    }) {
                        log::warn!("context menu reload failed: {err}");
                    }
                }),
        );
        let weak_item = weak.clone();
        items.push(
            SimpleMenuItem::action("rweb-ctx-copy-url", "Copy page URL").on_click(
                move |_, _, cx| {
                    if let Err(err) = weak_item.update(cx, |this, cx| {
                        this.context_menu_pos = None;
                        if let Some(tab) = this.active_tab_ref() {
                            cx.write_to_clipboard(ClipboardItem::new_string(tab.url.clone()));
                            this.show_toast("Copied", "Page URL copied to clipboard", cx);
                        }
                    }) {
                        log::warn!("context menu copy failed: {err}");
                    }
                },
            ),
        );
        let weak_item = weak.clone();
        items.push(
            SimpleMenuItem::action("rweb-ctx-split", "Toggle split view")
                .aria_keyshortcuts("Control+\\")
                .selected(self.split_tab.is_some())
                .on_click(move |_, _, cx| {
                    if let Err(err) = weak_item.update(cx, |this, cx| {
                        this.context_menu_pos = None;
                        this.toggle_split_view(cx);
                    }) {
                        log::warn!("context menu split toggle failed: {err}");
                    }
                }),
        );
        let (w, h) = self.viewport_size.get();
        let width = w as f32 / window.scale_factor();
        let height = h as f32 / window.scale_factor();
        div()
            .absolute()
            .occlude()
            .left(px(mx.min(width - 248.).max(0.)))
            .top(px(my.min(height - 192.).max(0.)))
            .child(simple_menu_panel("rweb-context-menu", items, tokens))
            .into_any_element()
    }
}
