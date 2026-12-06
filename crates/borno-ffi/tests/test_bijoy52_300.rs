use borno_core::{BornoEngine, EngineAction, InputMode};
use borno_ffi::*;
use serde::Deserialize;
use std::ffi::CStr;

const SUITE_JSON: &str = include_str!("../../borno-core/tests/fixtures/bijoy52_300_cases.json");

#[derive(Deserialize)]
struct Suite {
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    id: String,
    tier: u8,
    category: String,
    #[allow(dead_code)]
    kind: String,
    keys: Vec<String>,
    expected: String,
    expected_ic2: Option<String>,
    expect_passthrough: bool,
    note: String,
}

fn hex_cps(s: &str) -> String {
    s.chars()
        .map(|c| format!("U+{:04X}", c as u32))
        .collect::<Vec<_>>()
        .join(" ")
}

fn parse_key_token(tok: &str, physical_vk_mode: bool) -> (char, bool) {
    match tok {
        "<BS>" => ('\x08', false),
        "<ENTER>" => ('\n', false),
        "<TAB>" => ('\t', false),
        "<ESC>" => ('\x1b', false),
        "<SPACE>" => (' ', false),
        s => {
            let c = s.chars().next().unwrap();
            let shift = c.is_ascii_uppercase()
                || matches!(
                    c,
                    '!' | '@' | '#' | '$' | '%' | '^' | '&' | '*' | '(' | ')' | '_' | '+' | '{'
                        | '}' | '|' | ':' | '"' | '~' | '<' | '>' | '?'
                );
            if !physical_vk_mode {
                // Linux XKB/Wayland sends shifted keysym directly (e.g. '&' + shift=true).
                return (c, shift);
            }
            let base = match c {
                '!' => '1',
                '@' => '2',
                '#' => '3',
                '$' => '4',
                '%' => '5',
                '^' => '6',
                '&' => '7',
                '*' => '8',
                '(' => '9',
                ')' => '0',
                '_' => '-',
                '+' => '=',
                '{' => '[',
                '}' => ']',
                '|' => '\\',
                ':' => ';',
                '"' => '\'',
                '~' => '`',
                '<' => ',',
                '>' => '.',
                '?' => '/',
                x if x.is_ascii_uppercase() => x.to_ascii_lowercase(),
                x => x,
            };
            (base, shift)
        }
    }
}

unsafe fn take_ffi_action(act: BornoAction) -> (u32, usize, String, String) {
    let text = if act.text.is_null() {
        String::new()
    } else {
        CStr::from_ptr(act.text).to_str().unwrap().to_owned()
    };
    let preedit = if act.preedit.is_null() {
        String::new()
    } else {
        CStr::from_ptr(act.preedit).to_str().unwrap().to_owned()
    };
    borno_action_free(act.text);
    borno_action_free(act.preedit);
    (act.kind, act.backspaces, text, preedit)
}

/// Simulates the fixed `linux/fcitx5/src/borno.cpp` Wayland Zero-Backspace integration
/// using two isolated Fcitx InputContexts (IC1 & IC2), XKB shifted keysyms,
/// `borno_engine_flush` before nav/chords/Return/Tab, and lifecycle resets.
fn run_fcitx5_wayland_ffi(keys: &[String]) -> (String, String, usize, bool) {
    let ic1 = borno_engine_new();
    let ic2 = borno_engine_new();
    let mut out1 = String::new();
    let mut out2 = String::new();
    let mut pre1 = String::new();
    let mut pre2 = String::new();
    let mut backspaces_emitted = 0usize;
    let mut had_passthrough = false;

    for tok in keys {
        let (target_ic, body) = if let Some(rest) = tok.strip_prefix("IC1:") {
            (1, rest)
        } else if let Some(rest) = tok.strip_prefix("IC2:") {
            (2, rest)
        } else {
            (1, tok.as_str())
        };
        let eng = if target_ic == 1 { ic1 } else { ic2 };
        let out = if target_ic == 1 { &mut out1 } else { &mut out2 };
        let pre = if target_ic == 1 { &mut pre1 } else { &mut pre2 };

        if let Some(ev) = body.strip_prefix("EVENT:") {
            match ev {
                "focusOut" | "reset" | "deactivate" => {
                    pre.clear();
                    unsafe { borno_engine_reset(eng) };
                }
                "activate" | "mode_bangla" => {
                    unsafe { borno_engine_set_mode(eng, 1) };
                }
                "mode_phonetic" => {
                    unsafe { borno_engine_set_mode(eng, 3) };
                }
                _ => {}
            }
            continue;
        }

        if body.starts_with("NAV:") || body.starts_with("CHORD:") || matches!(body, "<ENTER>" | "<TAB>") {
            // Exact mirror of `isFlushBeforePassthroughKey` + `flushPreedit` in borno.cpp:
            let (kind, _, commit_text, _) = unsafe { take_ffi_action(borno_engine_flush(eng)) };
            if kind == BORNO_ACTION_COMMIT {
                pre.clear();
                out.push_str(&commit_text);
            } else {
                had_passthrough = true;
            }
            if body == "<TAB>" {
                out.push('\t');
            }
            continue;
        }

        let (key_ch, shift) = parse_key_token(body, false);
        let act = unsafe {
            borno_engine_handle_key(eng, key_ch as u32, if shift { 1 } else { 0 }, 0, 0)
        };
        let (kind, bs, text, new_pre) = unsafe { take_ffi_action(act) };

        match kind {
            BORNO_ACTION_PASSTHROUGH => {
                had_passthrough = true;
                if key_ch == '\x08' {
                    out.pop();
                } else if key_ch != '\n' && key_ch != '\x1b' {
                    out.push(key_ch);
                }
            }
            BORNO_ACTION_PREEDIT => {
                *pre = text;
            }
            BORNO_ACTION_COMMIT => {
                pre.clear();
                out.push_str(&text);
            }
            BORNO_ACTION_COMMIT_AND_PREEDIT => {
                pre.clear();
                out.push_str(&text);
                *pre = new_pre;
            }
            BORNO_ACTION_RESET => {
                pre.clear();
            }
            BORNO_ACTION_REPLACE => {
                backspaces_emitted += bs;
                for _ in 0..bs {
                    out.pop();
                }
                out.push_str(&text);
            }
            BORNO_ACTION_EMIT => {
                out.push_str(&text);
            }
            _ => {}
        }
    }

    // Rendered client text is committed document + visible inline preedit.
    out1.push_str(&pre1);
    out2.push_str(&pre2);

    unsafe {
        borno_engine_free(ic1);
        borno_engine_free(ic2);
    }
    (out1, out2, backspaces_emitted, had_passthrough)
}

fn passthrough_char(tok: &str, key_ch: char) -> Option<char> {
    match tok {
        "<ENTER>" | "<ESC>" | "<BS>" => None,
        "<TAB>" => Some('\t'),
        "<SPACE>" => Some(' '),
        s => s.chars().next().or(Some(key_ch)),
    }
}

/// Simulates `borno-core` Direct VK mode (`BornoEngine::new()`) across the suite.
fn run_core_direct_vk(keys: &[String]) -> (String, String, bool) {
    let mut eng1 = BornoEngine::new();
    eng1.set_mode(InputMode::BornoUnicode);
    let mut eng2 = BornoEngine::new();
    eng2.set_mode(InputMode::BornoUnicode);
    let mut out1 = String::new();
    let mut out2 = String::new();
    let mut passthrough = false;

    for tok in keys {
        let (target_ic, body) = if let Some(rest) = tok.strip_prefix("IC1:") {
            (1, rest)
        } else if let Some(rest) = tok.strip_prefix("IC2:") {
            (2, rest)
        } else {
            (1, tok.as_str())
        };
        let eng = if target_ic == 1 { &mut eng1 } else { &mut eng2 };
        let out = if target_ic == 1 { &mut out1 } else { &mut out2 };

        if let Some(ev) = body.strip_prefix("EVENT:") {
            match ev {
                "focusOut" | "reset" | "deactivate" => {
                    eng.reset_buffers();
                    // In Direct SendInput mode, reset drops pending engine buffer; in GUI/FFI
                    // preedit mode the unaccepted client preedit clears visually too.
                    out.clear();
                }
                "activate" | "mode_bangla" => eng.set_mode(InputMode::BornoUnicode),
                "mode_phonetic" => eng.set_mode(InputMode::Phonetic),
                _ => {}
            }
            continue;
        }
        if body.starts_with("NAV:") {
            let _ = eng.flush();
            continue;
        }
        if let Some(ch_s) = body.strip_prefix("CHORD:") {
            let ch = ch_s.chars().last().unwrap_or('a');
            let _ = eng.handle_key(ch, false, true, false);
            continue;
        }

        let (key_ch, shift) = parse_key_token(body, true);
        match eng.handle_key(key_ch, shift, false, false) {
            EngineAction::Passthrough => {
                passthrough = true;
                if key_ch == '\x08' {
                    out.pop();
                } else if let Some(pc) = passthrough_char(body, key_ch) {
                    out.push(pc);
                }
            }
            EngineAction::Emit(s) | EngineAction::Commit(s) => out.push_str(&s),
            EngineAction::CommitAndPreedit { commit, .. } => out.push_str(&commit),
            EngineAction::Replace { backspaces, text } => {
                for _ in 0..backspaces {
                    out.pop();
                }
                out.push_str(&text);
            }
            EngineAction::Preedit(_) | EngineAction::Reset | EngineAction::ModeSwitch(_) => {}
        }
    }

    (out1, out2, passthrough)
}

#[test]
fn bijoy52_300_case_parity_and_zero_backspace_wayland() {
    let suite: Suite = serde_json::from_str(SUITE_JSON).expect("valid suite json");
    assert_eq!(suite.cases.len(), 300);

    let mut core_pass = 0usize;
    let mut fcitx_pass = 0usize;
    let mut tier_core_pass = [0usize; 6];
    let mut tier_fcitx_pass = [0usize; 6];
    let mut tier_total = [0usize; 6];
    let mut core_failures = Vec::new();
    let mut fcitx_failures = Vec::new();

    for c in &suite.cases {
        tier_total[c.tier as usize] += 1;

        let (core_out, core_ic2, core_pt) = run_core_direct_vk(&c.keys);
        let core_ok = if c.expect_passthrough {
            core_pt && core_out == c.expected
        } else if let Some(ref ic2) = c.expected_ic2 {
            core_out == c.expected && &core_ic2 == ic2
        } else {
            core_out == c.expected
        };
        if core_ok {
            core_pass += 1;
            tier_core_pass[c.tier as usize] += 1;
        } else {
            core_failures.push(format!(
                "[{}] T{} ({}) keys={:?} | expected='{}' [{}] | actual='{}' [{}] (pt={}) | {}",
                c.id,
                c.tier,
                c.category,
                c.keys,
                c.expected,
                hex_cps(&c.expected),
                core_out,
                hex_cps(&core_out),
                core_pt,
                c.note
            ));
        }

        let (fx_out, fx_ic2, fx_bs, fx_pt) = run_fcitx5_wayland_ffi(&c.keys);
        let fx_ok = if c.expect_passthrough {
            fx_pt && fx_out == c.expected && fx_bs == 0
        } else if let Some(ref ic2) = c.expected_ic2 {
            fx_out == c.expected && &fx_ic2 == ic2 && fx_bs == 0
        } else {
            fx_out == c.expected && fx_bs == 0
        };
        if fx_ok {
            fcitx_pass += 1;
            tier_fcitx_pass[c.tier as usize] += 1;
        } else {
            fcitx_failures.push(format!(
                "[{}] T{} ({}) keys={:?} | expected='{}' [{}] | actual='{}' [{}] (bs={}, pt={}) | {}",
                c.id,
                c.tier,
                c.category,
                c.keys,
                c.expected,
                hex_cps(&c.expected),
                fx_out,
                hex_cps(&fx_out),
                fx_bs,
                fx_pt,
                c.note
            ));
        }
    }

    println!("\n=== POST-FIX 300-CASE DIFFERENTIAL VERIFICATION ===");
    println!("Core Direct VK pass: {}/300 ({:.1}%)", core_pass, core_pass as f64 / 3.0);
    println!("Fcitx5 Wayland Zero-BS pass: {}/300 ({:.1}%)", fcitx_pass, fcitx_pass as f64 / 3.0);
    for t in 1..=5 {
        println!(
            "  Tier {}: core={}/{}, fcitx5_zero_bs={}/{}",
            t, tier_core_pass[t], tier_total[t], tier_fcitx_pass[t], tier_total[t]
        );
    }

    assert!(
        core_failures.is_empty(),
        "Core Direct VK had {} failures:\n{}",
        core_failures.len(),
        core_failures.join("\n")
    );
    assert!(
        fcitx_failures.is_empty(),
        "Fcitx5 Wayland Zero-BS had {} failures:\n{}",
        fcitx_failures.len(),
        fcitx_failures.join("\n")
    );
    assert_eq!(core_pass, 300);
    assert_eq!(fcitx_pass, 300);
}
