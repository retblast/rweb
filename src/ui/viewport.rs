use super::browser_view::{BrowserView, truncate_label};
use super::keys;
use crate::backend::{CursorKind, MouseButton as LMouseButton, MouseEventType, ViewCommand};
use gpui::{
    AnyElement, Context, CursorStyle, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    ScrollDelta, ScrollEvent, Window, canvas, div, img, prelude::*, px,
};
use meniscus_core::theme::Tokens;
use meniscus_ui::{
    button,
    icons::{self, IconName},
    materials,
    palette::CommandPalette,
    panel, toast, widget,
};

impl BrowserView {
    pub(super) fn render_viewport(
        &self,
        tokens: &Tokens,
        _window: &Window,
        cx: &mut Context<Self>,
        overlays: AnyElement,
    ) -> AnyElement {
        let origin_cell = self.viewport_origin.clone();
        let size_cell = self.viewport_size.clone();
        let smooth_resize = self.smooth_resize.clone();
        let last_sent_size = self.last_sent_size.clone();
        let last_sent_dpr = self.last_sent_dpr.clone();
        let split_last_sent_size = self.split_last_sent_size.clone();
        let split_last_sent_dpr = self.split_last_sent_dpr.clone();
        let split_id = self
            .split_tab
            .and_then(|idx| self.tabs.get(idx))
            .map(|t| t.id);
        let engine = self.engine.clone();
        let active_id = self.active_tab_ref().map(|t| t.id);
        let reduced_motion = tokens.preferences().reduced_motion;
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

        let crash_card = self
            .active_tab_ref()
            .and_then(|t| t.crashed_url.clone())
            .map(|failed| {
                let (_, ink, muted) = materials::frost_palette(tokens);
                let recovery = div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .occlude()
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
                    ));
                recovery.into_any_element()
            });

        let frame_content = if crash_card.is_some() {
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .text_sm()
                .text_color(materials::frost_palette(tokens).2)
                .child("Tab crashed")
                .into_any_element()
        } else {
            let primary = self
                .active_tab_ref()
                .and_then(|t| t.frame.clone())
                .map(|frame| {
                    img(frame)
                        .absolute()
                        .inset_0()
                        .rounded(px(tokens.radii.container))
                        .size_full()
                        .object_fit(gpui::ObjectFit::Fill)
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
                            .w_full()
                            .h_full()
                            .rounded(px(tokens.radii.container))
                            .object_fit(gpui::ObjectFit::Fill)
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
                    .child(
                        div()
                            .relative()
                            .flex_1()
                            .size_full()
                            .overflow_hidden()
                            .child(primary),
                    )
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
            .rounded(px(tokens.radii.container))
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
                        let now = std::time::Instant::now();
                        let mut tracker = smooth_resize.get();
                        tracker.resize_to(bounds, now, reduced_motion);
                        let _ = tracker.tick(now);
                        smooth_resize.set(tracker);
                        if tracker.is_animating() {
                            window.request_animation_frame();
                        } else if let Some(settled) = tracker.settled_size() {
                            let sw = (f32::from(settled.width) * dpr).round().max(1.0) as u32;
                            let sh = (f32::from(settled.height) * dpr).round().max(1.0) as u32;
                            let (pane_w, pane_h) = if split_id.is_some() {
                                (split_pane_width(sw, dpr), sh)
                            } else {
                                (sw, sh)
                            };
                            let dpr_changed = (dpr - last_sent_dpr.get()).abs() > f32::EPSILON;
                            if let Some(view_id) = active_id
                                && ((pane_w, pane_h) != last_sent_size.get() || dpr_changed)
                            {
                                let _ = engine.send(ViewCommand::Resize {
                                    view_id,
                                    width: pane_w,
                                    height: pane_h,
                                    dpr: f64::from(dpr),
                                });
                                last_sent_size.set((pane_w, pane_h));
                                last_sent_dpr.set(dpr);
                            }
                            if let Some(view_id) = split_id
                                && ((pane_w, pane_h) != split_last_sent_size.get()
                                    || (dpr - split_last_sent_dpr.get()).abs() > f32::EPSILON)
                            {
                                let _ = engine.send(ViewCommand::Resize {
                                    view_id,
                                    width: pane_w,
                                    height: pane_h,
                                    dpr: f64::from(dpr),
                                });
                                split_last_sent_size.set((pane_w, pane_h));
                                split_last_sent_dpr.set(dpr);
                            }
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
            .rounded(px(tokens.radii.container))
            .overflow_hidden()
            .child(page);
        if let Some(card) = crash_card {
            container = container.child(card);
        }
        // Overlays anchor to this viewport container, not to the padded
        // window content, so their offsets are page-relative and cannot
        // drift into the toolbar or shift by WINDOW_INSET.
        container = container.child(overlays);
        container.into_any_element()
    }

    pub(super) fn render_overlays(
        &self,
        tokens: &Tokens,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut overlays = div().absolute().inset_0();
        if let Some(link) = self.active_tab_ref().and_then(|t| t.hover_link.clone()) {
            let short = truncate_label(&link, 72);
            overlays = overlays.child(div().absolute().left(px(12.)).bottom(px(12.)).child(
                widget::pill("rweb-status-pill", link, IconName::Info, short, tokens),
            ));
        }

        if self.site_info_open
            && let Some(tab) = self.active_tab_ref()
        {
            overlays = overlays.child(self.render_site_info(tab, tokens, cx));
        }
        if self.find_open {
            overlays = overlays.child(self.render_find(tokens, window, cx));
        }
        if self.drawer_open {
            overlays = overlays.child(self.render_drawer(tokens, window, cx));
        }
        if let Some((mx, my)) = self.context_menu_pos {
            overlays = overlays.child(self.render_context_menu(mx, my, tokens, window, cx));
        }

        if let Some(banner) = &self.toast {
            let data = banner.data.clone();
            let weak = cx.weak_entity();
            let height = toast::toast_height(&data, tokens);
            overlays = overlays.child(
                div()
                    .absolute()
                    .occlude()
                    .right(px(14.))
                    .bottom(px(14.))
                    .child(panel::frost_panel(
                        "rweb-toast",
                        1.,
                        div()
                            .w(px(toast::TOAST_WIDTH))
                            .h(px(height))
                            .child(toast::toast_card(
                                &data,
                                tokens,
                                cx,
                                |_, _| {},
                                |_, _, _| {},
                                move |_, cx| {
                                    if let Err(err) = weak.update(cx, |this, cx| {
                                        this.toast = None;
                                        cx.notify();
                                    }) {
                                        log::warn!("toast dismiss failed: {err}");
                                    }
                                },
                            )),
                        tokens,
                    )),
            );
        }

        overlays.into_any_element()
    }

    /// Window-level palette layer (backdrop covers toolbar + page).
    /// Kept separate from the viewport overlays in render_overlays.
    pub(super) fn render_palette_layer(
        &self,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.palette.read(cx).is_open() {
            // Keep backdrop clicks out of the page and other open overlays.
            Some(
                div()
                    .absolute()
                    .inset_0()
                    .occlude()
                    .child(
                        CommandPalette::new("rweb-palette", &self.palette)
                            .width(640.)
                            .build(tokens, cx),
                    )
                    .into_any_element(),
            )
        } else {
            None
        }
    }

    fn page_position(&self, point: gpui::Point<gpui::Pixels>, window: &Window) -> (i32, i32) {
        let (ox, oy) = self.viewport_origin.get();
        let dpr = window.scale_factor();
        (
            ((f32::from(point.x) - ox) * dpr) as i32,
            ((f32::from(point.y) - oy) * dpr) as i32,
        )
    }

    fn forward_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.button == MouseButton::Right {
            let (ox, oy) = self.viewport_origin.get();
            self.context_menu_pos = Some((
                (f32::from(event.position.x) - ox).max(8.0),
                (f32::from(event.position.y) - oy).max(8.0),
            ));
            cx.notify();
            return;
        }
        self.context_menu_pos = None;
        self.site_info_open = false;
        cx.notify();
        window.focus(&self.viewport_focus, cx);
        let Some(tab) = self.active_tab_ref() else {
            return;
        };
        let (x, y) = self.page_position(event.position, window);
        let btn = match event.button {
            MouseButton::Left => LMouseButton::Primary,
            MouseButton::Right => LMouseButton::Secondary,
            MouseButton::Middle => LMouseButton::Middle,
            _ => LMouseButton::None,
        };
        let _ = self.engine.send(ViewCommand::Mouse {
            view_id: tab.id,
            event_type: MouseEventType::Down,
            x,
            y,
            button: btn,
            buttons: btn as u32,
            modifiers: keys::map_modifiers(&event.modifiers),
            click_count: event.click_count as i32,
        });
    }

    fn forward_mouse_up(
        &mut self,
        event: &MouseUpEvent,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.active_tab_ref() else {
            return;
        };
        let (x, y) = self.page_position(event.position, window);
        let btn = match event.button {
            MouseButton::Left => LMouseButton::Primary,
            MouseButton::Right => LMouseButton::Secondary,
            MouseButton::Middle => LMouseButton::Middle,
            _ => LMouseButton::None,
        };
        let _ = self.engine.send(ViewCommand::Mouse {
            view_id: tab.id,
            event_type: MouseEventType::Up,
            x,
            y,
            button: btn,
            buttons: 0,
            modifiers: keys::map_modifiers(&event.modifiers),
            click_count: event.click_count as i32,
        });
    }

    fn forward_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.active_tab_ref() else {
            return;
        };
        let (x, y) = self.page_position(event.position, window);
        let buttons = match event.pressed_button {
            Some(MouseButton::Left) => LMouseButton::Primary as u32,
            Some(MouseButton::Right) => LMouseButton::Secondary as u32,
            Some(MouseButton::Middle) => LMouseButton::Middle as u32,
            _ => 0,
        };
        let _ = self.engine.send(ViewCommand::Mouse {
            view_id: tab.id,
            event_type: MouseEventType::Move,
            x,
            y,
            button: LMouseButton::None,
            buttons,
            modifiers: keys::map_modifiers(&event.modifiers),
            click_count: 0,
        });
    }

    fn forward_wheel(&mut self, event: &ScrollEvent, window: &mut Window, _cx: &mut Context<Self>) {
        let Some(tab) = self.active_tab_ref() else {
            return;
        };
        let (x, y) = self.page_position(event.position, window);
        let (dx, dy, precise) = match event.delta {
            ScrollDelta::Pixels(p) => (f64::from(f32::from(p.x)), f64::from(f32::from(p.y)), true),
            ScrollDelta::Lines(l) => (f64::from(l.x) * -40.0, f64::from(l.y) * -40.0, false),
        };
        let _ = self.engine.send(ViewCommand::Wheel {
            view_id: tab.id,
            x,
            y,
            delta_x: dx,
            delta_y: dy,
            precise,
            modifiers: keys::map_modifiers(&event.modifiers),
        });
    }
}

/// Device-pixel width of one split pane. The 6 logical px gap between
/// panes is converted to device px at the current scale factor first,
/// so `2 * pane + gap_device <= sw` at any DPR (an odd remainder stays
/// unused on the right instead of widening a pane over the gap).
fn split_pane_width(sw: u32, dpr: f32) -> u32 {
    let gap = (6. * dpr).round().max(1.0) as u32;
    sw.saturating_sub(gap) / 2
}

#[cfg(test)]
mod split_tests {
    use super::split_pane_width;

    #[test]
    fn split_pane_width_subtracts_scaled_gap() {
        // 1000 device px at DPR 1: (1000 - 6) / 2 = 497, not 500.
        assert_eq!(split_pane_width(1000, 1.0), 497);
        // DPR 2: 6 logical px = 12 device px.
        assert_eq!(split_pane_width(2000, 2.0), 994);
        // Odd widths keep both panes equal and inside the gap.
        assert_eq!(split_pane_width(999, 1.0), 496);
        assert_eq!(split_pane_width(6, 1.0), 0);
        assert_eq!(split_pane_width(0, 1.0), 0);
    }
}
