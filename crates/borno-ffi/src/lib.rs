//! Stable C ABI wrapper around `borno-core` for Linux Fcitx5 and desktop integrations.

use std::ffi::CString;
use std::os::raw::c_char;
use std::ptr;

use borno_core::{BornoEngine, EngineAction, InputMode};

pub const BORNO_ACTION_PASSTHROUGH: u32 = 0;
pub const BORNO_ACTION_EMIT: u32 = 1;
pub const BORNO_ACTION_REPLACE: u32 = 2;
pub const BORNO_ACTION_MODE_SWITCH: u32 = 3;
pub const BORNO_ACTION_PREEDIT: u32 = 4;
pub const BORNO_ACTION_COMMIT: u32 = 5;
pub const BORNO_ACTION_RESET: u32 = 6;
pub const BORNO_ACTION_COMMIT_AND_PREEDIT: u32 = 7;

#[repr(C)]
pub struct BornoAction {
    pub kind: u32,
    pub backspaces: usize,
    pub text: *mut c_char,
    pub preedit: *mut c_char,
}

impl BornoAction {
    const fn passthrough() -> Self {
        Self {
            kind: BORNO_ACTION_PASSTHROUGH,
            backspaces: 0,
            text: ptr::null_mut(),
            preedit: ptr::null_mut(),
        }
    }
}

fn owned_text(text: String) -> *mut c_char {
    // The engine only produces Unicode keyboard text, never an embedded NUL.
    CString::new(text)
        .expect("BornoFree engine emitted an embedded NUL")
        .into_raw()
}

fn into_ffi_action(action: EngineAction) -> BornoAction {
    match action {
        EngineAction::Passthrough => BornoAction::passthrough(),
        EngineAction::Emit(text) => BornoAction {
            kind: BORNO_ACTION_EMIT,
            backspaces: 0,
            text: owned_text(text),
            preedit: ptr::null_mut(),
        },
        EngineAction::Replace { backspaces, text } => BornoAction {
            kind: BORNO_ACTION_REPLACE,
            backspaces,
            text: owned_text(text),
            preedit: ptr::null_mut(),
        },
        EngineAction::Preedit(text) => BornoAction {
            kind: BORNO_ACTION_PREEDIT,
            backspaces: 0,
            text: owned_text(text),
            preedit: ptr::null_mut(),
        },
        EngineAction::Commit(text) => BornoAction {
            kind: BORNO_ACTION_COMMIT,
            backspaces: 0,
            text: owned_text(text),
            preedit: ptr::null_mut(),
        },
        EngineAction::CommitAndPreedit { commit, preedit } => BornoAction {
            kind: BORNO_ACTION_COMMIT_AND_PREEDIT,
            backspaces: 0,
            text: owned_text(commit),
            preedit: owned_text(preedit),
        },
        EngineAction::Reset => BornoAction {
            kind: BORNO_ACTION_RESET,
            backspaces: 0,
            text: ptr::null_mut(),
            preedit: ptr::null_mut(),
        },
        EngineAction::ModeSwitch(_) => BornoAction {
            kind: BORNO_ACTION_MODE_SWITCH,
            backspaces: 0,
            text: ptr::null_mut(),
            preedit: ptr::null_mut(),
        },
    }
}

/// Creates a Zero-Backspace Preedit Borno Unicode engine. Each Fcitx input context owns one handle.
#[no_mangle]
pub extern "C" fn borno_engine_new() -> *mut BornoEngine {
    let mut engine = BornoEngine::new_preedit();
    engine.set_mode(InputMode::BornoUnicode);
    Box::into_raw(Box::new(engine))
}

/// Clears unfinished composition buffers without changing the active input mode.
#[no_mangle]
pub unsafe extern "C" fn borno_engine_reset(engine: *mut BornoEngine) {
    if let Some(engine) = engine.as_mut() {
        engine.reset_buffers();
    }
}

/// Commits and clears any active preedit composition (e.g. before navigation or shortcuts).
#[no_mangle]
pub unsafe extern "C" fn borno_engine_flush(engine: *mut BornoEngine) -> BornoAction {
    let Some(engine) = engine.as_mut() else {
        return BornoAction::passthrough();
    };
    into_ffi_action(engine.flush())
}

/// Sets the input mode for the engine.
/// 0: English, 1: Borno Unicode, 2: Jatiya, 3: Avro Phonetic.
#[no_mangle]
pub unsafe extern "C" fn borno_engine_set_mode(engine: *mut BornoEngine, mode: u32) {
    if let Some(engine) = engine.as_mut() {
        let input_mode = match mode {
            0 => InputMode::English,
            1 => InputMode::BornoUnicode,
            2 => InputMode::Jatiya,
            3 => InputMode::Phonetic,
            _ => InputMode::BornoUnicode,
        };
        engine.set_mode(input_mode);
    }
}

/// Frees an engine allocated by [`borno_engine_new`].
#[no_mangle]
pub unsafe extern "C" fn borno_engine_free(engine: *mut BornoEngine) {
    if !engine.is_null() {
        drop(Box::from_raw(engine));
    }
}

/// Converts one normalized key event into an output action.
///
/// `key` must be an ASCII printable character, Backspace (`8`), Tab (`9`),
/// Enter (`10`/`13`), or Escape (`27`). Modified key chords pass through:
/// Hyprland/apps own `Ctrl` and `Alt` shortcuts and Fcitx switches modes globally.
#[no_mangle]
pub unsafe extern "C" fn borno_engine_handle_key(
    engine: *mut BornoEngine,
    key: u32,
    shift: u8,
    ctrl: u8,
    alt: u8,
) -> BornoAction {
    let Some(engine) = engine.as_mut() else {
        return BornoAction::passthrough();
    };

    if ctrl != 0 || alt != 0 {
        return BornoAction::passthrough();
    }

    let Some(key) = char::from_u32(key) else {
        return BornoAction::passthrough();
    };

    into_ffi_action(engine.handle_key(key, shift != 0, false, false))
}

/// Releases text returned in a [`BornoAction`]. Passing null is valid.
#[no_mangle]
pub unsafe extern "C" fn borno_action_free(text: *mut c_char) {
    if !text.is_null() {
        drop(CString::from_raw(text));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::CStr;

    unsafe fn take_all(action: BornoAction) -> (String, String) {
        let text = if action.text.is_null() {
            String::new()
        } else {
            CStr::from_ptr(action.text).to_str().unwrap().to_owned()
        };
        let preedit = if action.preedit.is_null() {
            String::new()
        } else {
            CStr::from_ptr(action.preedit).to_str().unwrap().to_owned()
        };
        borno_action_free(action.text);
        borno_action_free(action.preedit);
        (text, preedit)
    }

    #[test]
    fn starts_in_borno_unicode_zero_backspace_preedit() {
        let engine = borno_engine_new();
        let action = unsafe { borno_engine_handle_key(engine, 'j' as u32, 0, 0, 0) };
        assert_eq!(action.kind, BORNO_ACTION_PREEDIT);
        assert_eq!(action.backspaces, 0);
        assert_eq!(unsafe { take_all(action) }, ("ক".to_string(), String::new()));

        // Completing split vowel ও with 'f' updates preedit without any backspaces
        let action_e = unsafe { borno_engine_handle_key(engine, 'c' as u32, 0, 0, 0) };
        assert_eq!(action_e.kind, BORNO_ACTION_COMMIT_AND_PREEDIT);
        assert_eq!(unsafe { take_all(action_e) }, ("ক".to_string(), "ে".to_string()));

        unsafe { borno_engine_free(engine) };
    }

    #[test]
    fn conjunct_reorders_pre_kar_inside_preedit_without_backspaces() {
        let engine = borno_engine_new();
        let a1 = unsafe { borno_engine_handle_key(engine, 'd' as u32, 0, 0, 0) };
        assert_eq!(a1.kind, BORNO_ACTION_PREEDIT);
        assert_eq!(unsafe { take_all(a1) }.0, "ি");

        let a2 = unsafe { borno_engine_handle_key(engine, 'j' as u32, 0, 0, 0) };
        assert_eq!(a2.kind, BORNO_ACTION_PREEDIT);
        assert_eq!(unsafe { take_all(a2) }.0, "কি");

        let a3 = unsafe { borno_engine_handle_key(engine, 'g' as u32, 0, 0, 0) };
        assert_eq!(a3.kind, BORNO_ACTION_PREEDIT);
        assert_eq!(unsafe { take_all(a3) }.0, "ক্");

        let a4 = unsafe { borno_engine_handle_key(engine, 'k' as u32, 0, 0, 0) };
        assert_eq!(a4.kind, BORNO_ACTION_PREEDIT);
        assert_eq!(a4.backspaces, 0);
        assert_eq!(unsafe { take_all(a4) }.0, "ক্তি");

        let flushed = unsafe { borno_engine_flush(engine) };
        assert_eq!(flushed.kind, BORNO_ACTION_COMMIT);
        assert_eq!(unsafe { take_all(flushed) }.0, "ক্তি");

        unsafe { borno_engine_free(engine) };
    }

    #[test]
    fn reset_drops_pending_pre_kar() {
        let engine = borno_engine_new();
        let pending = unsafe { borno_engine_handle_key(engine, 'd' as u32, 0, 0, 0) };
        assert_eq!(pending.kind, BORNO_ACTION_PREEDIT);
        assert_eq!(unsafe { take_all(pending) }.0, "ি");

        unsafe { borno_engine_reset(engine) };
        let key = unsafe { borno_engine_handle_key(engine, 'j' as u32, 0, 0, 0) };
        assert_eq!(key.kind, BORNO_ACTION_PREEDIT);
        assert_eq!(unsafe { take_all(key) }.0, "ক");
        unsafe { borno_engine_free(engine) };
    }

    #[test]
    fn modified_and_invalid_events_passthrough() {
        let engine = borno_engine_new();
        let modified = unsafe { borno_engine_handle_key(engine, 'v' as u32, 0, 1, 1) };
        assert_eq!(modified.kind, BORNO_ACTION_PASSTHROUGH);
        let invalid = unsafe { borno_engine_handle_key(engine, 0x11_0000, 0, 0, 0) };
        assert_eq!(invalid.kind, BORNO_ACTION_PASSTHROUGH);
        unsafe { borno_engine_free(engine) };
    }

    #[test]
    fn null_engine_is_a_safe_passthrough() {
        let action = unsafe { borno_engine_handle_key(ptr::null_mut(), 'j' as u32, 0, 0, 0) };
        assert_eq!(action.kind, BORNO_ACTION_PASSTHROUGH);
        assert!(action.text.is_null());
        assert!(action.preedit.is_null());
        let flushed = unsafe { borno_engine_flush(ptr::null_mut()) };
        assert_eq!(flushed.kind, BORNO_ACTION_PASSTHROUGH);
    }
}
