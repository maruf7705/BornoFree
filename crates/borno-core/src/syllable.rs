//! Deterministic Bijoy 52 Unicode syllable preedit finite-state machine.
//!
//! Models a single active Bengali syllable from Bijoy visual keystrokes
//! (`03 Unicode.xml` + `Delay`/`DeInc1`/`DeInc2`/`MoveL`/`Xtra`) and renders
//! canonical Unicode codepoint order in-place before committing, eliminating
//! synthetic Backspace / `deleteSurroundingText` races on Wayland.

use crate::bengali::{is_consonant, KHANDA_TA};
use crate::layout::KeyboardLayout;

/// Normalize shifted XKB/Wayland characters into `(base_key, shift)` for US-ANSI.
///
/// For example, on Linux XKB Shift+7 sends keysym `'&'` with `shift=true`; this maps
/// `'&'` back to `('7', true)` so keymap lookup is identical across Windows VK and XKB.
pub fn normalize_bijoy_key(key: char, shift: bool) -> (char, bool) {
    match key {
        'A'..='Z' => (key.to_ascii_lowercase(), true),
        '!' => ('1', true),
        '@' => ('2', true),
        '#' => ('3', true),
        '$' => ('4', true),
        '%' => ('5', true),
        '^' => ('6', true),
        '&' => ('7', true),
        '*' => ('8', true),
        '(' => ('9', true),
        ')' => ('0', true),
        '_' => ('-', true),
        '|' => ('\\', true),
        '"' => ('\'', true),
        '~' => ('`', true),
        _ => (key, shift),
    }
}

/// Internal classified key token for Bijoy 52 composition.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BijoyToken {
    Space,
    PreKar(char),               // 'ি', 'ে', 'ৈ'
    PostKar(char),              // 'া', 'ী', 'ু', 'ূ', 'ৃ', 'ৗ'
    Halant,                     // '্'
    RaPhola,                    // "্র"
    JaPhola,                    // "্য"
    Reph,                       // "র্"
    Consonant { ch: char, is_xtra_ra: bool },
    IndependentVowel(char),     // 'অ', 'ও'
    ResolvedVowel(char),        // Post-halant resolved vowel (e.g., ই in দেই)
    Bindu,                      // 'ঁ'
    PostMark(char),             // 'ং', 'ঃ'
    QuoteSingleClose,           // '’' (turns into '‘' after space)
    QuoteDoubleClose,           // '”' (turns into '“' after space)
    DirectSymbol(String),       // Digits, '।', '৳', 'ৎ', etc.
}

impl BijoyToken {
    /// Classify a raw key event against the given Bijoy layout.
    pub fn classify(layout: &KeyboardLayout, raw_key: char, shift: bool) -> Option<Self> {
        let (base, eff_shift) = normalize_bijoy_key(raw_key, shift);
        let mapped = layout.lookup(base, eff_shift)?;
        Some(match mapped {
            " " => Self::Space,
            "ি" => Self::PreKar('ি'),
            "ে" => Self::PreKar('ে'),
            "ৈ" => Self::PreKar('ৈ'),
            "া" => Self::PostKar('া'),
            "ী" => Self::PostKar('ী'),
            "ু" => Self::PostKar('ু'),
            "ূ" => Self::PostKar('ূ'),
            "ৃ" => Self::PostKar('ৃ'),
            "ৗ" => Self::PostKar('ৗ'),
            "্" => Self::Halant,
            "্র" => Self::RaPhola,
            "্য" => Self::JaPhola,
            "র্" => Self::Reph,
            "অ" => Self::IndependentVowel('অ'),
            "ও" => Self::IndependentVowel('ও'),
            "ঁ" => Self::Bindu,
            "ং" => Self::PostMark('ং'),
            "ঃ" => Self::PostMark('ঃ'),
            "’" => Self::QuoteSingleClose,
            "”" => Self::QuoteDoubleClose,
            other => {
                let mut chars = other.chars();
                if let (Some(ch), None) = (chars.next(), chars.next()) {
                    if ch != KHANDA_TA && is_consonant(ch) {
                        return Some(Self::Consonant {
                            ch,
                            is_xtra_ra: base == 'v' && !eff_shift,
                        });
                    }
                }
                Self::DirectSymbol(other.to_string())
            }
        })
    }
}

/// Halant + Kar -> Independent vowel rule from `03 Unicode.xml`.
fn halant_to_independent_vowel(tok: &BijoyToken) -> Option<char> {
    match tok {
        BijoyToken::PreKar('ি') => Some('ই'),
        BijoyToken::PostKar('ী') => Some('ঈ'),
        BijoyToken::PostKar('ু') => Some('উ'),
        BijoyToken::PostKar('ূ') => Some('ঊ'),
        BijoyToken::PostKar('ৃ') => Some('ঋ'),
        BijoyToken::PreKar('ে') => Some('এ'),
        BijoyToken::PreKar('ৈ') => Some('ঐ'),
        BijoyToken::PostKar('ৗ') => Some('ঔ'),
        BijoyToken::PostKar('া') => Some('আ'),
        _ => None,
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ConsonantSegment {
    Simple(char),
    /// `র` + ZWJ (`U+200D`) + `্` + `য` (repha-avoiding ra-japhala).
    RaJaPhala,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum ParsedSyllable {
    Empty,
    LeadingHalant {
        explicit_zwnj: bool,
    },
    IndependentVowel {
        vowel: char,
        bindu: bool,
        trailing_mark: Option<char>,
    },
    StandaloneBindu {
        post_kar: Option<char>,
    },
    StandaloneLiteral(String),
    Consonant {
        reph: bool,
        segments: Vec<ConsonantSegment>,
        has_xtra_ra_tail: bool,
        trailing_halant: bool,
        explicit_zwnj: bool,
        pre_kar: Option<char>,
        post_kar: Option<char>,
        bindu: bool,
        bindu_before_base: bool,
        trailing_mark: Option<char>,
    },
}

impl ParsedSyllable {
    fn try_parse(keys: &[BijoyToken]) -> Option<Self> {
        let mut state = Self::Empty;
        for tok in keys {
            state = state.step(tok)?;
        }
        Some(state)
    }

    fn step(self, tok: &BijoyToken) -> Option<Self> {
        match (self, tok) {
            (Self::Empty, BijoyToken::PreKar(k)) => Some(Self::Consonant {
                reph: false,
                segments: Vec::new(),
                has_xtra_ra_tail: false,
                trailing_halant: false,
                explicit_zwnj: false,
                pre_kar: Some(*k),
                post_kar: None,
                bindu: false,
                bindu_before_base: false,
                trailing_mark: None,
            }),
            (Self::Empty, BijoyToken::Consonant { ch, is_xtra_ra }) => Some(Self::Consonant {
                reph: false,
                segments: vec![ConsonantSegment::Simple(*ch)],
                has_xtra_ra_tail: *is_xtra_ra,
                trailing_halant: false,
                explicit_zwnj: false,
                pre_kar: None,
                post_kar: None,
                bindu: false,
                bindu_before_base: false,
                trailing_mark: None,
            }),
            (Self::Empty, BijoyToken::Halant) => {
                Some(Self::LeadingHalant { explicit_zwnj: false })
            }
            (Self::Empty, BijoyToken::IndependentVowel(v))
            | (Self::Empty, BijoyToken::ResolvedVowel(v)) => Some(Self::IndependentVowel {
                vowel: *v,
                bindu: false,
                trailing_mark: None,
            }),
            (Self::Empty, BijoyToken::Bindu) => Some(Self::StandaloneBindu { post_kar: None }),
            (Self::Empty, BijoyToken::Reph) => Some(Self::StandaloneLiteral("র্".to_string())),
            (Self::Empty, BijoyToken::RaPhola) => Some(Self::StandaloneLiteral("্র".to_string())),
            (Self::Empty, BijoyToken::JaPhola) => Some(Self::StandaloneLiteral("্য".to_string())),

            (Self::LeadingHalant { explicit_zwnj: false }, BijoyToken::Halant) => {
                Some(Self::LeadingHalant { explicit_zwnj: true })
            }
            (Self::LeadingHalant { explicit_zwnj: false }, tok) => {
                let vowel = halant_to_independent_vowel(tok)?;
                Some(Self::IndependentVowel {
                    vowel,
                    bindu: false,
                    trailing_mark: None,
                })
            }

            (
                Self::StandaloneBindu { post_kar: None },
                BijoyToken::PostKar(k @ ('া' | 'ু' | 'ূ' | 'ৃ')),
            ) => Some(Self::StandaloneBindu { post_kar: Some(*k) }),

            (
                Self::IndependentVowel {
                    vowel: 'অ',
                    bindu: false,
                    trailing_mark: None,
                },
                BijoyToken::PostKar('া'),
            ) => Some(Self::IndependentVowel {
                vowel: 'আ',
                bindu: false,
                trailing_mark: None,
            }),
            (
                Self::IndependentVowel {
                    vowel,
                    bindu: false,
                    trailing_mark: None,
                },
                BijoyToken::Bindu,
            ) => Some(Self::IndependentVowel {
                vowel,
                bindu: true,
                trailing_mark: None,
            }),
            (
                Self::IndependentVowel {
                    vowel,
                    bindu,
                    trailing_mark: None,
                },
                BijoyToken::PostMark(m),
            ) => Some(Self::IndependentVowel {
                vowel,
                bindu,
                trailing_mark: Some(*m),
            }),

            (
                Self::Consonant {
                    mut reph,
                    mut segments,
                    mut has_xtra_ra_tail,
                    mut trailing_halant,
                    mut explicit_zwnj,
                    pre_kar,
                    mut post_kar,
                    mut bindu,
                    mut bindu_before_base,
                    mut trailing_mark,
                },
                tok,
            ) => {
                if trailing_mark.is_some() || explicit_zwnj {
                    return None;
                }

                if segments.is_empty() {
                    match tok {
                        BijoyToken::Bindu if !bindu => {
                            bindu = true;
                            bindu_before_base = true;
                        }
                        BijoyToken::Consonant { ch, is_xtra_ra } => {
                            segments.push(ConsonantSegment::Simple(*ch));
                            has_xtra_ra_tail = *is_xtra_ra;
                        }
                        _ => return None,
                    }
                    return Some(Self::Consonant {
                        reph,
                        segments,
                        has_xtra_ra_tail,
                        trailing_halant,
                        explicit_zwnj,
                        pre_kar,
                        post_kar,
                        bindu,
                        bindu_before_base,
                        trailing_mark,
                    });
                }

                let bindu_after_base = bindu && !bindu_before_base;
                if trailing_halant {
                    match tok {
                        BijoyToken::Consonant { ch, .. } => {
                            segments.push(ConsonantSegment::Simple(*ch));
                            has_xtra_ra_tail = false;
                            trailing_halant = false;
                        }
                        BijoyToken::Halant => {
                            trailing_halant = false;
                            explicit_zwnj = true;
                        }
                        _ => return None,
                    }
                } else {
                    match tok {
                        BijoyToken::Halant
                            if !bindu_after_base && !reph && post_kar.is_none() =>
                        {
                            trailing_halant = true;
                        }
                        BijoyToken::RaPhola
                            if !bindu_after_base
                                && post_kar.map_or(true, |k| matches!(k, 'ু' | 'ূ' | 'ৃ')) =>
                        {
                            segments.push(ConsonantSegment::Simple('র'));
                            has_xtra_ra_tail = false;
                        }
                        BijoyToken::JaPhola
                            if !bindu_after_base
                                && post_kar.map_or(true, |k| matches!(k, 'ু' | 'ূ' | 'ৃ')) =>
                        {
                            if segments.len() == 1
                                && has_xtra_ra_tail
                                && post_kar.is_none()
                            {
                                segments[0] = ConsonantSegment::RaJaPhala;
                            } else {
                                segments.push(ConsonantSegment::Simple('য'));
                            }
                            has_xtra_ra_tail = false;
                        }
                        BijoyToken::Reph if !reph => {
                            reph = true;
                        }
                        BijoyToken::PostKar(k) if post_kar.is_none() => match pre_kar {
                            Some('ে') if matches!(*k, 'া' | 'ৗ') => post_kar = Some(*k),
                            Some(_) => return None,
                            None => {
                                if bindu_after_base
                                    && !matches!(*k, 'া' | 'ু' | 'ূ' | 'ৃ')
                                {
                                    return None;
                                }
                                post_kar = Some(*k);
                            }
                        },
                        BijoyToken::Bindu if !bindu => {
                            bindu = true;
                        }
                        BijoyToken::PostMark(m) => {
                            trailing_mark = Some(*m);
                        }
                        _ => return None,
                    }
                }

                Some(Self::Consonant {
                    reph,
                    segments,
                    has_xtra_ra_tail,
                    trailing_halant,
                    explicit_zwnj,
                    pre_kar,
                    post_kar,
                    bindu,
                    bindu_before_base,
                    trailing_mark,
                })
            }

            _ => None,
        }
    }

    fn render_internal(&self, flush_dangling_halant: bool) -> String {
        match self {
            Self::Empty => String::new(),
            Self::LeadingHalant { explicit_zwnj: false } => "্".to_string(),
            Self::LeadingHalant { explicit_zwnj: true } => "্\u{200C}".to_string(),
            Self::IndependentVowel {
                vowel,
                bindu,
                trailing_mark,
            } => {
                let mut s = String::with_capacity(8);
                s.push(*vowel);
                if *bindu {
                    s.push('ঁ');
                }
                if let Some(m) = trailing_mark {
                    s.push(*m);
                }
                s
            }
            Self::StandaloneBindu { post_kar } => {
                let mut s = String::with_capacity(6);
                if let Some(k) = post_kar {
                    s.push(*k);
                }
                s.push('ঁ');
                s
            }
            Self::StandaloneLiteral(s) => s.clone(),
            Self::Consonant {
                reph,
                segments,
                trailing_halant,
                explicit_zwnj,
                pre_kar,
                post_kar,
                bindu,
                trailing_mark,
                ..
            } => {
                let mut out = String::with_capacity(16);
                if *reph {
                    out.push_str("র্");
                }
                for (i, seg) in segments.iter().enumerate() {
                    if i > 0 {
                        out.push('্');
                    }
                    match seg {
                        ConsonantSegment::Simple(c) => out.push(*c),
                        ConsonantSegment::RaJaPhala => out.push_str("র\u{200D}্য"),
                    }
                }
                // Bijoy DeInc2: while `trailing_halant` holds a pre-kar waiting for the next
                // consonant, display clean `্` without broken dotted-circle `ি`/`ে`;
                // on flush without next consonant, restore `pre_kar` instead of dangling halant.
                if *trailing_halant {
                    if flush_dangling_halant && pre_kar.is_some() {
                        if let Some(pre) = pre_kar {
                            out.push(*pre);
                        }
                        if *bindu {
                            out.push('ঁ');
                        }
                    } else {
                        out.push('্');
                    }
                    return out;
                }
                if *explicit_zwnj {
                    out.push_str("্\u{200C}");
                }
                match (*pre_kar, *post_kar) {
                    (Some('ে'), Some('া')) => out.push('ো'),
                    (Some('ে'), Some('ৗ')) => out.push('ৌ'),
                    (Some(pre), None) => out.push(pre),
                    (None, Some(post)) => out.push(post),
                    (Some(pre), Some(post)) => {
                        out.push(pre);
                        out.push(post);
                    }
                    (None, None) => {}
                }
                if *bindu {
                    out.push('ঁ');
                }
                if let Some(m) = trailing_mark {
                    out.push(*m);
                }
                out
            }
        }
    }

    fn render(&self) -> String {
        self.render_internal(false)
    }

    fn render_flush(&self) -> String {
        self.render_internal(true)
    }

    fn ends_with_attachable_halant(&self) -> bool {
        matches!(
            self,
            Self::Consonant {
                segments,
                trailing_halant: true,
                ..
            } if !segments.is_empty()
        )
    }
}

/// Output transition produced by pushing one Bijoy token or Backspace.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SyllableStep {
    /// Preedit updated in place; nothing committed yet.
    Preedit(String),
    /// Active preedit was committed without starting a new preedit.
    Commit(String),
    /// Previous syllable committed AND new preedit began atomically.
    CommitAndPreedit { commit: String, preedit: String },
    /// Preedit cleared to empty (e.g. Backspace removed the last key of active preedit).
    Reset,
    /// Backspace pressed while preedit was already empty: let client/OS handle it.
    PassthroughBackspace,
}

/// Stateful single-syllable FSM for Bijoy 52 Unicode typing.
#[derive(Debug, Clone)]
pub struct BijoySyllableFsm {
    keys: Vec<BijoyToken>,
    after_space: bool,
}

impl Default for BijoySyllableFsm {
    fn default() -> Self {
        Self::new()
    }
}

impl BijoySyllableFsm {
    pub fn new() -> Self {
        Self {
            keys: Vec::with_capacity(8),
            after_space: false,
        }
    }

    pub fn reset(&mut self) {
        self.keys.clear();
        self.after_space = false;
    }

    pub fn current_preedit(&self) -> String {
        ParsedSyllable::try_parse(&self.keys)
            .map(|p| p.render())
            .unwrap_or_default()
    }

    pub fn is_empty(&self) -> bool {
        self.keys.is_empty()
    }

    /// Commit and clear any active preedit, returning it if non-empty.
    pub fn flush(&mut self) -> Option<String> {
        self.after_space = false;
        if self.keys.is_empty() {
            return None;
        }
        let s = ParsedSyllable::try_parse(&self.keys)
            .map(|p| p.render_flush())
            .unwrap_or_default();
        self.keys.clear();
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    }

    /// Handle Backspace within the active syllable using exact keystroke undo.
    pub fn backspace(&mut self) -> SyllableStep {
        if self.keys.is_empty() {
            self.after_space = false;
            return SyllableStep::PassthroughBackspace;
        }
        self.keys.pop();
        if self.keys.is_empty() {
            SyllableStep::Reset
        } else {
            SyllableStep::Preedit(self.current_preedit())
        }
    }

    /// Process one classified Bijoy token.
    pub fn push(&mut self, token: BijoyToken) -> SyllableStep {
        // 1. Try continuing the active syllable in-place.
        if !matches!(
            token,
            BijoyToken::Space
                | BijoyToken::DirectSymbol(_)
                | BijoyToken::QuoteSingleClose
                | BijoyToken::QuoteDoubleClose
        ) {
            let mut candidate = self.keys.clone();
            candidate.push(token.clone());
            if let Some(parsed) = ParsedSyllable::try_parse(&candidate) {
                self.keys = candidate;
                self.after_space = false;
                return SyllableStep::Preedit(parsed.render());
            }
        }

        // 2. Halant + kar/vowel resolution after consonant cluster (e.g. দেই, কেউ, বই).
        if let Some(cur) = ParsedSyllable::try_parse(&self.keys) {
            if cur.ends_with_attachable_halant() {
                if let Some(vowel) = halant_to_independent_vowel(&token) {
                    self.keys.pop(); // remove trailing Halant
                    let commit = self.current_preedit();
                    self.keys.clear();
                    self.keys.push(BijoyToken::ResolvedVowel(vowel));
                    self.after_space = false;
                    return SyllableStep::CommitAndPreedit {
                        commit,
                        preedit: self.current_preedit(),
                    };
                }
            }
        }

        // 3. Otherwise flush active preedit (if any) and process token at fresh boundary.
        let mut committed = if self.keys.is_empty() {
            String::new()
        } else {
            let prev = ParsedSyllable::try_parse(&self.keys)
                .map(|p| p.render_flush())
                .unwrap_or_default();
            self.keys.clear();
            self.after_space = false;
            prev
        };

        let was_after_space = self.after_space;
        match token {
            BijoyToken::Space => {
                self.after_space = true;
                committed.push(' ');
                SyllableStep::Commit(committed)
            }
            BijoyToken::DirectSymbol(s) => {
                self.after_space = false;
                committed.push_str(&s);
                SyllableStep::Commit(committed)
            }
            BijoyToken::QuoteSingleClose => {
                self.after_space = false;
                committed.push(if was_after_space { '‘' } else { '’' });
                SyllableStep::Commit(committed)
            }
            BijoyToken::QuoteDoubleClose => {
                self.after_space = false;
                committed.push(if was_after_space { '“' } else { '”' });
                SyllableStep::Commit(committed)
            }
            BijoyToken::PostKar(k) => {
                self.after_space = false;
                if was_after_space && matches!(k, 'ু' | 'ূ' | 'ৃ') {
                    committed.push('\u{200D}');
                }
                committed.push(k);
                SyllableStep::Commit(committed)
            }
            BijoyToken::PostMark(m) => {
                self.after_space = false;
                committed.push(m);
                SyllableStep::Commit(committed)
            }
            tok => {
                self.after_space = false;
                self.keys.push(tok);
                let preedit = self.current_preedit();
                if committed.is_empty() {
                    SyllableStep::Preedit(preedit)
                } else {
                    SyllableStep::CommitAndPreedit {
                        commit: committed,
                        preedit,
                    }
                }
            }
        }
    }
}
