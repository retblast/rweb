use crate::backend::modifiers;
use gpui::Modifiers;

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
