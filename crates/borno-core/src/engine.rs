//! Core typing engine state machine and event dispatcher.

use crate::layout::{InputMode, KeyboardLayout};
use crate::phonetic::PhoneticEngine;
use crate::syllable::{BijoySyllableFsm, BijoyToken, SyllableStep};
use crate::unicode::create_borno_unicode_layout;

/// Action emitted by the engine to the OS input driver.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EngineAction {
    /// Let the operating system handle the physical key untouched.
    Passthrough,
    /// Send replacement text directly without erasing anything.
    Emit(String),
    /// Erase `backspaces` characters and inject `text`.
    Replace {
        backspaces: usize,
        text: String,
    },
    /// Set the inline preedit composition preview.
    Preedit(String),
    /// Commit the completed composition string and reset preedit.
    Commit(String),
    /// Atomically commit finished syllable(s) and set the next inline preedit.
    CommitAndPreedit {
        commit: String,
        preedit: String,
    },
    /// Reset active composition/preedit without committing.
    Reset,
    /// Layout mode was switched (e.g. from English to Borno Unicode).
    ModeSwitch(InputMode),
}

/// The core BornoFree input engine.
pub struct BornoEngine {
    pub mode: InputMode,
    prev_bangla_mode: InputMode,
    preedit_mode: bool,
    borno_unicode: KeyboardLayout,
    phonetic: PhoneticEngine,
    syllable: BijoySyllableFsm,
    last_screen_preedit: String,
    buffer: String,
    pub phonetic_raw_buffer: String,
    pub phonetic_rendered_len: usize,
}

impl Default for BornoEngine {
    fn default() -> Self {
        Self::new()
    }
}

impl BornoEngine {
    pub fn new() -> Self {
        Self::with_preedit_mode(false)
    }

    /// Creates an engine configured for inline Preedit composition (Zero-Backspace Wayland/Fcitx5).
    pub fn new_preedit() -> Self {
        Self::with_preedit_mode(true)
    }

    fn with_preedit_mode(preedit_mode: bool) -> Self {
        Self {
            mode: InputMode::English,
            prev_bangla_mode: InputMode::BornoUnicode,
            preedit_mode,
            borno_unicode: create_borno_unicode_layout(),
            phonetic: PhoneticEngine::new(),
            syllable: BijoySyllableFsm::new(),
            last_screen_preedit: String::with_capacity(32),
            buffer: String::with_capacity(64),
            phonetic_raw_buffer: String::with_capacity(32),
            phonetic_rendered_len: 0,
        }
    }

    /// Set the current input mode.
    pub fn set_mode(&mut self, new_mode: InputMode) {
        if self.mode == new_mode {
            return;
        }
        if new_mode != InputMode::English {
            self.prev_bangla_mode = new_mode;
        }
        self.mode = new_mode;
        self.reset_buffers();
    }

    /// Resets all active composition and typing buffers without changing the mode.
    pub fn reset_buffers(&mut self) {
        self.syllable.reset();
        self.last_screen_preedit.clear();
        self.buffer.clear();
        self.phonetic_raw_buffer.clear();
        self.phonetic_rendered_len = 0;
    }

    /// Commits and clears any active composition buffer (e.g. before navigation or shortcuts).
    pub fn flush(&mut self) -> EngineAction {
        match self.mode {
            InputMode::BornoUnicode => {
                let flushed = self.syllable.flush();
                self.last_screen_preedit.clear();
                self.buffer.clear();
                if self.preedit_mode {
                    match flushed {
                        Some(text) => EngineAction::Commit(text),
                        None => EngineAction::Passthrough,
                    }
                } else {
                    EngineAction::Passthrough
                }
            }
            InputMode::Phonetic => {
                if !self.phonetic_raw_buffer.is_empty() {
                    let out = self.phonetic.transliterate(&self.phonetic_raw_buffer);
                    self.phonetic_raw_buffer.clear();
                    self.phonetic_rendered_len = 0;
                    EngineAction::Commit(out)
                } else {
                    EngineAction::Passthrough
                }
            }
            _ => EngineAction::Passthrough,
        }
    }

    /// Returns whether an inline syllable or phonetic preedit is currently active.
    pub fn has_active_preedit(&self) -> bool {
        !self.syllable.is_empty() || !self.phonetic_raw_buffer.is_empty()
    }

    /// Returns the current text buffer.
    pub fn get_buffer(&self) -> &str {
        &self.buffer
    }

    /// Toggle between English and the most recently used Bengali mode (F12 shortcut).
    pub fn toggle_mode(&mut self) -> InputMode {
        let target = if self.mode == InputMode::English {
            self.prev_bangla_mode
        } else {
            InputMode::English
        };
        self.set_mode(target);
        target
    }

    /// Process a virtual key code directly (useful for OS-level hooks).
    pub fn handle_vk(&mut self, vk: u32, shift: bool, ctrl: bool, alt: bool) -> EngineAction {
        // Hotkey: F12 (VK_F12 = 0x7B) quick toggle between English and Bengali
        if vk == 0x7B {
            let new_mode = self.toggle_mode();
            return EngineAction::ModeSwitch(new_mode);
        }

        if let Some(ch) = vk_to_char(vk) {
            self.handle_key(ch, shift, ctrl, alt)
        } else {
            EngineAction::Passthrough
        }
    }

    /// Process a raw keyboard event.
    ///
    /// - `key`: Character or virtual key representation.
    /// - `shift`: Whether Shift is held.
    /// - `ctrl`: Whether Ctrl is held.
    /// - `alt`: Whether Alt is held.
    pub fn handle_key(&mut self, key: char, shift: bool, ctrl: bool, alt: bool) -> EngineAction {
        // 1. Check Hotkey Switches (Borno Toggle Behavior)
        if ctrl && alt {
            match key.to_ascii_uppercase() {
                'V' => {
                    let target_mode = if self.mode == InputMode::BornoUnicode {
                        InputMode::English
                    } else {
                        InputMode::BornoUnicode
                    };
                    self.set_mode(target_mode);
                    return EngineAction::ModeSwitch(target_mode);
                }
                'E' => {
                    self.set_mode(InputMode::English);
                    return EngineAction::ModeSwitch(InputMode::English);
                }
                'P' | 'A' => {
                    let target_mode = if self.mode == InputMode::Phonetic {
                        InputMode::English
                    } else {
                        InputMode::Phonetic
                    };
                    self.set_mode(target_mode);
                    return EngineAction::ModeSwitch(target_mode);
                }
                _ => {}
            }
        }

        // If Ctrl or Alt is pressed (e.g. Ctrl+C, Ctrl+V, Alt+Tab), clear active state and pass through.
        if ctrl || alt {
            self.reset_buffers();
            return EngineAction::Passthrough;
        }

        // 2. English Mode: Passthrough all
        if self.mode == InputMode::English {
            return EngineAction::Passthrough;
        }

        // 3. Avro Phonetic Mode (Clean, zero-latency preedit composition)
        if self.mode == InputMode::Phonetic {
            // Escape: Cancel active phonetic composition
            if key == '\x1b' {
                if !self.phonetic_raw_buffer.is_empty() {
                    self.phonetic_raw_buffer.clear();
                    self.phonetic_rendered_len = 0;
                    return EngineAction::Reset;
                }
                return EngineAction::Passthrough;
            }

            // Backspace: Delete within active preedit composition
            if key == '\x08' || key == '\x7f' {
                if !self.phonetic_raw_buffer.is_empty() {
                    self.phonetic_raw_buffer.pop();
                    if self.phonetic_raw_buffer.is_empty() {
                        self.phonetic_rendered_len = 0;
                        return EngineAction::Preedit(String::new());
                    } else {
                        let out = self.phonetic.transliterate(&self.phonetic_raw_buffer);
                        self.phonetic_rendered_len = out.chars().count();
                        return EngineAction::Preedit(out);
                    }
                }
                return EngineAction::Passthrough;
            }

            // Space: Word boundary -> commit composed word with space
            if key == ' ' {
                if !self.phonetic_raw_buffer.is_empty() {
                    let out = self.phonetic.transliterate(&self.phonetic_raw_buffer);
                    self.phonetic_raw_buffer.clear();
                    self.phonetic_rendered_len = 0;
                    return EngineAction::Commit(format!("{} ", out));
                }
                return EngineAction::Emit(" ".to_string());
            }

            // Enter / Return: Word boundary -> commit composed word without extra newline
            if key == '\n' || key == '\r' {
                if !self.phonetic_raw_buffer.is_empty() {
                    let out = self.phonetic.transliterate(&self.phonetic_raw_buffer);
                    self.phonetic_raw_buffer.clear();
                    self.phonetic_rendered_len = 0;
                    return EngineAction::Commit(out);
                }
                return EngineAction::Passthrough;
            }

            // Tab: Word boundary -> commit composed word with tab
            if key == '\t' {
                if !self.phonetic_raw_buffer.is_empty() {
                    let out = self.phonetic.transliterate(&self.phonetic_raw_buffer);
                    self.phonetic_raw_buffer.clear();
                    self.phonetic_rendered_len = 0;
                    return EngineAction::Commit(format!("{}\t", out));
                }
                return EngineAction::Passthrough;
            }

            // Punctuation delimiters that finish word composition
            if matches!(key, ',' | '?' | '!' | ';' | '(' | ')' | '[' | ']' | '{' | '}' | '<' | '>' | '/' | '\\' | '"' | '\'') {
                if !self.phonetic_raw_buffer.is_empty() {
                    let out = self.phonetic.transliterate(&self.phonetic_raw_buffer);
                    self.phonetic_raw_buffer.clear();
                    self.phonetic_rendered_len = 0;
                    return EngineAction::Commit(format!("{}{}", out, key));
                }
                return EngineAction::Emit(key.to_string());
            }

            // Phonetic token characters (alphanumeric and Avro symbols ., $, ^, :, `, ~, -)
            let is_phonetic_char = key.is_ascii_alphanumeric()
                || matches!(key, '.' | '$' | '^' | ':' | '`' | '~' | '-');

            if is_phonetic_char {
                self.phonetic_raw_buffer.push(key);
                let out = self.phonetic.transliterate(&self.phonetic_raw_buffer);
                self.phonetic_rendered_len = out.chars().count();
                return EngineAction::Preedit(out);
            }

            // Unrecognized character: commit active composition and append
            if !self.phonetic_raw_buffer.is_empty() {
                let out = self.phonetic.transliterate(&self.phonetic_raw_buffer);
                self.phonetic_raw_buffer.clear();
                self.phonetic_rendered_len = 0;
                return EngineAction::Commit(format!("{}{}", out, key));
            }

            return EngineAction::Passthrough;
        }

        // 4. Borno Unicode Mode (with Pre-Kar Deferred Reordering)
        if self.mode == InputMode::BornoUnicode {
            self.handle_borno_unicode_key(key, shift)
        } else {
            EngineAction::Passthrough
        }
    }

    /// Handles keystrokes in Borno Unicode (Bijoy 52 parity) mode via the syllable preedit FSM.
    ///
    /// Typists press pre-kars (`ি`, `ে`, `ৈ`) BEFORE the consonant cluster and Reph (`র্`) AFTER.
    /// In preedit mode (`new_preedit`), all reordering and backspace recovery occur atomically in
    /// the inline preedit string with zero synthetic backspaces.
    /// In direct mode (`new`), the diff adapter converts state transitions into minimal `Emit`/`Replace`.
    fn handle_borno_unicode_key(&mut self, key: char, shift: bool) -> EngineAction {
        // Escape cancels/clears any active unfinished syllable.
        if key == '\x1b' {
            if self.preedit_mode {
                return if self.syllable.is_empty() {
                    self.syllable.reset();
                    EngineAction::Passthrough
                } else {
                    self.syllable.reset();
                    EngineAction::Reset
                };
            }
            let old = std::mem::take(&mut self.last_screen_preedit);
            self.syllable.reset();
            self.buffer.clear();
            let bs = old.chars().count();
            return if bs > 0 {
                EngineAction::Replace {
                    backspaces: bs,
                    text: String::new(),
                }
            } else {
                EngineAction::Passthrough
            };
        }

        // Backspace undoes inside active preedit, or passes through when empty.
        if key == '\x08' || key == '\x7f' {
            let step = self.syllable.backspace();
            return self.finish_syllable_step(step);
        }

        // Tab / Enter / Return flush any active preedit.
        if matches!(key, '\t' | '\n' | '\r') {
            let flushed = self.syllable.flush();
            self.last_screen_preedit.clear();
            self.buffer.clear();
            if self.preedit_mode {
                return match flushed {
                    Some(text) if key == '\t' => EngineAction::Commit(format!("{}\t", text)),
                    Some(text) => EngineAction::Commit(text),
                    None => EngineAction::Passthrough,
                };
            }
            return EngineAction::Passthrough;
        }

        if let Some(tok) = BijoyToken::classify(&self.borno_unicode, key, shift) {
            let step = self.syllable.push(tok);
            self.finish_syllable_step(step)
        } else {
            // Unmapped key (e.g. '.', ',', '?', '!'): flush active preedit and preserve key.
            let flushed = self.syllable.flush();
            self.last_screen_preedit.clear();
            self.buffer.clear();
            if self.preedit_mode {
                match flushed {
                    Some(text) => EngineAction::Commit(format!("{}{}", text, key)),
                    None => EngineAction::Passthrough,
                }
            } else {
                EngineAction::Passthrough
            }
        }
    }

    fn finish_syllable_step(&mut self, step: SyllableStep) -> EngineAction {
        if self.preedit_mode {
            return match step {
                SyllableStep::Preedit(p) => EngineAction::Preedit(p),
                SyllableStep::Commit(c) => EngineAction::Commit(c),
                SyllableStep::CommitAndPreedit { commit, preedit } => {
                    EngineAction::CommitAndPreedit { commit, preedit }
                }
                SyllableStep::Reset => EngineAction::Reset,
                SyllableStep::PassthroughBackspace => EngineAction::Passthrough,
            };
        }

        if matches!(step, SyllableStep::PassthroughBackspace) {
            self.last_screen_preedit.clear();
            return EngineAction::Passthrough;
        }

        let old = std::mem::take(&mut self.last_screen_preedit);
        let (target_full, next_preedit) = match step {
            SyllableStep::Preedit(p) => (p.clone(), p),
            SyllableStep::Commit(c) => (c, String::new()),
            SyllableStep::CommitAndPreedit { commit, preedit } => {
                (format!("{}{}", commit, preedit), preedit)
            }
            SyllableStep::Reset => (String::new(), String::new()),
            SyllableStep::PassthroughBackspace => unreachable!(),
        };

        let lcp_chars = old
            .chars()
            .zip(target_full.chars())
            .take_while(|(a, b)| a == b)
            .count();
        let bs = old.chars().count() - lcp_chars;
        let suffix: String = target_full.chars().skip(lcp_chars).collect();
        self.last_screen_preedit = next_preedit;

        for _ in 0..bs {
            self.buffer.pop();
        }
        self.buffer.push_str(&suffix);
        if self.buffer.chars().count() > 32 {
            let start = self
                .buffer
                .char_indices()
                .nth_back(16)
                .map(|(i, _)| i)
                .unwrap_or(0);
            self.buffer = self.buffer[start..].to_string();
        }

        if bs == 0 {
            if suffix.is_empty() {
                EngineAction::Passthrough
            } else {
                EngineAction::Emit(suffix)
            }
        } else {
            EngineAction::Replace {
                backspaces: bs,
                text: suffix,
            }
        }
    }
}

/// Helper to map common Windows Virtual Key Codes (VK) to their base lowercase characters.
pub fn vk_to_char(vk: u32) -> Option<char> {
    match vk {
        0x30..=0x39 => char::from_u32(vk), // '0'..'9'
        0x41..=0x5A => char::from_u32(vk + 32), // 'A'..'Z' -> 'a'..'z'
        0xBA => Some(';'),  // VK_OEM_1
        0xBB => Some('='),  // VK_OEM_PLUS
        0xBC => Some(','),  // VK_OEM_COMMA
        0xBD => Some('-'),  // VK_OEM_MINUS
        0xBE => Some('.'),  // VK_OEM_PERIOD
        0xBF => Some('/'),  // VK_OEM_2
        0xC0 => Some('`'),  // VK_OEM_3
        0xDB => Some('['),  // VK_OEM_4
        0xDC => Some('\\'), // VK_OEM_5
        0xDD => Some(']'),  // VK_OEM_6
        0xDE => Some('\''), // VK_OEM_7
        0x20 => Some(' '),  // VK_SPACE
        0x08 => Some('\x08'), // VK_BACK
        0x0D => Some('\n'), // VK_RETURN
        _ => None,
    }
}
