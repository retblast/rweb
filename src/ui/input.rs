use super::{BrowserView, keys, palette};
use crate::{
    backend::{MouseButton as LMouseButton, MouseEventType, ViewCommand},
    startpage::NEWTAB_URL,
};
use gpui::{
    Context, Focusable, KeyDownEvent, KeyUpEvent, MouseButton, MouseDownEvent, MouseMoveEvent,
    MouseUpEvent, ScrollDelta, ScrollEvent, Window,
};

impl BrowserView {
    pub(super) fn handle_global_keydown(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mods = &event.keystroke.modifiers;
        let key = event.keystroke.key.as_str();
        let omnibox_focused = self.omnibox.read(cx).focus_handle(cx).is_focused(window);
        let find_focused = self.find_input.read(cx).focus_handle(cx).is_focused(window);
        let library_focused = self
            .library_filter
            .read(cx)
            .focus_handle(cx)
            .is_focused(window);
        let palette_focused = self
            .palette_input
            .read(cx)
            .focus_handle(cx)
            .is_focused(window);
        let input_focused = omnibox_focused || find_focused || library_focused || palette_focused;

        if mods.control && key.eq_ignore_ascii_case("k")
            || mods.control && mods.shift && key.eq_ignore_ascii_case("a")
        {
            self.palette_open = !self.palette_open;
            if self.palette_open {
                let focus = self.palette_input.read(cx).focus_handle(cx);
                window.focus(&focus, cx);
            } else {
                window.focus(&self.viewport_focus, cx);
            }
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if mods.control && key.eq_ignore_ascii_case("l")
            || mods.alt && key.eq_ignore_ascii_case("d")
        {
            let focus = self.omnibox.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
            cx.stop_propagation();
            return;
        }
        if mods.control && mods.shift && key.eq_ignore_ascii_case("n") {
            self.create_tab_internal(NEWTAB_URL.to_owned(), true, true, window, cx);
            let focus = self.omnibox.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
            cx.stop_propagation();
            return;
        }
        if mods.control && key.eq_ignore_ascii_case("t") {
            self.create_tab_internal(NEWTAB_URL.to_owned(), false, true, window, cx);
            let focus = self.omnibox.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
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
            window.focus(&self.viewport_focus, cx);
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if key.eq_ignore_ascii_case("escape") {
            if self.palette_open {
                self.palette_open = false;
                window.focus(&self.viewport_focus, cx);
                cx.notify();
                cx.stop_propagation();
                return;
            }
            if self.context_menu_pos.is_some() {
                self.context_menu_pos = None;
                cx.notify();
                cx.stop_propagation();
                return;
            }
            if self.site_info_open {
                self.site_info_open = false;
                cx.notify();
                cx.stop_propagation();
                return;
            }
            if self.find_open {
                self.find_open = false;
                self.find_status.clear();
                if let Some(tab) = self.active_tab_ref() {
                    let _ = self.engine.send(ViewCommand::FindEnd { view_id: tab.id });
                }
                window.focus(&self.viewport_focus, cx);
                cx.notify();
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
            if omnibox_focused {
                self.sync_omnibox_from_active(window, cx);
                window.focus(&self.viewport_focus, cx);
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

        if omnibox_focused
            && (key.eq_ignore_ascii_case("enter") || key.eq_ignore_ascii_case("return"))
        {
            let query = self.omnibox.read(cx).value().to_string();
            self.navigate_active(&query, window, cx);
            cx.stop_propagation();
            return;
        }

        if find_focused && (key.eq_ignore_ascii_case("enter") || key.eq_ignore_ascii_case("return"))
        {
            let query = self.find_input.read(cx).value().to_string();
            if let Some(tab) = self.active_tab_ref() {
                if mods.shift {
                    let _ = self.engine.send(ViewCommand::FindPrev { view_id: tab.id });
                } else {
                    let _ = self.engine.send(ViewCommand::Find {
                        view_id: tab.id,
                        query,
                    });
                }
            }
            cx.stop_propagation();
            return;
        }

        if palette_focused
            && (key.eq_ignore_ascii_case("enter") || key.eq_ignore_ascii_case("return"))
        {
            let query = self.palette_input.read(cx).value().to_string();
            let tab_entries: Vec<(String, String, bool)> = self
                .tabs
                .iter()
                .map(|t| (t.display_title(), t.url.clone(), t.is_private))
                .collect();
            if let Some(first) = palette::build_palette_items(&query, &tab_entries, &self.data)
                .into_iter()
                .next()
            {
                self.execute_palette_action(first.action, window, cx);
            }
            cx.stop_propagation();
            return;
        }

        if !input_focused
            && self.viewport_focus.is_focused(window)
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

            let (code, cp) = keys::map_key_code(key);
            let view_id = tab.id;
            self.pressed_keys.insert(key.to_owned(), view_id);
            let mapped_mods = keys::map_modifiers(mods);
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
            let (code, cp) = keys::map_key_code(event.keystroke.key.as_str());
            let mapped_mods = keys::map_modifiers(&event.keystroke.modifiers);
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

    pub(super) fn forward_mouse_down(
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
        let (ox, oy) = self.viewport_origin.get();
        let dpr = window.scale_factor();
        let x = ((f32::from(event.position.x) - ox) * dpr) as i32;
        let y = ((f32::from(event.position.y) - oy) * dpr) as i32;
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

    pub(super) fn forward_mouse_up(
        &mut self,
        event: &MouseUpEvent,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.active_tab_ref() else {
            return;
        };
        let (ox, oy) = self.viewport_origin.get();
        let dpr = window.scale_factor();
        let x = ((f32::from(event.position.x) - ox) * dpr) as i32;
        let y = ((f32::from(event.position.y) - oy) * dpr) as i32;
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

    pub(super) fn forward_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.active_tab_ref() else {
            return;
        };
        let (ox, oy) = self.viewport_origin.get();
        let dpr = window.scale_factor();
        let x = ((f32::from(event.position.x) - ox) * dpr) as i32;
        let y = ((f32::from(event.position.y) - oy) * dpr) as i32;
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

    pub(super) fn forward_wheel(
        &mut self,
        event: &ScrollEvent,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.active_tab_ref() else {
            return;
        };
        let (ox, oy) = self.viewport_origin.get();
        let dpr = window.scale_factor();
        let x = ((f32::from(event.position.x) - ox) * dpr) as i32;
        let y = ((f32::from(event.position.y) - oy) * dpr) as i32;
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
