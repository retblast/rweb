//! Browser actions supplied to the Meniscus command palette.
use super::BrowserView;
use crate::{backend::ViewId, store::BrowserData};
use gpui::{Context, SharedString, Window};
use meniscus_ui::{icons::IconName, palette::PaletteItem};
use std::collections::HashMap;

#[derive(Debug, PartialEq, Eq)]
pub(super) enum PaletteAction {
    SwitchTab(ViewId),
    Navigate(String),
    NewTab,
    NewPrivateTab,
    ToggleSplitView,
    ToggleBookmarksBar,
    ClearHistory,
}

impl BrowserView {
    pub(super) fn toggle_palette(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.palette.read(cx).is_open() {
            self.palette
                .update(cx, |palette, cx| palette.close(window, cx));
            return;
        }
        let tabs = self.tabs.iter().map(|tab| {
            (
                tab.id,
                tab.display_title(),
                tab.url.as_str(),
                tab.is_private,
            )
        });
        let (items, actions) = palette_items(tabs, &self.data);
        self.palette_actions = actions;
        self.palette
            .update(cx, |palette, cx| palette.open(items, window, cx));
    }
}

fn palette_items<'a>(
    tabs: impl Iterator<Item = (ViewId, String, &'a str, bool)>,
    data: &BrowserData,
) -> (Vec<PaletteItem>, HashMap<SharedString, PaletteAction>) {
    let mut items = Vec::new();
    let mut actions = HashMap::new();
    let mut add = |item: PaletteItem, action| {
        actions.insert(item.id.clone(), action);
        items.push(item);
    };
    // View IDs survive reordering while the palette is open.
    for (id, title, url, private) in tabs {
        let icon = if private {
            IconName::VenetianMask
        } else {
            IconName::Globe
        };
        add(
            PaletteItem::new(format!("tab-{id}"), title)
                .with_icon(icon)
                .with_subtitle(url.to_owned()),
            PaletteAction::SwitchTab(id),
        );
    }
    for (index, bookmark) in data.bookmarks.iter().enumerate() {
        add(
            PaletteItem::new(format!("bookmark-{index}"), bookmark.title.clone())
                .with_icon(IconName::Star)
                .with_subtitle(bookmark.url.clone()),
            PaletteAction::Navigate(bookmark.url.clone()),
        );
    }
    for (index, entry) in data.history.iter().take(20).enumerate() {
        add(
            PaletteItem::new(format!("history-{index}"), entry.title.clone())
                .with_icon(IconName::RotateCcwClock)
                .with_subtitle(entry.url.clone()),
            PaletteAction::Navigate(entry.url.clone()),
        );
    }
    for (id, title, icon, shortcut, action) in [
        (
            "new-tab",
            "New Tab",
            IconName::Plus,
            "Control+T",
            PaletteAction::NewTab,
        ),
        (
            "new-private-tab",
            "New Private Tab",
            IconName::VenetianMask,
            "Control+Shift+N",
            PaletteAction::NewPrivateTab,
        ),
        (
            "split",
            "Toggle Split View",
            IconName::Columns2,
            "Control+\\",
            PaletteAction::ToggleSplitView,
        ),
        (
            "bookmarks-bar",
            "Toggle Bookmarks Bar",
            IconName::Bookmark,
            "Control+Shift+B",
            PaletteAction::ToggleBookmarksBar,
        ),
    ] {
        add(
            PaletteItem::new(id, title)
                .with_icon(icon)
                .with_badge(shortcut),
            action,
        );
    }
    add(
        PaletteItem::new("clear-history", "Clear History").with_icon(IconName::Trash),
        PaletteAction::ClearHistory,
    );
    (items, actions)
}

#[cfg(test)]
mod tests {
    use super::*;
    use meniscus_ui::palette::default_matches;

    #[test]
    fn test_ui_palette_items_keep_view_ids_and_search_urls() {
        let mut data = BrowserData::default();
        data.toggle_bookmark("https://ladybird.org", "Browser");
        let tabs = [(42, "Example".into(), "https://example.org", false)];
        let (items, actions) = palette_items(tabs.into_iter(), &data);
        assert_eq!(items.len(), actions.len());
        assert_eq!(actions.get("tab-42"), Some(&PaletteAction::SwitchTab(42)));
        let matches: Vec<_> = items
            .iter()
            .filter(|item| default_matches(item, "LADYBIRD"))
            .map(|item| item.id.as_ref())
            .collect();
        assert_eq!(matches, ["bookmark-0"]);
    }

    #[test]
    fn test_ui_palette_commands_remain_searchable_after_many_tabs() {
        let tabs = (1..=32).map(|id| (id, "Example".into(), "about:blank", false));
        let (items, actions) = palette_items(tabs, &BrowserData::default());
        let private = items.iter().find(|item| default_matches(item, "private"));
        assert_eq!(
            private.and_then(|item| actions.get(&item.id)),
            Some(&PaletteAction::NewPrivateTab)
        );
    }
}
