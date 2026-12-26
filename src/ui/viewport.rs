use super::browser_view::{BrowserView, truncate_label};
use crate::backend::{CursorKind, ViewCommand};
use gpui::{
    AnyElement, Context, CursorStyle, MouseButton, Window, canvas, div, img, prelude::*, px,
};
use meniscus_core::theme::Tokens;
use meniscus_ui::{
    button,
    icons::{self, IconName},
    materials, panel,
    toast::toast_card,
    widget,
};

impl BrowserView {
    pub(super) fn render_viewport(
        &self,
        tokens: &Tokens,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let origin_cell = self.viewport_origin.clone();
        let size_cell = self.viewport_size.clone();
        let engine = self.engine.clone();
        let active_id = self.active_tab_ref().map(|t| t.id);
        let last_sent = self.last_sent_size;
        let bg = self.active_tab_ref().map_or([15, 22, 28], |t| t.bg_rgb);
        let bg_color = gpui::rgba(
            (u32::from(bg[0]) << 24) | (u32::from(bg[1]) << 16) | (u32::from(bg[2]) << 8) | 0xff,
        );
        let cursor_style = match self
            .active_tab_ref()
            .map_or(CursorKind::Arrow, |t| t.cursor)
        {
            CursorKind::Arrow => CursorStyle::Arrow,
            CursorKind::IBeam => CursorStyle::IBeam,
            CursorKind::Hand => CursorStyle::PointingHand,
            CursorKind::Crosshair => CursorStyle::Crosshair,
            CursorKind::Wait => CursorStyle::Arrow,
            CursorKind::OpenHand => CursorStyle::OpenHand,
            CursorKind::ResizeHorizontal => CursorStyle::ResizeLeftRight,
            CursorKind::ResizeVertical => CursorStyle::ResizeUpDown,
        };

        let frame_content =
            if let Some(failed) = self.active_tab_ref().and_then(|t| t.crashed_url.clone()) {
                let (_, ink, muted) = materials::frost_palette(tokens);
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(panel::frost_panel(
                        "rweb-crash-card",
                        1.,
                        div()
                            .p(px(24.))
                            .flex()
                            .flex_col()
                            .gap(px(12.))
                            .items_center()
                            .child(icons::sized_icon(IconName::CircleAlert, 24., ink))
                            .child(div().text_sm().text_color(ink).child("Tab crashed"))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted)
                                    .child(truncate_label(&failed, 64)),
                            )
                            .child(button::button(
                                "rweb-crash-reload",
                                "Reload crashed tab",
                                div().text_xs().text_color(ink).child("Reload page"),
                                None,
                                true,
                                tokens,
                                cx.listener(|this, _, _, cx| {
                                    let engine = this.engine.clone();
                                    if let Some(tab) = this.active_tab_mut() {
                                        tab.crashed_url = None;
                                        let _ = engine.send(ViewCommand::Reload {
                                            view_id: tab.id,
                                            bypass_cache: false,
                                        });
                                    }
                                    cx.notify();
                                }),
                            )),
                        tokens,
                    ))
                    .into_any_element()
            } else {
                let primary = self
                    .active_tab_ref()
                    .and_then(|t| t.frame.clone())
                    .map(|frame| {
                        img(frame)
                            .size_full()
                            .object_fit(gpui::ObjectFit::Contain)
                            .into_any_element()
                    })
                    .unwrap_or_else(|| {
                        let (_, _, muted) = materials::frost_palette(tokens);
                        div()
                            .size_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_sm()
                            .text_color(muted)
                            .child("Starting Ladybird LibWeb...")
                            .into_any_element()
                    });

                if let Some(split_idx) = self.split_tab
                    && let Some(secondary_tab) = self.tabs.get(split_idx)
                {
                    let secondary = secondary_tab
                        .frame
                        .clone()
                        .map(|frame| {
                            img(frame)
                                .size_full()
                                .object_fit(gpui::ObjectFit::Contain)
                                .into_any_element()
                        })
                        .unwrap_or_else(|| {
                            let (_, _, muted) = materials::frost_palette(tokens);
                            div()
                                .size_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_xs()
                                .text_color(muted)
                                .child("Loading split tab...")
                                .into_any_element()
                        });
                    div()
                        .size_full()
                        .flex()
                        .gap(px(6.))
                        .child(div().flex_1().h_full().overflow_hidden().child(primary))
                        .child(
                            div()
                                .flex_1()
                                .h_full()
                                .overflow_hidden()
                                .rounded(px(tokens.radii.container))
                                .child(secondary),
                        )
                        .into_any_element()
                } else {
                    primary
                }
            };

        let crashed = self
            .active_tab_ref()
            .is_some_and(|tab| tab.crashed_url.is_some());
        let page = div()
            .absolute()
            .inset_0()
            .id("rweb-viewport")
            .overflow_hidden()
            .bg(bg_color)
            .cursor(cursor_style)
            .track_focus(&self.viewport_focus)
            .when(!crashed, |page| {
                page.on_mouse_down(MouseButton::Left, cx.listener(Self::forward_mouse_down))
                    .on_mouse_down(MouseButton::Right, cx.listener(Self::forward_mouse_down))
                    .on_mouse_down(MouseButton::Middle, cx.listener(Self::forward_mouse_down))
                    .on_mouse_up(MouseButton::Left, cx.listener(Self::forward_mouse_up))
                    .on_mouse_up(MouseButton::Right, cx.listener(Self::forward_mouse_up))
                    .on_mouse_up(MouseButton::Middle, cx.listener(Self::forward_mouse_up))
                    .on_mouse_move(cx.listener(Self::forward_mouse_move))
                    .on_scroll(cx.listener(Self::forward_wheel))
            })
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        let dpr = window.scale_factor();
                        let ox = f32::from(bounds.origin.x);
                        let oy = f32::from(bounds.origin.y);
                        origin_cell.set((ox, oy));
                        let w = (f32::from(bounds.size.width) * dpr).round().max(1.0) as u32;
                        let h = (f32::from(bounds.size.height) * dpr).round().max(1.0) as u32;
                        size_cell.set((w, h));
                        if let Some(view_id) = active_id
                            && (w, h) != last_sent
                        {
                            let _ = engine.send(ViewCommand::Resize {
                                view_id,
                                width: w,
                                height: h,
                                dpr: f64::from(dpr),
                            });
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
            .child(frame_content);

        // Keep page input handlers off the ancestors of floating controls.
        let mut container = div()
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .child(page);

        if let Some(link) = self.active_tab_ref().and_then(|t| t.hover_link.clone()) {
            let short = truncate_label(&link, 72);
            container = container.child(div().absolute().left(px(12.)).bottom(px(12.)).child(
                widget::pill("rweb-status-pill", link, IconName::Info, short, tokens),
            ));
        }

        if self.site_info_open
            && let Some(tab) = self.active_tab_ref()
        {
            container = container.child(self.render_site_info(tab, tokens, cx));
        }
        if self.find_open {
            container = container.child(self.render_find(tokens, window, cx));
        }
        if self.drawer_open {
            container = container.child(self.render_drawer(tokens, window, cx));
        }
        if self.palette_open {
            container = container.child(self.render_palette(tokens, window, cx));
        }
        if let Some((mx, my)) = self.context_menu_pos {
            container = container.child(self.render_context_menu(mx, my, tokens, window, cx));
        }

        if let Some(banner) = &self.toast {
            let data = banner.data.clone();
            let weak = cx.weak_entity();
            container = container.child(
                div()
                    .absolute()
                    .occlude()
                    .right(px(14.))
                    .bottom(px(14.))
                    .child(toast_card(
                        &data,
                        tokens,
                        cx,
                        |_, _| {},
                        |_, _, _| {},
                        move |_, cx| {
                            let _ = weak.update(cx, |this, cx| {
                                this.toast = None;
                                cx.notify();
                            });
                        },
                    )),
            );
        }

        container.into_any_element()
    }
}
