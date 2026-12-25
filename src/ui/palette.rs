use crate::store::BrowserData;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PaletteAction {
    SwitchTab(usize),
    Navigate(String),
    NewTab,
    NewPrivateTab,
    ToggleSplitView,
    ToggleBookmarksBar,
    ClearHistory,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PaletteItem {
    pub badge: &'static str,
    pub title: String,
    pub subtitle: String,
    pub action: PaletteAction,
}

pub fn build_palette_items(
    query: &str,
    tabs: &[(String, String, bool)],
    data: &BrowserData,
) -> Vec<PaletteItem> {
    let needle = query.trim().to_ascii_lowercase();
    let mut items = Vec::new();

    for (index, (title, url, is_private)) in tabs.iter().enumerate() {
        let badge = if *is_private { "PRIVATE" } else { "TAB" };
        if matches_query(&needle, title, url) {
            items.push(PaletteItem {
                badge,
                title: title.clone(),
                subtitle: url.clone(),
                action: PaletteAction::SwitchTab(index),
            });
        }
    }

    for bookmark in &data.bookmarks {
        if matches_query(&needle, &bookmark.title, &bookmark.url) {
            items.push(PaletteItem {
                badge: "BOOKMARK",
                title: bookmark.title.clone(),
                subtitle: bookmark.url.clone(),
                action: PaletteAction::Navigate(bookmark.url.clone()),
            });
        }
    }

    for entry in data.history.iter().take(20) {
        if matches_query(&needle, &entry.title, &entry.url) {
            items.push(PaletteItem {
                badge: "HISTORY",
                title: entry.title.clone(),
                subtitle: entry.url.clone(),
                action: PaletteAction::Navigate(entry.url.clone()),
            });
        }
    }

    let commands = [
        ("New Tab", "Open a new tab (Ctrl+T)", PaletteAction::NewTab),
        (
            "New Private Tab",
            "Open an ephemeral tab (Ctrl+Shift+N)",
            PaletteAction::NewPrivateTab,
        ),
        (
            "Toggle Split View",
            "Show two tabs side by side (Ctrl+\\)",
            PaletteAction::ToggleSplitView,
        ),
        (
            "Toggle Bookmarks Bar",
            "Show or hide the bookmarks bar (Ctrl+Shift+B)",
            PaletteAction::ToggleBookmarksBar,
        ),
        (
            "Clear History",
            "Remove all browsing history",
            PaletteAction::ClearHistory,
        ),
    ];

    for (title, subtitle, action) in commands {
        if matches_query(&needle, title, subtitle) {
            items.push(PaletteItem {
                badge: "CMD",
                title: title.to_owned(),
                subtitle: subtitle.to_owned(),
                action,
            });
        }
    }

    items.truncate(16);
    items
}

fn matches_query(needle: &str, title: &str, subtitle: &str) -> bool {
    needle.is_empty()
        || title.to_ascii_lowercase().contains(needle)
        || subtitle.to_ascii_lowercase().contains(needle)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_palette_filters_tabs_bookmarks_and_commands() {
        let mut data = BrowserData::default();
        data.toggle_bookmark("https://ladybird.org", "Ladybird");
        let tabs = vec![("Example".into(), "https://example.com".into(), false)];
        let all = build_palette_items("", &tabs, &data);
        assert!(all.len() >= 4);

        let filtered = build_palette_items("private", &tabs, &data);
        assert!(
            filtered
                .iter()
                .any(|item| item.action == PaletteAction::NewPrivateTab)
        );
        assert!(!filtered.iter().any(|item| item.title == "Example"));
    }
}
