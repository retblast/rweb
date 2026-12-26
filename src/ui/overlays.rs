use super::browser_view::{BrowserView, TabState, truncate_label};
use crate::backend::ViewCommand;
use gpui::{AnyElement, ClipboardItem, Context, Focusable, Window, div, prelude::*, px};
use meniscus_core::theme::Tokens;
use meniscus_ui::{
    button, controls,
    icons::{self, IconName},
    materials, panel,
    row::Row,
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
                            .w(px(200.))
                            .h(px(30.))
                            .px(px(10.))
                            .flex()
                            .items_center()
                            .child(Input::new(&self.find_input)),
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
        let link = self.active_tab_ref().and_then(|t| t.hover_link.clone());
        let mut menu = div().w(px(224.)).p(px(8.)).flex().flex_col().gap(px(4.));
        if let Some(link) = link {
            menu = menu.child(
                Row::new("rweb-ctx-open-tab", "Open link in new tab")
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.context_menu_pos = None;
                        this.create_tab_internal(link.clone(), false, false, window, cx);
                    }))
                    .build(tokens),
            );
        }
        let menu = menu
            .child(
                Row::new("rweb-ctx-reload", "Reload")
                    .aria_keyshortcuts("Control+R")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.context_menu_pos = None;
                        if let Some(tab) = this.active_tab_ref() {
                            let _ = this.engine.send(ViewCommand::Reload {
                                view_id: tab.id,
                                bypass_cache: false,
                            });
                        }
                        cx.notify();
                    }))
                    .build(tokens),
            )
            .child(
                Row::new("rweb-ctx-copy-url", "Copy page URL")
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.context_menu_pos = None;
                        if let Some(tab) = this.active_tab_ref() {
                            cx.write_to_clipboard(ClipboardItem::new_string(tab.url.clone()));
                            this.show_toast("Copied", "Page URL copied to clipboard", cx);
                        }
                    }))
                    .build(tokens),
            )
            .child(
                Row::new("rweb-ctx-split", "Toggle split view")
                    .aria_keyshortcuts("Control+\\")
                    .selected(self.split_tab.is_some())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.context_menu_pos = None;
                        this.toggle_split_view(cx);
                    }))
                    .build(tokens),
            );
        let (w, h) = self.viewport_size.get();
        let width = w as f32 / window.scale_factor();
        let height = h as f32 / window.scale_factor();
        div()
            .absolute()
            .occlude()
            .left(px(mx.min(width - 232.).max(0.)))
            .top(px(my.min(height - 192.).max(0.)))
            .child(panel::frost_panel("rweb-context-menu", 1., menu, tokens))
            .into_any_element()
    }
}
