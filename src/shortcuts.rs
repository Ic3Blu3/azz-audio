//! Keyboard shortcut formatting, capture and matching.
//!
//! Bindings are stored as human readable strings in `config.toml`, e.g.
//! `"Ctrl+Shift+Z"` or `"Space"`.

use egui::{Key, Modifiers};

/// Pretty name for a key, matching the way bindings are stored.
pub fn key_name(key: Key) -> String {
    match key {
        Key::Num0 => "0".to_owned(),
        Key::Num1 => "1".to_owned(),
        Key::Num2 => "2".to_owned(),
        Key::Num3 => "3".to_owned(),
        Key::Num4 => "4".to_owned(),
        Key::Num5 => "5".to_owned(),
        Key::Num6 => "6".to_owned(),
        Key::Num7 => "7".to_owned(),
        Key::Num8 => "8".to_owned(),
        Key::Num9 => "9".to_owned(),
        Key::Minus => "-".to_owned(),
        Key::Plus => "+".to_owned(),
        Key::Equals => "=".to_owned(),
        other => format!("{:?}", other),
    }
}

/// Builds the binding string for the pressed key + modifiers.
pub fn format(key: Key, modifiers: Modifiers) -> String {
    let mut parts: Vec<String> = Vec::new();
    if modifiers.command {
        parts.push("Ctrl".to_owned());
    }
    if modifiers.alt {
        parts.push("Alt".to_owned());
    }
    if modifiers.shift {
        parts.push("Shift".to_owned());
    }
    parts.push(key_name(key));
    parts.join("+")
}

/// Does `binding` (as stored in the config) describe this key event?
pub fn matches(binding: &str, key: Key, modifiers: Modifiers) -> bool {
    let mut ctrl = false;
    let mut alt = false;
    let mut shift = false;
    let mut name: Option<String> = None;

    for part in binding.split('+') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        match part.to_ascii_lowercase().as_str() {
            "ctrl" | "control" | "cmd" | "command" => ctrl = true,
            "alt" | "option" => alt = true,
            "shift" => shift = true,
            other => name = Some(other.to_string()),
        }
    }

    let Some(name) = name else {
        return false;
    };

    if name.eq_ignore_ascii_case(&key_name(key)) {
        return ctrl == modifiers.command && alt == modifiers.alt && shift == modifiers.shift;
    }

    false
}
