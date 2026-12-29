use super::browser_view::BrowserView;
use crate::{
    backend::{ViewCommand, ViewId},
    startpage::NEWTAB_URL,
};
use gpui::{AnyElement, Context, Window, div, prelude::*, px};
use meniscus_core::theme::Tokens;
use meniscus_ui::{
    button, controls,
    icons::{self, IconName},
    materials, tab,
};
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

    pub(super) fn render_tabs_folder(
        &mut self,
        tokens: &Tokens,
        window: &Window,
        cx: &mut Context<Self>,
        panel_content: AnyElement,
    ) -> AnyElement {
        let strip = self.build_tab_strip(tokens, window, cx);
        let panel = controls::block_panel_press(
            div()
                .id("rweb-tab-panel")
                .flex()
                .flex_col()
                .size_full()
                .min_h_0()
                .rounded(px(tab::TabStyle::from_tokens(tokens).panel_radius))
                .overflow_hidden()
                .child(panel_content),
        )
        .into_any_element();
        let folder = tab::grouped_tabs_folder(
            strip,
            panel,
            |_, window, _| window.start_window_move(),
            tokens,
            window,
            cx,
        );
        folder.into_any_element()
    }

    fn build_tab_strip(
        &mut self,
        tokens: &Tokens,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> tab::GroupedTabStrip {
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
            icons::sized_icon(IconName::Plus, 14., ink),
            None,
            true,
            tokens,
            cx.listener(|this, _, window, cx| {
                this.create_tab_internal(NEWTAB_URL.to_owned(), false, true, window, cx);
                this.focus_address(window, cx);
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
                let mut pane = tab::GroupedTabPane::new(
                    id.clone(),
                    title.clone(),
                    Box::new(cx.listener(move |this, _, window, cx| {
                        this.switch_tab(index, window, cx);
                        window.focus(&this.viewport_focus, cx);
                    })),
                );
                pane.icon = Some(if state.is_private {
                    IconName::AppWindow
                } else {
                    IconName::Globe
                });
                pane.close_label = format!("Close {title}").into();
                pane.middle_click_close = true;
                pane.on_close = (self.tabs.len() > 1).then_some(close);
                // Loading state: a small status dot in the tab itself.
                // Ladybird reports only is_loading (no progress percent),
                // so there is no determinate bar to draw.
                if state.is_loading {
                    pane.status = Some(
                        div()
                            .w(px(8.))
                            .h(px(8.))
                            .rounded_full()
                            .bg(gpui::rgba(
                                (u32::from(tokens.colors.accent.red) << 24)
                                    | (u32::from(tokens.colors.accent.green) << 16)
                                    | (u32::from(tokens.colors.accent.blue) << 8)
                                    | u32::from(tokens.colors.accent.alpha),
                            ))
                            .into_any_element(),
                    );
                }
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
        // Blend the active ear face softly toward the active page's
        // background so the ear reads as part of the page. The panel
        // keeps its own radius and clipping in the library; only the
        // ear face colour changes here.
        let mut tab_style = tab::TabStyle::from_tokens(tokens);
        if let Some(active) = self.active_tab_ref() {
            tab_style =
                tab_style.with_embedded_surface_blend(meniscus_core::theme::Color::from_rgb(
                    active.bg_rgb[0],
                    active.bg_rgb[1],
                    active.bg_rgb[2],
                ));
        }
        self.tab_reveal
            .update(window, tokens.preferences().reduced_motion, true);
        tab::GroupedTabStrip::new("rweb-tab-strip", "Open tabs", groups, tab_style)
            .active(self.active_tab, 0)
            .with_reveal(self.tab_reveal.clone())
            .with_reveal_change(move |_, cx| cx.notify(owner))
            .with_reorder(move |from, to, _, cx| {
                if let Err(err) = reorder.update(cx, |this, cx| this.reorder_tabs(from, to, cx)) {
                    log::warn!("tab reorder failed: {err}");
                }
            })
            .with_cycle(move |previous, window, cx| {
                if let Err(err) = cycle.update(cx, |this, cx| this.cycle_tab(previous, window, cx))
                {
                    log::warn!("tab cycle failed: {err}");
                }
            })
            .with_trailing(tools)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
