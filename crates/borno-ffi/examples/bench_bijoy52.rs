use borno_core::{BornoEngine, EngineAction, InputMode};
use borno_ffi::*;
use serde::Deserialize;
use std::hint::black_box;
use std::time::Instant;

const SUITE_JSON: &str = include_str!("../../borno-core/tests/fixtures/bijoy52_300_cases.json");

#[derive(Deserialize)]
struct Suite {
    cases: Vec<Case>,
}

#[derive(Deserialize)]
struct Case {
    tier: u8,
    keys: Vec<String>,
}

#[derive(Clone, Copy)]
enum CompiledTok {
    Key(char, bool),
    VkKey(char, bool),
    EventFocusReset,
    EventBangla,
    EventPhonetic,
    NavFlush,
    ChordFlush(char),
}

fn compile_tokens(keys: &[String], physical_vk: bool) -> Vec<CompiledTok> {
    keys.iter()
        .map(|tok| {
            let body = tok
                .strip_prefix("IC1:")
                .or_else(|| tok.strip_prefix("IC2:"))
                .unwrap_or(tok.as_str());

            if let Some(ev) = body.strip_prefix("EVENT:") {
                return match ev {
                    "focusOut" | "reset" | "deactivate" => CompiledTok::EventFocusReset,
                    "mode_phonetic" => CompiledTok::EventPhonetic,
                    _ => CompiledTok::EventBangla,
                };
            }
            if body.starts_with("NAV:") || matches!(body, "<ENTER>" | "<TAB>") {
                return CompiledTok::NavFlush;
            }
            if let Some(ch_s) = body.strip_prefix("CHORD:") {
                return CompiledTok::ChordFlush(ch_s.chars().last().unwrap_or('a'));
            }
            match body {
                "<BS>" => CompiledTok::Key('\x08', false),
                "<ESC>" => CompiledTok::Key('\x1b', false),
                "<SPACE>" => CompiledTok::Key(' ', false),
                s => {
                    let c = s.chars().next().unwrap();
                    let shift = c.is_ascii_uppercase()
                        || matches!(
                            c,
                            '!' | '@' | '#' | '$' | '%' | '^' | '&' | '*' | '(' | ')' | '_' | '+'
                                | '{' | '}' | '|' | ':' | '"' | '~' | '<' | '>' | '?'
                        );
                    if !physical_vk {
                        CompiledTok::Key(c, shift)
                    } else {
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
                        CompiledTok::VkKey(base, shift)
                    }
                }
            }
        })
        .collect()
}

fn bench_core_suite(cases: &[Vec<CompiledTok>], preedit: bool, rounds: usize) -> (u128, usize) {
    let mut eng = if preedit {
        BornoEngine::new_preedit()
    } else {
        BornoEngine::new()
    };
    eng.set_mode(InputMode::BornoUnicode);

    // Warmup
    for _ in 0..50 {
        for seq in cases {
            eng.set_mode(InputMode::BornoUnicode);
            eng.reset_buffers();
            for &t in seq {
                match t {
                    CompiledTok::Key(c, s) | CompiledTok::VkKey(c, s) => {
                        black_box(eng.handle_key(c, s, false, false));
                    }
                    CompiledTok::EventFocusReset => eng.reset_buffers(),
                    CompiledTok::EventBangla => eng.set_mode(InputMode::BornoUnicode),
                    CompiledTok::EventPhonetic => eng.set_mode(InputMode::Phonetic),
                    CompiledTok::NavFlush => {
                        black_box(eng.flush());
                    }
                    CompiledTok::ChordFlush(c) => {
                        black_box(eng.flush());
                        black_box(eng.handle_key(c, false, true, false));
                    }
                }
            }
        }
    }

    let mut total_ops = 0usize;
    let start = Instant::now();
    for _ in 0..rounds {
        for seq in cases {
            eng.set_mode(InputMode::BornoUnicode);
            eng.reset_buffers();
            for &t in seq {
                total_ops += 1;
                match t {
                    CompiledTok::Key(c, s) | CompiledTok::VkKey(c, s) => {
                        match eng.handle_key(c, s, false, false) {
                            EngineAction::Preedit(p) | EngineAction::Commit(p) | EngineAction::Emit(p) => {
                                black_box(p);
                            }
                            EngineAction::CommitAndPreedit { commit, preedit } => {
                                black_box((commit, preedit));
                            }
                            EngineAction::Replace { backspaces, text } => {
                                black_box((backspaces, text));
                            }
                            other => {
                                black_box(other);
                            }
                        }
                    }
                    CompiledTok::EventFocusReset => eng.reset_buffers(),
                    CompiledTok::EventBangla => eng.set_mode(InputMode::BornoUnicode),
                    CompiledTok::EventPhonetic => eng.set_mode(InputMode::Phonetic),
                    CompiledTok::NavFlush => {
                        black_box(eng.flush());
                    }
                    CompiledTok::ChordFlush(c) => {
                        black_box(eng.flush());
                        black_box(eng.handle_key(c, false, true, false));
                    }
                }
            }
        }
    }
    (start.elapsed().as_nanos(), total_ops)
}

fn bench_ffi_suite(cases: &[Vec<CompiledTok>], rounds: usize) -> (u128, usize) {
    let eng = borno_engine_new();

    // Warmup
    for _ in 0..50 {
        for seq in cases {
            unsafe {
                borno_engine_set_mode(eng, 1);
                borno_engine_reset(eng);
            }
            for &t in seq {
                let act = unsafe {
                    match t {
                        CompiledTok::Key(c, s) | CompiledTok::VkKey(c, s) => {
                            borno_engine_handle_key(eng, c as u32, if s { 1 } else { 0 }, 0, 0)
                        }
                        CompiledTok::EventFocusReset => {
                            borno_engine_reset(eng);
                            continue;
                        }
                        CompiledTok::EventBangla => {
                            borno_engine_set_mode(eng, 1);
                            continue;
                        }
                        CompiledTok::EventPhonetic => {
                            borno_engine_set_mode(eng, 3);
                            continue;
                        }
                        CompiledTok::NavFlush => borno_engine_flush(eng),
                        CompiledTok::ChordFlush(c) => {
                            let f = borno_engine_flush(eng);
                            borno_action_free(f.text);
                            borno_action_free(f.preedit);
                            borno_engine_handle_key(eng, c as u32, 0, 1, 0)
                        }
                    }
                };
                black_box(act.kind);
                unsafe {
                    borno_action_free(act.text);
                    borno_action_free(act.preedit);
                }
            }
        }
    }

    let mut total_ops = 0usize;
    let start = Instant::now();
    for _ in 0..rounds {
        for seq in cases {
            unsafe {
                borno_engine_set_mode(eng, 1);
                borno_engine_reset(eng);
            }
            for &t in seq {
                total_ops += 1;
                let act = unsafe {
                    match t {
                        CompiledTok::Key(c, s) | CompiledTok::VkKey(c, s) => {
                            borno_engine_handle_key(eng, c as u32, if s { 1 } else { 0 }, 0, 0)
                        }
                        CompiledTok::EventFocusReset => {
                            borno_engine_reset(eng);
                            continue;
                        }
                        CompiledTok::EventBangla => {
                            borno_engine_set_mode(eng, 1);
                            continue;
                        }
                        CompiledTok::EventPhonetic => {
                            borno_engine_set_mode(eng, 3);
                            continue;
                        }
                        CompiledTok::NavFlush => borno_engine_flush(eng),
                        CompiledTok::ChordFlush(c) => {
                            let f = borno_engine_flush(eng);
                            borno_action_free(f.text);
                            borno_action_free(f.preedit);
                            borno_engine_handle_key(eng, c as u32, 0, 1, 0)
                        }
                    }
                };
                black_box((act.kind, act.backspaces));
                unsafe {
                    borno_action_free(act.text);
                    borno_action_free(act.preedit);
                }
            }
        }
    }
    let elapsed = start.elapsed().as_nanos();
    unsafe { borno_engine_free(eng) };
    (elapsed, total_ops)
}

fn bench_per_case_distribution(cases: &[Vec<CompiledTok>]) {
    let eng = borno_engine_new();
    let mut per_key_ns: Vec<f64> = Vec::with_capacity(cases.len());

    // Measure 200 iterations per case individually for p50/p95/p99/max
    for seq in cases {
        let mut key_count = 0usize;
        let start = Instant::now();
        for _ in 0..200 {
            unsafe {
                borno_engine_set_mode(eng, 1);
                borno_engine_reset(eng);
            }
            for &t in seq {
                key_count += 1;
                let act = unsafe {
                    match t {
                        CompiledTok::Key(c, s) | CompiledTok::VkKey(c, s) => {
                            borno_engine_handle_key(eng, c as u32, if s { 1 } else { 0 }, 0, 0)
                        }
                        CompiledTok::EventFocusReset => {
                            borno_engine_reset(eng);
                            continue;
                        }
                        CompiledTok::EventBangla => {
                            borno_engine_set_mode(eng, 1);
                            continue;
                        }
                        CompiledTok::EventPhonetic => {
                            borno_engine_set_mode(eng, 3);
                            continue;
                        }
                        CompiledTok::NavFlush => borno_engine_flush(eng),
                        CompiledTok::ChordFlush(c) => {
                            let f = borno_engine_flush(eng);
                            borno_action_free(f.text);
                            borno_action_free(f.preedit);
                            borno_engine_handle_key(eng, c as u32, 0, 1, 0)
                        }
                    }
                };
                black_box(act.kind);
                unsafe {
                    borno_action_free(act.text);
                    borno_action_free(act.preedit);
                }
            }
        }
        let elapsed = start.elapsed().as_nanos() as f64;
        per_key_ns.push(elapsed / (key_count.max(1) as f64));
    }
    unsafe { borno_engine_free(eng) };

    per_key_ns.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let n = per_key_ns.len();
    let p50 = per_key_ns[n / 2];
    let p95 = per_key_ns[(n * 95) / 100];
    let p99 = per_key_ns[(n * 99) / 100];
    let max = per_key_ns[n - 1];
    println!(
        "Fcitx5 FFI Per-Keystroke Case Distribution (300 cases x 200 runs): p50={:.1} ns | p95={:.1} ns | p99={:.1} ns | max={:.1} ns",
        p50, p95, p99, max
    );
}

fn main() {
    let suite: Suite = serde_json::from_str(SUITE_JSON).expect("valid suite");
    let preedit_cases: Vec<Vec<CompiledTok>> =
        suite.cases.iter().map(|c| compile_tokens(&c.keys, false)).collect();
    let vk_cases: Vec<Vec<CompiledTok>> =
        suite.cases.iter().map(|c| compile_tokens(&c.keys, true)).collect();

    let rounds = 1000usize;
    println!("=== BornoFree Bijoy 52 Release Benchmark ===");
    println!("Workload: 300 stratified cases ({} key/event steps per suite pass, {} rounds)",
        preedit_cases.iter().map(|c| c.len()).sum::<usize>(), rounds);

    let (ns_preedit, ops_preedit) = bench_core_suite(&preedit_cases, true, rounds);
    let (ns_direct, ops_direct) = bench_core_suite(&vk_cases, false, rounds);
    let (ns_ffi, ops_ffi) = bench_ffi_suite(&preedit_cases, rounds);

    let print_row = |label: &str, ns: u128, ops: usize, run_rounds: usize, unit: &str| {
        let secs = ns as f64 / 1e9;
        let ns_per_op = ns as f64 / ops as f64;
        let mkeys_per_sec = (ops as f64 / secs) / 1e6;
        let round_us = (ns as f64 / run_rounds as f64) / 1e3;
        println!(
            "{:<32} | {:7.1} ns/key | {:6.2} M keys/s | {:7.2} us / {}",
            label, ns_per_op, mkeys_per_sec, round_us, unit
        );
    };

    print_row("borno-core (Preedit FSM)", ns_preedit, ops_preedit, rounds, "300-case suite");
    print_row("borno-core (Direct VK Diff)", ns_direct, ops_direct, rounds, "300-case suite");
    print_row("borno-ffi  (C ABI + CString)", ns_ffi, ops_ffi, rounds, "300-case suite");

    // Tier-by-tier FFI breakdown
    println!("\n--- Tier-by-Tier Breakdown (borno-ffi Zero-BS C ABI, 1000 rounds) ---");
    for tier in 1..=5u8 {
        let tier_cases: Vec<Vec<CompiledTok>> = suite
            .cases
            .iter()
            .filter(|c| c.tier == tier)
            .map(|c| compile_tokens(&c.keys, false))
            .collect();
        let (ns_t, ops_t) = bench_ffi_suite(&tier_cases, rounds);
        let label = format!("Tier {} ({} cases)", tier, tier_cases.len());
        print_row(&label, ns_t, ops_t, rounds, "tier pass");
    }

    // Lifecycle & complex word benchmarks
    println!();
    bench_per_case_distribution(&preedit_cases);

    // Hard conjunct stress word: সর্বশ্রেষ্ঠ (9 keys + space)
    let hard_word: Vec<CompiledTok> = compile_tokens(
        &["n", "h", "A", "c", "M", "z", "N", "g", "T", " "]
            .into_iter()
            .map(String::from)
            .collect::<Vec<_>>(),
        false,
    );
    let hard_seq = vec![hard_word];
    let hard_rounds = 50_000usize;
    let (ns_hard, ops_hard) = bench_ffi_suite(&hard_seq, hard_rounds);
    print_row("Hard word 'সর্বশ্রেষ্ঠ ' (FFI)", ns_hard, ops_hard, hard_rounds, "word");

    // Context lifecycle create/reset/free
    let start_lc = Instant::now();
    for _ in 0..50_000 {
        let e = borno_engine_new();
        unsafe {
            borno_engine_set_mode(e, 1);
            borno_engine_reset(e);
            borno_engine_free(e);
        }
        black_box(e);
    }
    let lc_ns = start_lc.elapsed().as_nanos() as f64 / 50_000.0;
    println!("Engine lifecycle (new + set_mode + reset + free): {:.1} ns/op", lc_ns);
}
