use gpui::{AnyElement, Focusable, SharedString, Window, div, prelude::*, px};
use meniscus_core::theme::Tokens;
use meniscus_ui::{
    button, controls,
    icons::{self, IconName},
    level, materials, panel,
    row::Row,
    slider,
    text_input::Input,
    toggle,
};

use super::browser_view::{BrowserView, DrawerTab, truncate_label};
use crate::startpage::NEWTAB_URL;

const MIN_ZOOM: f64 = 0.5;
const MAX_ZOOM: f64 = 3.0;

fn zoom_to_slider(zoom: f64) -> u8 {
    let fraction = (zoom.clamp(MIN_ZOOM, MAX_ZOOM) - MIN_ZOOM) / (MAX_ZOOM - MIN_ZOOM);
    (fraction * 100.0).round() as u8
}

fn slider_to_zoom(value: u8) -> f64 {
    MIN_ZOOM + f64::from(value) * (MAX_ZOOM - MIN_ZOOM) / 100.0
}

impl BrowserView {
    pub(super) fn render_drawer(
        &self,
        tokens: &Tokens,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (_, ink, muted) = materials::frost_palette(tokens);
        let zoom = self.active_tab_ref().map_or(1.0, |tab| tab.zoom);
        let filter_input = self.library_filter.read(cx);
        let filter = filter_input.value().to_ascii_lowercase();
        let filter_focused = filter_input.focus_handle(cx).is_focused(window);
        let section = controls::segmented("rweb-library-segmented", tokens)
            .with_choice(
                "rweb-drawer-bookmarks",
                "Bookmarks",
                self.drawer_tab == DrawerTab::Bookmarks,
                cx.listener(|this, _, _, cx| {
                    this.drawer_tab = DrawerTab::Bookmarks;
                    this.drawer_scroll.cancel();
                    this.drawer_scroll.set_offset(Default::default());
                    cx.notify();
                }),
            )
            .with_choice(
                "rweb-drawer-history",
                "History",
                self.drawer_tab == DrawerTab::History,
                cx.listener(|this, _, _, cx| {
                    this.drawer_tab = DrawerTab::History;
                    this.drawer_scroll.cancel();
                    this.drawer_scroll.set_offset(Default::default());
                    cx.notify();
                }),
            )
            .finish()
            .aria_label("Library sections");
        let header = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .justify_between()
            .gap(px(6.))
            .child(section)
            .child(button::icon_button(
                "rweb-drawer-close",
                "Close drawer",
                icons::sized_icon(IconName::X, 13., ink),
                None,
                true,
                tokens,
                cx.listener(|this, _, window, cx| {
                    this.drawer_open = false;
                    window.focus(&this.viewport_focus, cx);
                    cx.notify();
                }),
            ));

        let view = cx.weak_entity();
        let zoom_well = level::Well::new("rweb-zoom-well")
            .aria_label("Zoom level")
            .child(level::header(
                IconName::Search,
                "Zoom",
                format!("{:.0}%", zoom * 100.0),
                tokens,
            ))
            .child(slider::slider(
                "rweb-zoom-slider",
                "Zoom level",
                Some(zoom_to_slider(zoom)),
                move |value, _, cx| {
                    if let Err(err) = view.update(cx, |this, cx| {
                        this.set_active_zoom(slider_to_zoom(value), cx);
                    }) {
                        log::warn!("zoom slider update failed: {err}");
                    }
                },
                tokens,
            ))
            .build(tokens);

        let actions = div()
            .flex()
            .flex_shrink_0()
            .items_center()
            .justify_between()
            .gap(px(6.))
            .child(
                div().flex_1().min_w_0().child(
                    toggle::row(
                        "rweb-toggle-bm-bar",
                        "Bookmarks bar",
                        self.data.show_bookmarks_bar,
                        tokens,
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.data.show_bookmarks_bar = !this.data.show_bookmarks_bar;
                        this.persist_data();
                        cx.notify();
                    })),
                ),
            )
            .child(button::button(
                "rweb-new-private-btn",
                "New private tab",
                div().text_xs().text_color(ink).child("Private tab"),
                None,
                true,
                tokens,
                cx.listener(|this, _, window, cx| {
                    this.drawer_open = false;
                    this.create_tab_internal(NEWTAB_URL.to_owned(), true, true, window, cx);
                }),
            ));

        let field = controls::field("rweb-library-filter".into(), filter_focused, tokens)
            .text_color(ink)
            .h(px(30.))
            .px(px(10.))
            .flex()
            .flex_shrink_0()
            .items_center()
            .child(
                div().flex_1().min_w_0().h_full().child(
                    Input::new(&self.library_filter)
                        .with_tokens(tokens)
                        .w_full(),
                ),
            );
        let rows = self.render_library_rows(&filter, tokens, cx);
        let list = controls::reveal_focus(
            div()
                .id("rweb-library-list")
                .flex_1()
                .min_h_0()
                .rounded(px(tokens.radii.container))
                .overflow_hidden()
                .overflow_y_scroll(),
            &self.drawer_scroll,
            tokens,
        )
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(4.))
                .when(rows.is_empty(), |list| {
                    let text = match self.drawer_tab {
                        DrawerTab::Bookmarks => "No bookmarks.",
                        DrawerTab::History => "No history.",
                    };
                    list.child(
                        div()
                            .id("rweb-library-empty")
                            .text_xs()
                            .text_color(muted)
                            .child(text),
                    )
                })
                .children(rows),
        );

        // Anchored inside the viewport container (top/right 12), so
        // size from the measured viewport in logical px, not the window.
        let dpr = window.scale_factor();
        let (dev_w, dev_h) = self.viewport_size.get();
        let height = (dev_h as f32 / dpr - 24.).max(0.);
        let width = (dev_w as f32 / dpr - 24.).clamp(0., 320.);
        let content = div()
            .w(px(width))
            .h(px(height))
            .p(px(12.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .child(header)
            .child(zoom_well)
            .child(actions)
            .child(field)
            .child(list);
        div()
            .absolute()
            .right(px(12.))
            .top(px(12.))
            .occlude()
            .child(panel::frost_panel("rweb-drawer", 1., content, tokens))
            .into_any_element()
    }

    fn render_library_rows(
        &self,
        filter: &str,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let (_, _, muted) = materials::frost_palette(tokens);
        let matches = |title: &str, url: &str| {
            filter.is_empty()
                || title.to_ascii_lowercase().contains(filter)
                || url.to_ascii_lowercase().contains(filter)
        };
        let entries: Vec<_> = match self.drawer_tab {
            DrawerTab::Bookmarks => self
                .data
                .bookmarks
                .iter()
                .filter(|item| matches(&item.title, &item.url))
                .take(20)
                .map(|item| (&item.title, &item.url, None))
                .collect(),
            DrawerTab::History => self
                .data
                .history
                .iter()
                .filter(|item| matches(&item.title, &item.url))
                .take(25)
                .map(|item| (&item.title, &item.url, Some(item.visited_at)))
                .collect(),
        };

        let mut rows = Vec::new();
        if self.drawer_tab == DrawerTab::History && !entries.is_empty() {
            rows.push(
                Row::new("rweb-clear-history", "Clear all history")
                    .on_click(cx.listener(|this, _, window, cx| {
                        this.data.clear_history();
                        this.persist_data();
                        window.focus(&this.library_filter.read(cx).focus_handle(cx), cx);
                        cx.notify();
                    }))
                    .build(tokens),
            );
        }
        for (index, (title, url, visited_at)) in entries.into_iter().enumerate() {
            let (prefix, remove_label) = match self.drawer_tab {
                DrawerTab::Bookmarks => ("bm", "Remove bookmark"),
                DrawerTab::History => ("hist", "Delete history entry"),
            };
            let url_nav = url.clone();
            let url_delete = url.clone();
            rows.push(
                div()
                    .flex()
                    .items_center()
                    .gap(px(4.))
                    .child(
                        div().flex_1().min_w_0().child(
                            Row::new(format!("rweb-{prefix}-{index}"), truncate_label(title, 26))
                                .aria_label(url.clone())
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.drawer_open = false;
                                    this.navigate_active(&url_nav, window, cx);
                                }))
                                .build(tokens),
                        ),
                    )
                    .child(button::icon_button(
                        SharedString::from(format!("rweb-{prefix}-del-{index}")),
                        remove_label,
                        icons::sized_icon(IconName::X, 11., muted),
                        None,
                        true,
                        tokens,
                        cx.listener(move |this, _, window, cx| {
                            if let Some(visited_at) = visited_at {
                                this.data.remove_history_entry(&url_delete, visited_at);
                            } else {
                                this.data.remove_bookmark(&url_delete);
                            }
                            this.persist_data();
                            window.focus(&this.library_filter.read(cx).focus_handle(cx), cx);
                            cx.notify();
                        }),
                    ))
                    .into_any_element(),
            );
        }
        rows
    }
}

#[cfg(test)]
mod tests {
    use super::{slider_to_zoom, zoom_to_slider};

    #[test]
    fn test_library_zoom_slider_mapping() {
        for (zoom, position) in [(0.5, 0), (1.0, 20), (1.75, 50), (3.0, 100)] {
            assert_eq!(zoom_to_slider(zoom), position);
            assert_eq!(slider_to_zoom(position), zoom);
        }
        assert_eq!(zoom_to_slider(0.25), 0);
        assert_eq!(zoom_to_slider(4.0), 100);
    }
}
