//! Keyboard input: chords such as `ControlLeft+AltLeft+Delete`, and typed text
//! while modifier keys are held on the app's key bar.

use kr_session::InputEvent;

/// Longest chord accepted, in keys.
const MAX_KEYS: usize = 6;

fn key(code: &str, down: bool) -> InputEvent {
    InputEvent::Key { code: code.to_string(), down }
}

/// Press the keys of `chord` (W3C `KeyboardEvent.code` names joined with `+`)
/// in order and release them in reverse. Empty when the chord isn't valid.
pub fn chord(chord: &str) -> Vec<InputEvent> {
    let codes: Vec<&str> = chord.split('+').filter(|c| !c.is_empty()).collect();
    if codes.len() > MAX_KEYS || codes.iter().any(|c| !c.chars().all(|c| c.is_ascii_alphanumeric())) {
        return Vec::new();
    }
    let down = codes.iter().map(|c| key(c, true));
    down.chain(codes.iter().rev().map(|c| key(c, false))).collect()
}

/// Typed `text`. With `modifiers` held (same format as a chord), each character
/// that has a key of its own becomes a shortcut, e.g. Ctrl+C; the rest is typed.
pub fn typed(text: &str, modifiers: &str) -> Vec<InputEvent> {
    if text.is_empty() {
        return Vec::new();
    }
    if !modifiers.is_empty() {
        let keys: Option<Vec<String>> = text.chars().map(key_of).collect();
        if let Some(keys) = keys {
            return keys.iter().flat_map(|k| chord(&format!("{modifiers}+{k}"))).collect();
        }
    }
    let mut events = Vec::new();
    let mut run = String::new();
    // Enter and Tab are keys: apps react to the key, not to a control character.
    for c in text.chars() {
        let code = match c {
            '\n' | '\r' => "Enter",
            '\t' => "Tab",
            _ => {
                run.push(c);
                continue;
            }
        };
        flush(&mut run, &mut events);
        events.extend(chord(code));
    }
    flush(&mut run, &mut events);
    events
}

fn flush(run: &mut String, events: &mut Vec<InputEvent>) {
    if !run.is_empty() {
        events.push(InputEvent::Text { text: std::mem::take(run) });
    }
}

/// The key that types `c` on a US keyboard, without Shift.
fn key_of(c: char) -> Option<String> {
    Some(match c {
        'a'..='z' | 'A'..='Z' => format!("Key{}", c.to_ascii_uppercase()),
        '0'..='9' => format!("Digit{c}"),
        ' ' => "Space".into(),
        '\n' | '\r' => "Enter".into(),
        '\t' => "Tab".into(),
        '-' => "Minus".into(),
        '=' => "Equal".into(),
        '[' => "BracketLeft".into(),
        ']' => "BracketRight".into(),
        '\\' => "Backslash".into(),
        ';' => "Semicolon".into(),
        '\'' => "Quote".into(),
        '`' => "Backquote".into(),
        ',' => "Comma".into(),
        '.' => "Period".into(),
        '/' => "Slash".into(),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn show(events: &[InputEvent]) -> String {
        let one = |e: &InputEvent| match e {
            InputEvent::Key { code, down } => format!("{}{code}", if *down { '+' } else { '-' }),
            InputEvent::Text { text } => format!("\"{text}\""),
            other => format!("{other:?}"),
        };
        events.iter().map(one).collect::<Vec<_>>().join(" ")
    }

    #[test]
    fn chords_release_in_reverse() {
        assert_eq!(
            show(&chord("ControlLeft+AltLeft+Delete")),
            "+ControlLeft +AltLeft +Delete -Delete -AltLeft -ControlLeft"
        );
        assert!(chord("").is_empty());
        assert!(chord("Key A").is_empty());
        assert!(chord("A+B+C+D+E+F+G").is_empty());
    }

    #[test]
    fn text_is_typed_and_enter_is_a_key() {
        assert_eq!(show(&typed("សួស្តី", "")), "\"សួស្តី\"");
        assert_eq!(show(&typed("ls\ncd\t", "")), "\"ls\" +Enter -Enter \"cd\" +Tab -Tab");
    }

    #[test]
    fn modifiers_turn_characters_into_shortcuts() {
        assert_eq!(show(&typed("c", "ControlLeft")), "+ControlLeft +KeyC -KeyC -ControlLeft");
        // No key of its own: typed, so the text isn't lost.
        assert_eq!(show(&typed("ក", "ControlLeft")), "\"ក\"");
    }
}
