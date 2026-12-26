use super::{
    browser_view::{BrowserView, TabState, truncate_label},
    palette,
};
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
                        div().text_xs().text_color(ink).child("▲"),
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
                        div().text_xs().text_color(ink).child("▼"),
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
                            this.find_open = false;
                            this.find_status.clear();
                            if let Some(tab) = this.active_tab_ref() {
                                let _ = this.engine.send(ViewCommand::FindEnd { view_id: tab.id });
                            }
                            window.focus(&this.viewport_focus, cx);
                            cx.notify();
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
                    .selected(self.split_tab.is_some())
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.context_menu_pos = None;
                        this.toggle_split_view(cx);
                    }))
                    .build(tokens),
            );
        let height = f32::from(window.viewport_size().height) - self.viewport_origin.get().1;
        let width = f32::from(window.viewport_size().width);
        div()
            .absolute()
            .occlude()
            .left(px(mx.min(width - 232.).max(0.)))
            .top(px(my.min(height - 192.).max(0.)))
            .child(panel::frost_panel("rweb-context-menu", 1., menu, tokens))
            .into_any_element()
    }

    pub(super) fn render_palette(
        &self,
        tokens: &Tokens,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (_, _, muted) = materials::frost_palette(tokens);
        let focused = self
            .palette_input
            .read(cx)
            .focus_handle(cx)
            .is_focused(window);
        let width = (f32::from(window.viewport_size().width) - 48.).clamp(0., 640.);
        let height =
            (f32::from(window.viewport_size().height) - self.viewport_origin.get().1 - 164.)
                .clamp(0., 480.);
        let query = self.palette_input.read(cx).value().to_string();
        let tab_entries: Vec<(String, String, bool)> = self
            .tabs
            .iter()
            .map(|t| (t.display_title(), t.url.clone(), t.is_private))
            .collect();
        let items = palette::build_palette_items(&query, &tab_entries, &self.data);

        let mut list = div()
            .id("rweb-palette-list")
            .flex()
            .flex_col()
            .gap(px(4.))
            .max_h(px(height))
            .overflow_y_scroll();
        for (i, item) in items.into_iter().enumerate() {
            list = list.child(
                Row::new(format!("rweb-palette-item-{i}"), item.title)
                    .selected(i == 0)
                    .trailing_label(item.badge)
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.execute_palette_action(item.action.clone(), window, cx);
                    }))
                    .build(tokens),
            );
        }
        let content = div()
            .w(px(width))
            .p(px(14.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(
                controls::field("rweb-palette-input".into(), focused, tokens)
                    .h(px(36.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .child(Input::new(&self.palette_input)),
            )
            .child(controls::reveal_focus(list, &self.palette_scroll, tokens))
            .child(
                div()
                    .text_xs()
                    .text_color(muted)
                    .child("Enter: select first  |  Esc: close"),
            );
        div()
            .absolute()
            .occlude()
            .left(px((f32::from(window.viewport_size().width) - width) / 2.))
            .top(px(28.))
            .child(panel::frost_panel("rweb-palette", 1., content, tokens))
            .into_any_element()
    }
}
