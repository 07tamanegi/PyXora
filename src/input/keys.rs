//! Key names for the Python API (spec §10). Keys are *physical* positions
//! (winit `KeyCode`), so WASD works on any keyboard layout.
//!
//! Lookup is case-insensitive and ignores `_`, `-` and spaces:
//! `"left_shift"`, `"LeftShift"` and `"leftshift"` are the same key.

use winit::keyboard::KeyCode;

use KeyCode::*;

/// Canonical name -> key codes. A name with several codes (e.g. `Shift`) matches any of them.
pub const KEY_TABLE: &[(&str, &[KeyCode])] = &[
    ("A", &[KeyA]),
    ("B", &[KeyB]),
    ("C", &[KeyC]),
    ("D", &[KeyD]),
    ("E", &[KeyE]),
    ("F", &[KeyF]),
    ("G", &[KeyG]),
    ("H", &[KeyH]),
    ("I", &[KeyI]),
    ("J", &[KeyJ]),
    ("K", &[KeyK]),
    ("L", &[KeyL]),
    ("M", &[KeyM]),
    ("N", &[KeyN]),
    ("O", &[KeyO]),
    ("P", &[KeyP]),
    ("Q", &[KeyQ]),
    ("R", &[KeyR]),
    ("S", &[KeyS]),
    ("T", &[KeyT]),
    ("U", &[KeyU]),
    ("V", &[KeyV]),
    ("W", &[KeyW]),
    ("X", &[KeyX]),
    ("Y", &[KeyY]),
    ("Z", &[KeyZ]),
    ("0", &[Digit0]),
    ("1", &[Digit1]),
    ("2", &[Digit2]),
    ("3", &[Digit3]),
    ("4", &[Digit4]),
    ("5", &[Digit5]),
    ("6", &[Digit6]),
    ("7", &[Digit7]),
    ("8", &[Digit8]),
    ("9", &[Digit9]),
    ("F1", &[F1]),
    ("F2", &[F2]),
    ("F3", &[F3]),
    ("F4", &[F4]),
    ("F5", &[F5]),
    ("F6", &[F6]),
    ("F7", &[F7]),
    ("F8", &[F8]),
    ("F9", &[F9]),
    ("F10", &[F10]),
    ("F11", &[F11]),
    ("F12", &[F12]),
    ("Space", &[Space]),
    ("Enter", &[Enter]),
    ("Escape", &[Escape]),
    ("Tab", &[Tab]),
    ("Backspace", &[Backspace]),
    ("Delete", &[Delete]),
    ("Insert", &[Insert]),
    ("Home", &[Home]),
    ("End", &[End]),
    ("PageUp", &[PageUp]),
    ("PageDown", &[PageDown]),
    ("Left", &[ArrowLeft]),
    ("Right", &[ArrowRight]),
    ("Up", &[ArrowUp]),
    ("Down", &[ArrowDown]),
    ("LeftShift", &[ShiftLeft]),
    ("RightShift", &[ShiftRight]),
    ("Shift", &[ShiftLeft, ShiftRight]),
    ("LeftCtrl", &[ControlLeft]),
    ("RightCtrl", &[ControlRight]),
    ("Ctrl", &[ControlLeft, ControlRight]),
    ("LeftAlt", &[AltLeft]),
    ("RightAlt", &[AltRight]),
    ("Alt", &[AltLeft, AltRight]),
    ("Minus", &[Minus]),
    ("Equals", &[Equal]),
    ("Comma", &[Comma]),
    ("Period", &[Period]),
    ("Slash", &[Slash]),
    ("Backslash", &[Backslash]),
    ("Semicolon", &[Semicolon]),
    ("Quote", &[Quote]),
    ("LeftBracket", &[BracketLeft]),
    ("RightBracket", &[BracketRight]),
    ("Backquote", &[Backquote]),
];

/// Extra spellings accepted on input.
const ALIASES: &[(&str, &str)] = &[
    ("Esc", "Escape"),
    ("Return", "Enter"),
    ("Control", "Ctrl"),
    ("Del", "Delete"),
    ("PgUp", "PageUp"),
    ("PgDn", "PageDown"),
    ("ArrowLeft", "Left"),
    ("ArrowRight", "Right"),
    ("ArrowUp", "Up"),
    ("ArrowDown", "Down"),
];

fn normalize(s: &str) -> String {
    s.chars().filter(|c| !matches!(c, '_' | '-' | ' ')).flat_map(|c| c.to_lowercase()).collect()
}

/// Key codes for a user-supplied name, or `None` if the name is unknown.
pub fn resolve(name: &str) -> Option<&'static [KeyCode]> {
    let n = normalize(name);
    let canonical = ALIASES
        .iter()
        .find(|(a, _)| normalize(a) == n)
        .map(|(_, t)| normalize(t))
        .unwrap_or(n);
    KEY_TABLE.iter().find(|(k, _)| normalize(k) == canonical).map(|(_, codes)| *codes)
}

/// Canonical name of a single physical key (for events).
pub fn name_of(code: KeyCode) -> Option<&'static str> {
    KEY_TABLE.iter().find(|(_, codes)| codes.len() == 1 && codes[0] == code).map(|(n, _)| *n)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_unique_after_normalisation() {
        let mut seen = std::collections::HashSet::new();
        for (n, _) in KEY_TABLE {
            assert!(seen.insert(normalize(n)), "duplicate key name {n}");
        }
        for (a, t) in ALIASES {
            assert!(resolve(t).is_some(), "alias {a} -> unknown {t}");
            assert!(!seen.contains(&normalize(a)), "alias {a} shadows a key");
        }
    }

    #[test]
    fn case_and_separators_are_ignored() {
        assert_eq!(resolve("d"), Some(&[KeyD][..]));
        assert_eq!(resolve("D"), Some(&[KeyD][..]));
        assert_eq!(resolve("left_shift"), resolve("LeftShift"));
        assert_eq!(resolve("page-up"), resolve("PageUp"));
        assert_eq!(resolve("esc"), resolve("Escape"));
        assert_eq!(resolve("ArrowLeft"), resolve("left"));
        assert_eq!(resolve("Shift").unwrap().len(), 2);
    }

    #[test]
    fn unknown_names_are_none() {
        assert!(resolve("").is_none());
        assert!(resolve("Banana").is_none());
    }

    #[test]
    fn every_single_key_round_trips() {
        for (n, codes) in KEY_TABLE {
            if codes.len() == 1 {
                assert_eq!(name_of(codes[0]), Some(*n));
                assert_eq!(resolve(n), Some(*codes));
            }
        }
    }
}
