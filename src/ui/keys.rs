use super::BrowserView;
use crate::{
    backend::{ViewCommand, modifiers},
    startpage::NEWTAB_URL,
};
use gpui::{Context, Focusable, KeyDownEvent, KeyUpEvent, Modifiers, Window};

pub fn map_modifiers(mods: &Modifiers) -> u32 {
    let mut out = modifiers::NONE;
    if mods.alt {
        out |= modifiers::ALT;
    }
    if mods.control {
        out |= modifiers::CTRL;
    }
    if mods.shift {
        out |= modifiers::SHIFT;
    }
    if mods.platform {
        out |= modifiers::SUPER;
    }
    out
}

pub fn map_key_code(key: &str) -> (u32, u32) {
    let lower = key.to_ascii_lowercase();
    match lower.as_str() {
        "escape" => (1, 0),
        "tab" => (2, '\t' as u32),
        "backspace" => (3, 0x08),
        "enter" | "return" => (4, '\r' as u32),
        "insert" => (5, 0),
        "delete" => (6, 0x7f),
        "home" => (7, 0),
        "end" => (8, 0),
        "left" | "arrowleft" => (9, 0),
        "up" | "arrowup" => (10, 0),
        "right" | "arrowright" => (11, 0),
        "down" | "arrowdown" => (12, 0),
        "pageup" => (13, 0),
        "pagedown" => (14, 0),
        "space" | " " => (15, ' ' as u32),
        "f1" => (16, 0),
        "f2" => (17, 0),
        "f3" => (18, 0),
        "f4" => (19, 0),
        "f5" => (20, 0),
        "f6" => (21, 0),
        "f7" => (22, 0),
        "f8" => (23, 0),
        "f9" => (24, 0),
        "f10" => (25, 0),
        "f11" => (26, 0),
        "f12" => (27, 0),
        _ => {
            let mut chars = key.chars();
            if let (Some(ch), None) = (chars.next(), chars.next()) {
                (0, ch as u32)
            } else {
                (0, 0)
            }
        }
    }
}

impl BrowserView {
    pub(super) fn handle_global_keydown(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mods = &event.keystroke.modifiers;
        let key = event.keystroke.key.as_str();
        if mods.control && key.eq_ignore_ascii_case("l")
            || mods.alt && key.eq_ignore_ascii_case("d")
        {
            self.focus_address(window, cx);
            cx.stop_propagation();
            return;
        }
        if mods.control && mods.shift && key.eq_ignore_ascii_case("n") {
            self.create_tab_internal(NEWTAB_URL.to_owned(), true, true, window, cx);
            self.focus_address(window, cx);
            cx.stop_propagation();
            return;
        }
        if mods.control && key.eq_ignore_ascii_case("t") {
            self.create_tab_internal(NEWTAB_URL.to_owned(), false, true, window, cx);
            self.focus_address(window, cx);
            cx.stop_propagation();
            return;
        }
        if mods.control && key.eq_ignore_ascii_case("w") {
            self.close_tab(self.active_tab, window, cx);
            cx.stop_propagation();
            return;
        }
        if mods.control && mods.shift && key.eq_ignore_ascii_case("b") {
            self.data.show_bookmarks_bar = !self.data.show_bookmarks_bar;
            self.persist_data();
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if mods.control && key == "\\" {
            self.toggle_split_view(cx);
            cx.stop_propagation();
            return;
        }
        if (mods.control && key.eq_ignore_ascii_case("r")) || key.eq_ignore_ascii_case("f5") {
            if let Some(tab) = self.active_tab_ref() {
                let _ = self.engine.send(ViewCommand::Reload {
                    view_id: tab.id,
                    bypass_cache: mods.shift,
                });
            }
            cx.stop_propagation();
            return;
        }
        if mods.alt && key.eq_ignore_ascii_case("left") {
            if let Some(tab) = self.active_tab_ref()
                && tab.can_go_back
            {
                let _ = self.engine.send(ViewCommand::GoBack { view_id: tab.id });
            }
            cx.stop_propagation();
            return;
        }
        if mods.alt && key.eq_ignore_ascii_case("right") {
            if let Some(tab) = self.active_tab_ref()
                && tab.can_go_forward
            {
                let _ = self.engine.send(ViewCommand::GoForward { view_id: tab.id });
            }
            cx.stop_propagation();
            return;
        }
        if mods.control && key.eq_ignore_ascii_case("tab") {
            self.cycle_tab(mods.shift, window, cx);
            cx.stop_propagation();
            return;
        }
        if mods.control && (key == "=" || key == "+") {
            let next = self.active_tab_ref().map_or(1.1, |t| t.zoom + 0.1);
            self.set_active_zoom(next, cx);
            cx.stop_propagation();
            return;
        }
        if mods.control && key == "-" {
            let next = self.active_tab_ref().map_or(0.9, |t| t.zoom - 0.1);
            self.set_active_zoom(next, cx);
            cx.stop_propagation();
            return;
        }
        if mods.control && key == "0" {
            self.set_active_zoom(1.0, cx);
            cx.stop_propagation();
            return;
        }
        if mods.control && key.eq_ignore_ascii_case("f") {
            self.find_open = true;
            let focus = self.find_input.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if mods.control && key.eq_ignore_ascii_case("d") {
            self.toggle_bookmark(cx);
            cx.stop_propagation();
            return;
        }
        if mods.control && key.eq_ignore_ascii_case("h") {
            self.drawer_open = !self.drawer_open;
            if self.drawer_open {
                window.focus(&self.library_filter.read(cx).focus_handle(cx), cx);
            } else {
                window.focus(&self.viewport_focus, cx);
            }
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if key.eq_ignore_ascii_case("escape") {
            if self.context_menu_pos.is_some() {
                self.context_menu_pos = None;
                window.focus(&self.viewport_focus, cx);
                cx.notify();
                cx.stop_propagation();
                return;
            }
            if self.site_info_open {
                self.site_info_open = false;
                window.focus(&self.viewport_focus, cx);
                cx.notify();
                cx.stop_propagation();
                return;
            }
            if self.find_open {
                self.close_find(window, cx);
                cx.stop_propagation();
                return;
            }
            if self.drawer_open {
                self.drawer_open = false;
                window.focus(&self.viewport_focus, cx);
                cx.notify();
                cx.stop_propagation();
                return;
            }
            if let Some(tab) = self.active_tab_ref()
                && tab.is_loading
            {
                let _ = self.engine.send(ViewCommand::Stop { view_id: tab.id });
                cx.stop_propagation();
                return;
            }
        }

        if self.viewport_focus.is_focused(window)
            && let Some(tab) = self.active_tab_ref()
        {
            if mods.control && key.eq_ignore_ascii_case("c") {
                let _ = self
                    .engine
                    .send(ViewCommand::CopySelection { view_id: tab.id });
                cx.stop_propagation();
                return;
            }
            if mods.control && key.eq_ignore_ascii_case("x") {
                let _ = self
                    .engine
                    .send(ViewCommand::CutSelection { view_id: tab.id });
                cx.stop_propagation();
                return;
            }
            if mods.control && key.eq_ignore_ascii_case("a") {
                let _ = self.engine.send(ViewCommand::SelectAll { view_id: tab.id });
                cx.stop_propagation();
                return;
            }
            if mods.control && key.eq_ignore_ascii_case("v") {
                if let Some(item) = cx.read_from_clipboard()
                    && let Some(text) = item.text()
                {
                    let _ = self.engine.send(ViewCommand::PasteText {
                        view_id: tab.id,
                        text,
                    });
                }
                cx.stop_propagation();
                return;
            }

            let (code, cp) = map_key_code(key);
            let view_id = tab.id;
            self.pressed_keys.insert(key.to_owned(), view_id);
            let mapped_mods = map_modifiers(mods);
            let _ = self.engine.send(ViewCommand::Key {
                view_id,
                is_key_down: true,
                key_code: code,
                modifiers: mapped_mods,
                code_point: cp,
                repeat: event.is_held,
            });
        }
    }

    pub(super) fn handle_global_keyup(
        &mut self,
        event: &KeyUpEvent,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        // Only return a release to the page that received the key press.
        if let Some(view_id) = self.pressed_keys.remove(event.keystroke.key.as_str())
            && self.tabs.iter().any(|t| t.id == view_id)
        {
            let (code, cp) = map_key_code(event.keystroke.key.as_str());
            let mapped_mods = map_modifiers(&event.keystroke.modifiers);
            let _ = self.engine.send(ViewCommand::Key {
                view_id,
                is_key_down: false,
                key_code: code,
                modifiers: mapped_mods,
                code_point: cp,
                repeat: false,
            });
        }
    }

    pub(super) fn focus_address(&self, window: &mut Window, cx: &mut Context<Self>) {
        self.omnibox.update(cx, |input, cx| {
            input.focus(window, cx);
            input.select_all(cx);
        });
    }

    // Capture the switcher shortcut before a focused text field consumes Ctrl+A.
    pub(super) fn capture_switcher(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mods = event.keystroke.modifiers;
        let key = event.keystroke.key.as_str();
        if mods.control
            && (key.eq_ignore_ascii_case("k") || (mods.shift && key.eq_ignore_ascii_case("a")))
        {
            self.toggle_palette(window, cx);
            cx.stop_propagation();
        }
    }
}
