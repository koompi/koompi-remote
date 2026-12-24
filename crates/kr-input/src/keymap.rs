//! W3C `KeyboardEvent.code` → native key tables (pure, compiled on every OS so
//! all three tables are unit-tested everywhere).
//!
//! `code` names a *physical* key position (US-QWERTY names), so:
//! - macOS uses `kVK_*` virtual keycodes (physical, layout independent);
//! - Windows uses set-1 scan codes (physical) with the extended (E0) flag, and
//!   virtual-key codes only for media/browser keys;
//! - Linux/X11 uses keysyms of the US layout (works through XTest and libei).
//!
//! Power, Sleep and WakeUp are deliberately unmapped: a remote viewer must not
//! be able to power off the host with a stray key.

/// A macOS key.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MacKey {
    /// `kVK_*` virtual keycode, posted as a CGEvent keyboard event.
    Code(u16),
    /// Media key, posted as an `NX_SYSDEFINED` event.
    Media(MediaKey),
}

/// Media keys that macOS only accepts as system-defined events.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum MediaKey {
    /// `NX_KEYTYPE_SOUND_UP`
    VolumeUp,
    /// `NX_KEYTYPE_SOUND_DOWN`
    VolumeDown,
    /// `NX_KEYTYPE_MUTE`
    Mute,
    /// `NX_KEYTYPE_PLAY`
    PlayPause,
    /// `NX_KEYTYPE_NEXT`
    NextTrack,
    /// `NX_KEYTYPE_PREVIOUS`
    PrevTrack,
    /// `NX_KEYTYPE_EJECT`
    Eject,
}

/// A Windows key for `SendInput`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum WinKey {
    /// Set-1 scan code; `extended` = E0-prefixed (KEYEVENTF_EXTENDEDKEY).
    Scan {
        /// Scan code without the E0 prefix.
        code: u8,
        /// Needs `KEYEVENTF_EXTENDEDKEY`.
        extended: bool,
    },
    /// Virtual-key code (media/browser keys, Pause, Help).
    Vk(u16),
}

/// macOS virtual keycode for a W3C `code` (US ANSI keyboard + ISO/JIS extras).
pub fn mac_key(code: &str) -> Option<MacKey> {
    use MacKey::{Code, Media};
    let k = match code {
        "KeyA" => Code(0x00),
        "KeyS" => Code(0x01),
        "KeyD" => Code(0x02),
        "KeyF" => Code(0x03),
        "KeyH" => Code(0x04),
        "KeyG" => Code(0x05),
        "KeyZ" => Code(0x06),
        "KeyX" => Code(0x07),
        "KeyC" => Code(0x08),
        "KeyV" => Code(0x09),
        "IntlBackslash" => Code(0x0A), // kVK_ISO_Section
        "KeyB" => Code(0x0B),
        "KeyQ" => Code(0x0C),
        "KeyW" => Code(0x0D),
        "KeyE" => Code(0x0E),
        "KeyR" => Code(0x0F),
        "KeyY" => Code(0x10),
        "KeyT" => Code(0x11),
        "Digit1" => Code(0x12),
        "Digit2" => Code(0x13),
        "Digit3" => Code(0x14),
        "Digit4" => Code(0x15),
        "Digit6" => Code(0x16),
        "Digit5" => Code(0x17),
        "Equal" => Code(0x18),
        "Digit9" => Code(0x19),
        "Digit7" => Code(0x1A),
        "Minus" => Code(0x1B),
        "Digit8" => Code(0x1C),
        "Digit0" => Code(0x1D),
        "BracketRight" => Code(0x1E),
        "KeyO" => Code(0x1F),
        "KeyU" => Code(0x20),
        "BracketLeft" => Code(0x21),
        "KeyI" => Code(0x22),
        "KeyP" => Code(0x23),
        "Enter" => Code(0x24),
        "KeyL" => Code(0x25),
        "KeyJ" => Code(0x26),
        "Quote" => Code(0x27),
        "KeyK" => Code(0x28),
        "Semicolon" => Code(0x29),
        "Backslash" => Code(0x2A),
        "Comma" => Code(0x2B),
        "Slash" => Code(0x2C),
        "KeyN" => Code(0x2D),
        "KeyM" => Code(0x2E),
        "Period" => Code(0x2F),
        "Tab" => Code(0x30),
        "Space" => Code(0x31),
        "Backquote" => Code(0x32),
        "Backspace" => Code(0x33),
        "Escape" => Code(0x35),
        "MetaRight" | "OSRight" => Code(0x36),
        "MetaLeft" | "OSLeft" => Code(0x37),
        "ShiftLeft" => Code(0x38),
        "CapsLock" => Code(0x39),
        "AltLeft" => Code(0x3A),
        "ControlLeft" => Code(0x3B),
        "ShiftRight" => Code(0x3C),
        "AltRight" => Code(0x3D),
        "ControlRight" => Code(0x3E),
        "Fn" => Code(0x3F),
        "F17" => Code(0x40),
        "NumpadDecimal" => Code(0x41),
        "NumpadMultiply" => Code(0x43),
        "NumpadAdd" => Code(0x45),
        // The Mac "Clear" key sits where NumLock is; browsers report it as NumLock.
        "NumLock" | "NumpadClear" => Code(0x47),
        "NumpadDivide" => Code(0x4B),
        "NumpadEnter" => Code(0x4C),
        "NumpadSubtract" => Code(0x4E),
        "F18" => Code(0x4F),
        "F19" => Code(0x50),
        "NumpadEqual" => Code(0x51),
        "Numpad0" => Code(0x52),
        "Numpad1" => Code(0x53),
        "Numpad2" => Code(0x54),
        "Numpad3" => Code(0x55),
        "Numpad4" => Code(0x56),
        "Numpad5" => Code(0x57),
        "Numpad6" => Code(0x58),
        "Numpad7" => Code(0x59),
        "F20" => Code(0x5A),
        "Numpad8" => Code(0x5B),
        "Numpad9" => Code(0x5C),
        "IntlYen" => Code(0x5D),
        "IntlRo" => Code(0x5E),
        "NumpadComma" => Code(0x5F),
        "F5" => Code(0x60),
        "F6" => Code(0x61),
        "F7" => Code(0x62),
        "F3" => Code(0x63),
        "F8" => Code(0x64),
        "F9" => Code(0x65),
        "Lang2" => Code(0x66), // kVK_JIS_Eisu
        "F11" => Code(0x67),
        "Lang1" | "KanaMode" => Code(0x68), // kVK_JIS_Kana
        // PC keyboards on a Mac: PrintScreen/ScrollLock/Pause are F13/F14/F15.
        "F13" | "PrintScreen" => Code(0x69),
        "F16" => Code(0x6A),
        "F14" | "ScrollLock" => Code(0x6B),
        "F10" => Code(0x6D),
        "ContextMenu" => Code(0x6E),
        "F12" => Code(0x6F),
        "F15" | "Pause" => Code(0x71),
        // PC "Insert" is the Mac "Help" key position.
        "Insert" | "Help" => Code(0x72),
        "Home" => Code(0x73),
        "PageUp" => Code(0x74),
        "Delete" => Code(0x75),
        "F4" => Code(0x76),
        "End" => Code(0x77),
        "F2" => Code(0x78),
        "PageDown" => Code(0x79),
        "F1" => Code(0x7A),
        "ArrowLeft" => Code(0x7B),
        "ArrowRight" => Code(0x7C),
        "ArrowDown" => Code(0x7D),
        "ArrowUp" => Code(0x7E),
        "AudioVolumeUp" | "VolumeUp" => Media(MediaKey::VolumeUp),
        "AudioVolumeDown" | "VolumeDown" => Media(MediaKey::VolumeDown),
        "AudioVolumeMute" | "VolumeMute" => Media(MediaKey::Mute),
        "MediaPlayPause" => Media(MediaKey::PlayPause),
        "MediaTrackNext" => Media(MediaKey::NextTrack),
        "MediaTrackPrevious" => Media(MediaKey::PrevTrack),
        "Eject" => Media(MediaKey::Eject),
        _ => return None,
    };
    Some(k)
}

/// Windows scan code / virtual key for a W3C `code` (table follows Chromium's
/// `keycode_converter_data.inc`).
pub fn windows_key(code: &str) -> Option<WinKey> {
    const fn s(code: u8) -> WinKey {
        WinKey::Scan { code, extended: false }
    }
    const fn e(code: u8) -> WinKey {
        WinKey::Scan { code, extended: true }
    }
    use WinKey::Vk;
    let k = match code {
        "Escape" => s(0x01),
        "Digit1" => s(0x02),
        "Digit2" => s(0x03),
        "Digit3" => s(0x04),
        "Digit4" => s(0x05),
        "Digit5" => s(0x06),
        "Digit6" => s(0x07),
        "Digit7" => s(0x08),
        "Digit8" => s(0x09),
        "Digit9" => s(0x0A),
        "Digit0" => s(0x0B),
        "Minus" => s(0x0C),
        "Equal" => s(0x0D),
        "Backspace" => s(0x0E),
        "Tab" => s(0x0F),
        "KeyQ" => s(0x10),
        "KeyW" => s(0x11),
        "KeyE" => s(0x12),
        "KeyR" => s(0x13),
        "KeyT" => s(0x14),
        "KeyY" => s(0x15),
        "KeyU" => s(0x16),
        "KeyI" => s(0x17),
        "KeyO" => s(0x18),
        "KeyP" => s(0x19),
        "BracketLeft" => s(0x1A),
        "BracketRight" => s(0x1B),
        "Enter" => s(0x1C),
        "ControlLeft" => s(0x1D),
        "KeyA" => s(0x1E),
        "KeyS" => s(0x1F),
        "KeyD" => s(0x20),
        "KeyF" => s(0x21),
        "KeyG" => s(0x22),
        "KeyH" => s(0x23),
        "KeyJ" => s(0x24),
        "KeyK" => s(0x25),
        "KeyL" => s(0x26),
        "Semicolon" => s(0x27),
        "Quote" => s(0x28),
        "Backquote" => s(0x29),
        "ShiftLeft" => s(0x2A),
        "Backslash" => s(0x2B),
        "KeyZ" => s(0x2C),
        "KeyX" => s(0x2D),
        "KeyC" => s(0x2E),
        "KeyV" => s(0x2F),
        "KeyB" => s(0x30),
        "KeyN" => s(0x31),
        "KeyM" => s(0x32),
        "Comma" => s(0x33),
        "Period" => s(0x34),
        "Slash" => s(0x35),
        "ShiftRight" => s(0x36),
        "NumpadMultiply" => s(0x37),
        "AltLeft" => s(0x38),
        "Space" => s(0x39),
        "CapsLock" => s(0x3A),
        "F1" => s(0x3B),
        "F2" => s(0x3C),
        "F3" => s(0x3D),
        "F4" => s(0x3E),
        "F5" => s(0x3F),
        "F6" => s(0x40),
        "F7" => s(0x41),
        "F8" => s(0x42),
        "F9" => s(0x43),
        "F10" => s(0x44),
        // Pause is the E1 1D 45 sequence; inject it by virtual key.
        "Pause" => Vk(0x13),
        "ScrollLock" => s(0x46),
        "Numpad7" => s(0x47),
        "Numpad8" => s(0x48),
        "Numpad9" => s(0x49),
        "NumpadSubtract" => s(0x4A),
        "Numpad4" => s(0x4B),
        "Numpad5" => s(0x4C),
        "Numpad6" => s(0x4D),
        "NumpadAdd" => s(0x4E),
        "Numpad1" => s(0x4F),
        "Numpad2" => s(0x50),
        "Numpad3" => s(0x51),
        "Numpad0" => s(0x52),
        "NumpadDecimal" => s(0x53),
        "IntlBackslash" => s(0x56),
        "F11" => s(0x57),
        "F12" => s(0x58),
        "NumpadEqual" => s(0x59),
        "F13" => s(0x64),
        "F14" => s(0x65),
        "F15" => s(0x66),
        "F16" => s(0x67),
        "F17" => s(0x68),
        "F18" => s(0x69),
        "F19" => s(0x6A),
        "F20" => s(0x6B),
        "F21" => s(0x6C),
        "F22" => s(0x6D),
        "F23" => s(0x6E),
        "KanaMode" => s(0x70),
        "Lang2" => s(0x71),
        "Lang1" => s(0x72),
        "IntlRo" => s(0x73),
        "F24" => s(0x76),
        "Convert" => s(0x79),
        "NonConvert" => s(0x7B),
        "IntlYen" => s(0x7D),
        "NumpadComma" => s(0x7E),
        "NumpadEnter" => e(0x1C),
        "ControlRight" => e(0x1D),
        "NumpadDivide" => e(0x35),
        "PrintScreen" => e(0x37),
        "AltRight" => e(0x38),
        "NumLock" => e(0x45),
        "Home" => e(0x47),
        "ArrowUp" => e(0x48),
        "PageUp" => e(0x49),
        "ArrowLeft" => e(0x4B),
        "ArrowRight" => e(0x4D),
        "End" => e(0x4F),
        "ArrowDown" => e(0x50),
        "PageDown" => e(0x51),
        "Insert" => e(0x52),
        "Delete" => e(0x53),
        "MetaLeft" | "OSLeft" => e(0x5B),
        "MetaRight" | "OSRight" => e(0x5C),
        "ContextMenu" => e(0x5D),
        "Help" => Vk(0x2F),
        "BrowserBack" => Vk(0xA6),
        "BrowserForward" => Vk(0xA7),
        "BrowserRefresh" => Vk(0xA8),
        "BrowserStop" => Vk(0xA9),
        "BrowserSearch" => Vk(0xAA),
        "BrowserFavorites" => Vk(0xAB),
        "BrowserHome" => Vk(0xAC),
        "AudioVolumeMute" | "VolumeMute" => Vk(0xAD),
        "AudioVolumeDown" | "VolumeDown" => Vk(0xAE),
        "AudioVolumeUp" | "VolumeUp" => Vk(0xAF),
        "MediaTrackNext" => Vk(0xB0),
        "MediaTrackPrevious" => Vk(0xB1),
        "MediaStop" => Vk(0xB2),
        "MediaPlayPause" => Vk(0xB3),
        "LaunchMail" => Vk(0xB4),
        "MediaSelect" | "LaunchMediaPlayer" => Vk(0xB5),
        "LaunchApp1" => Vk(0xB6),
        "LaunchApp2" => Vk(0xB7),
        _ => return None,
    };
    Some(k)
}

/// X11 keysym (US layout) for a W3C `code`.
pub fn x11_keysym(code: &str) -> Option<u32> {
    if let Some(rest) = code.strip_prefix("Key") {
        let b = rest.as_bytes();
        if b.len() == 1 && b[0].is_ascii_uppercase() {
            return Some(b[0].to_ascii_lowercase() as u32); // XK_a..XK_z
        }
        return None;
    }
    if let Some(rest) = code.strip_prefix("Digit") {
        let b = rest.as_bytes();
        if b.len() == 1 && b[0].is_ascii_digit() {
            return Some(b[0] as u32); // XK_0..XK_9
        }
        return None;
    }
    if let Some(rest) = code.strip_prefix("Numpad") {
        let b = rest.as_bytes();
        if b.len() == 1 && b[0].is_ascii_digit() {
            return Some(0xFFB0 + (b[0] - b'0') as u32); // XK_KP_0..XK_KP_9
        }
    }
    if let Some(rest) = code.strip_prefix('F')
        && let Ok(n) = rest.parse::<u32>()
        && (1..=24).contains(&n)
        && !rest.starts_with('0')
    {
        return Some(0xFFBE + n - 1); // XK_F1..XK_F24
    }
    let k = match code {
        "Minus" => 0x2D,
        "Equal" => 0x3D,
        "BracketLeft" => 0x5B,
        "BracketRight" => 0x5D,
        "Backslash" => 0x5C,
        "Semicolon" => 0x3B,
        "Quote" => 0x27,
        "Backquote" => 0x60,
        "Comma" => 0x2C,
        "Period" => 0x2E,
        "Slash" => 0x2F,
        "Space" => 0x20,
        "IntlBackslash" => 0x3C, // XK_less (ISO key)
        "IntlYen" => 0xA5,
        "IntlRo" => 0x5C,
        "Enter" => 0xFF0D,
        "Tab" => 0xFF09,
        "Backspace" => 0xFF08,
        "Escape" => 0xFF1B,
        "Delete" => 0xFFFF,
        "Insert" => 0xFF63,
        "Home" => 0xFF50,
        "End" => 0xFF57,
        "PageUp" => 0xFF55,
        "PageDown" => 0xFF56,
        "ArrowLeft" => 0xFF51,
        "ArrowUp" => 0xFF52,
        "ArrowRight" => 0xFF53,
        "ArrowDown" => 0xFF54,
        "CapsLock" => 0xFFE5,
        "ShiftLeft" => 0xFFE1,
        "ShiftRight" => 0xFFE2,
        "ControlLeft" => 0xFFE3,
        "ControlRight" => 0xFFE4,
        "AltLeft" => 0xFFE9,
        "AltRight" => 0xFFEA,
        "MetaLeft" | "OSLeft" => 0xFFEB,
        "MetaRight" | "OSRight" => 0xFFEC,
        "ContextMenu" => 0xFF67,
        "Help" => 0xFF6A,
        "PrintScreen" => 0xFF61,
        "ScrollLock" => 0xFF14,
        "Pause" => 0xFF13,
        "NumLock" => 0xFF7F,
        "NumpadDecimal" => 0xFFAE,
        "NumpadAdd" => 0xFFAB,
        "NumpadSubtract" => 0xFFAD,
        "NumpadMultiply" => 0xFFAA,
        "NumpadDivide" => 0xFFAF,
        "NumpadEnter" => 0xFF8D,
        "NumpadEqual" => 0xFFBD,
        "NumpadComma" => 0xFFAC,
        "KanaMode" => 0xFF27,
        "Lang1" => 0xFF31,
        "Lang2" => 0xFF34,
        "Convert" => 0xFF23,
        "NonConvert" => 0xFF22,
        "AudioVolumeMute" | "VolumeMute" => 0x1008_FF12,
        "AudioVolumeDown" | "VolumeDown" => 0x1008_FF11,
        "AudioVolumeUp" | "VolumeUp" => 0x1008_FF13,
        "MediaPlayPause" => 0x1008_FF14,
        "MediaStop" => 0x1008_FF15,
        "MediaTrackPrevious" => 0x1008_FF16,
        "MediaTrackNext" => 0x1008_FF17,
        "BrowserHome" => 0x1008_FF18,
        "LaunchMail" => 0x1008_FF19,
        "BrowserSearch" => 0x1008_FF1B,
        "LaunchApp2" => 0x1008_FF1D,
        "BrowserBack" => 0x1008_FF26,
        "BrowserForward" => 0x1008_FF27,
        "BrowserStop" => 0x1008_FF28,
        "BrowserRefresh" => 0x1008_FF29,
        "Eject" => 0x1008_FF2C,
        "BrowserFavorites" => 0x1008_FF30,
        "MediaSelect" | "LaunchMediaPlayer" => 0x1008_FF32,
        "LaunchApp1" => 0x1008_FF33,
        _ => return None,
    };
    Some(k)
}

/// Linux evdev key code (`KEY_*` in `linux/input-event-codes.h`) for a W3C
/// `code`. The place of the key on the keyboard: the layout chosen on the
/// computer decides what it types.
pub fn evdev_key(code: &str) -> Option<u16> {
    let k = match code {
        "Escape" => 1,
        "Digit1" => 2,
        "Digit2" => 3,
        "Digit3" => 4,
        "Digit4" => 5,
        "Digit5" => 6,
        "Digit6" => 7,
        "Digit7" => 8,
        "Digit8" => 9,
        "Digit9" => 10,
        "Digit0" => 11,
        "Minus" => 12,
        "Equal" => 13,
        "Backspace" => 14,
        "Tab" => 15,
        "KeyQ" => 16,
        "KeyW" => 17,
        "KeyE" => 18,
        "KeyR" => 19,
        "KeyT" => 20,
        "KeyY" => 21,
        "KeyU" => 22,
        "KeyI" => 23,
        "KeyO" => 24,
        "KeyP" => 25,
        "BracketLeft" => 26,
        "BracketRight" => 27,
        "Enter" => 28,
        "ControlLeft" => 29,
        "KeyA" => 30,
        "KeyS" => 31,
        "KeyD" => 32,
        "KeyF" => 33,
        "KeyG" => 34,
        "KeyH" => 35,
        "KeyJ" => 36,
        "KeyK" => 37,
        "KeyL" => 38,
        "Semicolon" => 39,
        "Quote" => 40,
        "Backquote" => 41,
        "ShiftLeft" => 42,
        "Backslash" => 43,
        "KeyZ" => 44,
        "KeyX" => 45,
        "KeyC" => 46,
        "KeyV" => 47,
        "KeyB" => 48,
        "KeyN" => 49,
        "KeyM" => 50,
        "Comma" => 51,
        "Period" => 52,
        "Slash" => 53,
        "ShiftRight" => 54,
        "NumpadMultiply" => 55,
        "AltLeft" => 56,
        "Space" => 57,
        "CapsLock" => 58,
        "F1" => 59,
        "F2" => 60,
        "F3" => 61,
        "F4" => 62,
        "F5" => 63,
        "F6" => 64,
        "F7" => 65,
        "F8" => 66,
        "F9" => 67,
        "F10" => 68,
        "NumLock" => 69,
        "ScrollLock" => 70,
        "Numpad7" => 71,
        "Numpad8" => 72,
        "Numpad9" => 73,
        "NumpadSubtract" => 74,
        "Numpad4" => 75,
        "Numpad5" => 76,
        "Numpad6" => 77,
        "NumpadAdd" => 78,
        "Numpad1" => 79,
        "Numpad2" => 80,
        "Numpad3" => 81,
        "Numpad0" => 82,
        "NumpadDecimal" => 83,
        "IntlBackslash" => 86,
        "F11" => 87,
        "F12" => 88,
        "IntlRo" => 89,
        "Convert" => 92,
        "KanaMode" => 93,
        "NonConvert" => 94,
        "NumpadEnter" => 96,
        "ControlRight" => 97,
        "NumpadDivide" => 98,
        "PrintScreen" => 99,
        "AltRight" => 100,
        "Home" => 102,
        "ArrowUp" => 103,
        "PageUp" => 104,
        "ArrowLeft" => 105,
        "ArrowRight" => 106,
        "End" => 107,
        "ArrowDown" => 108,
        "PageDown" => 109,
        "Insert" => 110,
        "Delete" => 111,
        "AudioVolumeMute" | "VolumeMute" => 113,
        "AudioVolumeDown" | "VolumeDown" => 114,
        "AudioVolumeUp" | "VolumeUp" => 115,
        "NumpadEqual" => 117,
        "Pause" => 119,
        "NumpadComma" => 121,
        "Lang1" => 122,
        "Lang2" => 123,
        "IntlYen" => 124,
        "MetaLeft" | "OSLeft" => 125,
        "MetaRight" | "OSRight" => 126,
        "ContextMenu" => 127,
        "BrowserStop" => 128,
        "Help" => 138,
        "LaunchApp2" => 140,
        "LaunchMail" => 155,
        "BrowserFavorites" => 156,
        "LaunchApp1" => 157,
        "BrowserBack" => 158,
        "BrowserForward" => 159,
        "Eject" => 161,
        "MediaTrackNext" => 163,
        "MediaPlayPause" => 164,
        "MediaTrackPrevious" => 165,
        "MediaStop" => 166,
        "BrowserHome" => 172,
        "BrowserRefresh" => 173,
        "F13" => 183,
        "F14" => 184,
        "F15" => 185,
        "F16" => 186,
        "F17" => 187,
        "F18" => 188,
        "F19" => 189,
        "F20" => 190,
        "F21" => 191,
        "F22" => 192,
        "F23" => 193,
        "F24" => 194,
        "BrowserSearch" => 217,
        "MediaSelect" | "LaunchMediaPlayer" => 226,
        _ => return None,
    };
    Some(k)
}

/// X11 keysym that types `c`: Latin-1 as itself, the rest as Unicode keysyms.
/// `None` for control characters other than Enter and Tab.
pub fn char_keysym(c: char) -> Option<u32> {
    match c {
        '\n' => Some(0xFF0D),
        '\t' => Some(0xFF09),
        ' '..='~' | '\u{A0}'..='\u{FF}' => Some(c as u32),
        c if c.is_control() => None,
        c => Some(0x0100_0000 + c as u32),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use super::*;

    /// Every key on a US full-size keyboard (W3C names).
    fn us_keyboard() -> Vec<String> {
        let mut v: Vec<String> = Vec::new();
        v.extend(('A'..='Z').map(|c| format!("Key{c}")));
        v.extend(('0'..='9').map(|c| format!("Digit{c}")));
        v.extend(('0'..='9').map(|c| format!("Numpad{c}")));
        v.extend((1..=12).map(|n| format!("F{n}")));
        for k in [
            "Minus", "Equal", "BracketLeft", "BracketRight", "Backslash", "Semicolon", "Quote", "Backquote",
            "Comma", "Period", "Slash", "Space", "Enter", "Tab", "Backspace", "Escape", "Delete", "Insert", "Home",
            "End", "PageUp", "PageDown", "ArrowLeft", "ArrowRight", "ArrowUp", "ArrowDown", "CapsLock",
            "ShiftLeft", "ShiftRight", "ControlLeft", "ControlRight", "AltLeft", "AltRight", "MetaLeft",
            "MetaRight", "ContextMenu", "NumLock", "NumpadDecimal", "NumpadAdd", "NumpadSubtract",
            "NumpadMultiply", "NumpadDivide", "NumpadEnter", "PrintScreen", "ScrollLock", "Pause",
        ] {
            v.push(k.to_string());
        }
        v
    }

    #[test]
    fn mac_table_complete_for_us_keyboard_and_f1_to_f20() {
        let mut keys = us_keyboard();
        keys.extend((13..=20).map(|n| format!("F{n}")));
        keys.extend(["NumpadEqual", "IntlBackslash", "Fn"].map(String::from));
        for k in &keys {
            assert!(mac_key(k).is_some(), "mac: {k} unmapped");
        }
        for k in ["AudioVolumeUp", "AudioVolumeDown", "AudioVolumeMute", "MediaPlayPause", "MediaTrackNext", "MediaTrackPrevious"] {
            assert!(matches!(mac_key(k), Some(MacKey::Media(_))), "mac media: {k}");
        }
    }

    #[test]
    fn mac_spot_checks() {
        // Values from <HIToolbox/Events.h>.
        assert_eq!(mac_key("KeyA"), Some(MacKey::Code(0x00)));
        assert_eq!(mac_key("KeyQ"), Some(MacKey::Code(0x0C)));
        assert_eq!(mac_key("Digit0"), Some(MacKey::Code(0x1D)));
        assert_eq!(mac_key("Enter"), Some(MacKey::Code(0x24)));
        assert_eq!(mac_key("Backspace"), Some(MacKey::Code(0x33)));
        assert_eq!(mac_key("Delete"), Some(MacKey::Code(0x75)));
        assert_eq!(mac_key("MetaLeft"), Some(MacKey::Code(0x37)));
        assert_eq!(mac_key("MetaRight"), Some(MacKey::Code(0x36)));
        assert_eq!(mac_key("AltLeft"), Some(MacKey::Code(0x3A)));
        assert_eq!(mac_key("ControlLeft"), Some(MacKey::Code(0x3B)));
        assert_eq!(mac_key("F1"), Some(MacKey::Code(0x7A)));
        assert_eq!(mac_key("F12"), Some(MacKey::Code(0x6F)));
        assert_eq!(mac_key("F20"), Some(MacKey::Code(0x5A)));
        assert_eq!(mac_key("ArrowUp"), Some(MacKey::Code(0x7E)));
        assert_eq!(mac_key("NumpadEnter"), Some(MacKey::Code(0x4C)));
        assert_eq!(mac_key("Numpad5"), Some(MacKey::Code(0x57)));
        assert_eq!(mac_key("Power"), None);
        assert_eq!(mac_key("Bogus"), None);
        assert_eq!(mac_key(""), None);
    }

    #[test]
    fn mac_codes_unique_except_aliases() {
        let aliases: &[&[&str]] = &[
            &["MetaRight", "OSRight"],
            &["MetaLeft", "OSLeft"],
            &["NumLock", "NumpadClear"],
            &["Lang1", "KanaMode"],
            &["F13", "PrintScreen"],
            &["F14", "ScrollLock"],
            &["F15", "Pause"],
            &["Insert", "Help"],
        ];
        let mut keys = us_keyboard();
        keys.extend((13..=20).map(|n| format!("F{n}")));
        keys.extend(["NumpadEqual", "IntlBackslash", "IntlYen", "IntlRo", "NumpadComma", "Lang2", "Lang1", "Fn"].map(String::from));
        let mut seen: HashMap<u16, String> = HashMap::new();
        for k in &keys {
            if let Some(MacKey::Code(c)) = mac_key(k)
                && let Some(prev) = seen.insert(c, k.clone())
            {
                let ok = aliases.iter().any(|a| a.contains(&prev.as_str()) && a.contains(&k.as_str()));
                assert!(ok, "mac keycode {c:#x} used by {prev} and {k}");
            }
        }
    }

    #[test]
    fn evdev_table_complete_and_unique() {
        let mut keys = us_keyboard();
        keys.extend((13..=24).map(|n| format!("F{n}")));
        let mut seen: HashMap<u16, String> = HashMap::new();
        for k in &keys {
            let v = evdev_key(k).unwrap_or_else(|| panic!("evdev: {k} unmapped"));
            if let Some(prev) = seen.insert(v, k.clone()) {
                panic!("evdev code {v} used by {prev} and {k}");
            }
        }
    }

    /// The kernel numbered the main keys after the same PC scan codes Windows uses.
    #[test]
    fn evdev_codes_follow_the_scan_codes() {
        for k in us_keyboard() {
            if let Some(WinKey::Scan { code, extended: false }) = windows_key(&k)
                && code <= 0x58
            {
                assert_eq!(evdev_key(&k), Some(code as u16), "{k}");
            }
        }
    }

    #[test]
    fn evdev_spot_checks() {
        // Values from <linux/input-event-codes.h>.
        assert_eq!(evdev_key("KeyA"), Some(30));
        assert_eq!(evdev_key("NumLock"), Some(69));
        assert_eq!(evdev_key("ControlRight"), Some(97));
        assert_eq!(evdev_key("ArrowDown"), Some(108));
        assert_eq!(evdev_key("Delete"), Some(111));
        assert_eq!(evdev_key("MetaLeft"), Some(125));
        assert_eq!(evdev_key("Fn"), None);
        assert_eq!(evdev_key(""), None);
    }

    #[test]
    fn characters_become_keysyms() {
        assert_eq!(char_keysym('a'), Some(0x61));
        assert_eq!(char_keysym('é'), Some(0xE9));
        assert_eq!(char_keysym('ក'), Some(0x0100_1780));
        assert_eq!(char_keysym('\n'), Some(0xFF0D));
        assert_eq!(char_keysym('\u{7}'), None);
        assert_eq!(char_keysym('\u{85}'), None);
    }

    #[test]
    fn windows_table_complete_and_unique() {
        let mut keys = us_keyboard();
        keys.extend((13..=24).map(|n| format!("F{n}")));
        let mut seen: HashMap<WinKey, String> = HashMap::new();
        for k in &keys {
            let v = windows_key(k).unwrap_or_else(|| panic!("windows: {k} unmapped"));
            if let Some(prev) = seen.insert(v, k.clone()) {
                panic!("windows key {v:?} used by {prev} and {k}");
            }
        }
        assert_eq!(windows_key("KeyA"), Some(WinKey::Scan { code: 0x1E, extended: false }));
        assert_eq!(windows_key("ArrowLeft"), Some(WinKey::Scan { code: 0x4B, extended: true }));
        assert_eq!(windows_key("Numpad4"), Some(WinKey::Scan { code: 0x4B, extended: false }));
        assert_eq!(windows_key("NumpadEnter"), Some(WinKey::Scan { code: 0x1C, extended: true }));
        assert_eq!(windows_key("MetaLeft"), Some(WinKey::Scan { code: 0x5B, extended: true }));
        assert_eq!(windows_key("AltRight"), Some(WinKey::Scan { code: 0x38, extended: true }));
        assert_eq!(windows_key("MediaPlayPause"), Some(WinKey::Vk(0xB3)));
        assert_eq!(windows_key("Power"), None);
    }

    #[test]
    fn x11_table_complete_and_unique() {
        let mut keys = us_keyboard();
        keys.extend((13..=24).map(|n| format!("F{n}")));
        let mut seen: HashMap<u32, String> = HashMap::new();
        for k in &keys {
            let v = x11_keysym(k).unwrap_or_else(|| panic!("x11: {k} unmapped"));
            if let Some(prev) = seen.insert(v, k.clone()) {
                panic!("keysym {v:#x} used by {prev} and {k}");
            }
        }
        assert_eq!(x11_keysym("KeyA"), Some(0x61));
        assert_eq!(x11_keysym("KeyZ"), Some(0x7A));
        assert_eq!(x11_keysym("Digit7"), Some(0x37));
        assert_eq!(x11_keysym("Numpad7"), Some(0xFFB7));
        assert_eq!(x11_keysym("F1"), Some(0xFFBE));
        assert_eq!(x11_keysym("F12"), Some(0xFFC9));
        assert_eq!(x11_keysym("F24"), Some(0xFFD5));
        assert_eq!(x11_keysym("AudioVolumeUp"), Some(0x1008_FF13));
        for bad in ["F0", "F25", "F01", "Keya", "KeyAB", "Digit", "Digit10", "NumpadX", "Power", ""] {
            assert_eq!(x11_keysym(bad), None, "{bad}");
        }
    }
}
