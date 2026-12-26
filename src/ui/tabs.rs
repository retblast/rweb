use super::BrowserView;
use crate::{
    backend::{ViewCommand, ViewId},
    startpage::NEWTAB_URL,
};
use gpui::{
    AnyElement, Context, Focusable, ScrollEvent, ScrollSource, Window, div, prelude::*, px,
};
use meniscus_core::theme::Tokens;
use meniscus_ui::{
    button,
    icons::{self, IconName},
    materials, tab,
};
use std::time::Instant;

// Grouped tabs window the visible groups, but the pinned API has no horizontal
// wheel offset. Keep motion in the host and all tab painting in Meniscus.
#[derive(Default)]
pub(super) struct TabScroll {
    offset: f32,
    target: f32,
    motion: Option<(Instant, f32)>,
    last_layout: Option<(usize, f32)>,
}

impl TabScroll {
    fn move_to(&mut self, target: f32, immediate: bool) {
        self.target = target;
        if immediate || self.offset == target {
            self.motion = None;
            self.offset = target;
        } else {
            self.motion = Some((Instant::now(), self.offset));
        }
    }

    fn wheel(&mut self, event: &ScrollEvent, limit: f32, step: f32) {
        let delta = event.delta.pixel_delta(px(step));
        let distance = -f32::from(if delta.x.abs() > delta.y.abs() {
            delta.x
        } else {
            delta.y
        });
        let precise = event.delta.precise() || event.source == ScrollSource::Touch;
        let base = if !precise && (self.target - self.offset) * distance > 0. {
            self.target
        } else {
            self.offset
        };
        self.move_to((base + distance).clamp(0., limit), precise);
    }

    fn advance(&mut self, tokens: &Tokens, window: &Window) {
        if let Some((start, from)) = self.motion {
            let duration = tokens.motion.durations.small;
            if tokens.preferences().reduced_motion || start.elapsed() >= duration {
                self.move_to(self.target, true);
            } else {
                let t = start.elapsed().as_secs_f32() / duration.as_secs_f32();
                self.offset = from + (self.target - from) * tokens.motion.ease_out.ease(t);
                window.request_animation_frame();
            }
        }
    }
}

fn tab_id(id: ViewId) -> String {
    format!("rweb-tab-{id}")
}

fn moved_index(index: usize, from: usize, to: usize) -> usize {
    if index == from {
        to
    } else if from < index && index <= to {
        index - 1
    } else if to <= index && index < from {
        index + 1
    } else {
        index
    }
}

impl BrowserView {
    fn reorder_tabs(&mut self, dragged: &str, target: &str, cx: &mut Context<Self>) {
        let index = |id: &str| self.tabs.iter().position(|tab| tab_id(tab.id) == id);
        let (Some(from), Some(to)) = (index(dragged), index(target)) else {
            return;
        };
        if from == to {
            return;
        }
        let tab = self.tabs.remove(from);
        self.tabs.insert(to, tab);
        self.active_tab = moved_index(self.active_tab, from, to);
        self.split_tab = self.split_tab.map(|index| moved_index(index, from, to));
        self.persist_data();
        cx.notify();
    }

    pub(super) fn cycle_tab(
        &mut self,
        previous: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let count = self.tabs.len();
        if count > 1 {
            let step = if previous { count - 1 } else { 1 };
            self.switch_tab((self.active_tab + step) % count, window, cx);
        }
    }

    pub(super) fn render_tabs(
        &mut self,
        tokens: &Tokens,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let ink = materials::bar_inks(tokens).0;
        let mut tools = div().flex().items_center();
        // The pinned grouped pane has no accessory or middle-click callback.
        if let Some(active) = self.active_tab_ref().filter(|t| t.is_audible || t.is_muted) {
            let view_id = active.id;
            let icon = if active.is_muted {
                IconName::VolumeX
            } else {
                IconName::Volume2
            };
            tools = tools.child(button::icon_button(
                "rweb-tab-mute",
                "Mute tab",
                icons::icon(icon, ink),
                Some(active.is_muted),
                true,
                tokens,
                cx.listener(move |this, _, _, cx| {
                    if let Some(tab) = this.tabs.iter_mut().find(|t| t.id == view_id)
                        && this
                            .engine
                            .send(ViewCommand::ToggleMute { view_id })
                            .is_ok()
                    {
                        tab.is_muted = !tab.is_muted;
                        cx.notify();
                    }
                }),
            ));
        }
        tools = tools.child(button::icon_button(
            "rweb-new-tab",
            "New tab",
            div().text_sm().text_color(ink).child("+"),
            None,
            true,
            tokens,
            cx.listener(|this, _, window, cx| {
                this.create_tab_internal(NEWTAB_URL.to_owned(), false, true, window, cx);
                window.focus(&this.omnibox.read(cx).focus_handle(cx), cx);
            }),
        ));

        let groups = self
            .tabs
            .iter()
            .enumerate()
            .map(|(index, state)| {
                let id = tab_id(state.id);
                let title = state.display_title();
                let close: tab::TabCloseHandler =
                    Box::new(cx.listener(move |this, _, window, cx| {
                        this.close_tab(index, window, cx);
                        window.focus(&this.viewport_focus, cx);
                    }));
                let pane = tab::GroupedTabPane {
                    id: id.clone().into(),
                    close_label: format!("Close {title}").into(),
                    label: title.into(),
                    icon: Some(if state.is_private {
                        IconName::AppWindow
                    } else {
                        IconName::LayoutDashboard
                    }),
                    on_select: Box::new(cx.listener(move |this, _, window, cx| {
                        this.switch_tab(index, window, cx);
                        window.focus(&this.viewport_focus, cx);
                    })),
                    on_close: (self.tabs.len() > 1).then_some(close),
                };
                tab::GroupedTabEntry {
                    id: id.into(),
                    panes: vec![pane],
                    on_close_group: None,
                    close_group_label: "Close tab".into(),
                }
            })
            .collect();
        let reorder = cx.weak_entity();
        let cycle = cx.weak_entity();
        let owner = cx.entity_id();
        let strip = tab::GroupedTabStrip::new(
            "rweb-tab-strip",
            "Open tabs",
            groups,
            tab::TabStyle::from_tokens(tokens),
        )
        .active(self.active_tab, 0)
        .with_width(f32::from(window.viewport_size().width) - 20.)
        .with_reveal(self.tab_reveal.clone())
        .with_reveal_change(move |_, cx| cx.notify(owner))
        .with_reorder(move |from, to, _, cx| {
            let _ = reorder.update(cx, |this, cx| this.reorder_tabs(from, to, cx));
        })
        .with_cycle(move |previous, window, cx| {
            let _ = cycle.update(cx, |this, cx| this.cycle_tab(previous, window, cx));
        });
        let tabs = self.scrollable_tabs(strip, tokens, window, cx);
        tab::tab_strip(
            "rweb-titlebar",
            tabs,
            Some(tools.into_any_element()),
            |_, window, _| window.start_window_move(),
        )
        .into_any_element()
    }

    fn scrollable_tabs(
        &mut self,
        strip: tab::GroupedTabStrip,
        tokens: &Tokens,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let metrics = strip.metrics;
        let width = strip.width.unwrap_or_default();
        let layout =
            tab::GroupedTabLayout::new(width, &vec![1; self.tabs.len()], self.active_tab, &metrics);
        if !layout.arrows {
            self.tab_scroll = TabScroll::default();
            return tab::grouped_tabs(strip, tokens, window, cx).into_any_element();
        }
        let step = layout.width + metrics.gap;
        let visible = step * layout.count as f32 - metrics.gap;
        let limit = (self.tabs.len() - layout.count) as f32 * step;
        let scroll = &mut self.tab_scroll;
        let layout_key = (self.active_tab, visible);
        if scroll.last_layout != Some(layout_key) || scroll.target > limit {
            let left = self.active_tab as f32 * step;
            let target = scroll
                .target
                .clamp((left + layout.width - visible).max(0.), left)
                .min(limit);
            scroll.move_to(target, scroll.last_layout.is_none());
            scroll.last_layout = Some(layout_key);
        }
        scroll.advance(tokens, window);
        // Give the component room for every pane so adjacent panes enter the
        // clip continuously. Keep the cycle controls fixed outside that clip.
        let full_width = visible + limit + metrics.shoulder + 2. * metrics.gutter;
        let cycle = strip.on_cycle.clone();
        let strip = strip
            .with_metrics(tab::GroupedTabMetrics {
                max_width: layout.width,
                ..metrics
            })
            .with_width(full_width + 1.);
        let mut row = div().flex().items_center().child(
            div()
                .w(px(visible))
                .overflow_hidden()
                .on_scroll(cx.listener(move |this, event, _, cx| {
                    this.tab_scroll.wheel(event, limit, step);
                    cx.stop_propagation();
                    cx.notify();
                }))
                .child(
                    div()
                        .relative()
                        .left(px(-scroll.offset))
                        .w(px(visible + limit))
                        .child(tab::grouped_tabs(strip, tokens, window, cx)),
                ),
        );
        if let Some(cycle) = cycle {
            for (previous, id, label, icon) in [
                (
                    true,
                    "rweb-tab-strip-prev",
                    "Previous tab",
                    IconName::ArrowLeft,
                ),
                (
                    false,
                    "rweb-tab-strip-next",
                    "Next tab",
                    IconName::ChevronRight,
                ),
            ] {
                let handler = cycle.clone();
                row = row.child(button::icon_button(
                    id,
                    label,
                    icons::icon(icon, materials::bar_inks(tokens).0),
                    None,
                    true,
                    tokens,
                    move |_, window, cx| handler(previous, window, cx),
                ));
            }
        }
        row.into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ui_tabs_wheel_eases_notches_and_tracks_precise_motion() {
        use gpui::{ScrollDelta, point};
        let mut scroll = TabScroll::default();
        let mut event = ScrollEvent {
            delta: ScrollDelta::Lines(point(0., -1.)),
            ..Default::default()
        };
        scroll.wheel(&event, 180., 100.);
        assert_eq!((scroll.offset, scroll.target), (0., 100.));
        assert!(scroll.motion.is_some());
        scroll.wheel(&event, 180., 100.);
        assert_eq!(scroll.target, 180.);
        event.delta = ScrollDelta::Pixels(point(px(-32.), px(0.)));
        scroll.wheel(&event, 180., 100.);
        assert_eq!((scroll.offset, scroll.target), (32., 32.));
        assert!(scroll.motion.is_none());
        event.delta = ScrollDelta::Lines(point(0., 1.));
        scroll.wheel(&event, 180., 100.);
        assert_eq!(scroll.target, 0.);
    }

    #[test]
    fn test_ui_tabs_reorder_preserves_active_and_split_views() {
        for from in 0..5 {
            for to in 0..5 {
                let mut ids = vec![0, 1, 2, 3, 4];
                let moved = ids.remove(from);
                ids.insert(to, moved);
                for original in 0..5 {
                    assert_eq!(ids[moved_index(original, from, to)], original);
                }
            }
        }
    }
}
