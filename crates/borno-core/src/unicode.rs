//! Standard Bijoy 52 Unicode keyboard layout (`03 Unicode.xml`).

use crate::layout::{InputMode, KeyboardLayout};

/// Creates the canonical Bijoy 52 Unicode layout (Ctrl+Alt+V).
///
/// Key mappings match `BijoyBayanno/Layouts/03 Unicode.xml` 1:1.
/// Conjunct/reordering rules are documented in the layout and executed
/// deterministically by the syllable preedit FSM (`crate::syllable`).
pub fn create_borno_unicode_layout() -> KeyboardLayout {
    let mut layout = KeyboardLayout::new("Borno Unicode", InputMode::BornoUnicode)
        .with_hotkey(true, true, false, 'V');

    // Space & punctuation / digit row (41 keys from 03 Unicode.xml)
    layout.add_key(' ', " ", " ");
    layout.add_key('0', "০", ")");
    layout.add_key('1', "১", "!");
    layout.add_key('2', "২", "\u{09E5}"); // ৥
    layout.add_key('3', "৩", "#");
    layout.add_key('4', "৪", "৳");
    layout.add_key('5', "৫", "%");
    layout.add_key('6', "৬", "\u{09B3}"); // ঳
    layout.add_key('7', "৭", "ঁ");
    layout.add_key('8', "৮", "*");
    layout.add_key('9', "৯", "(");

    layout.add_key('-', "-", "\u{00D1}"); // Ñ
    layout.add_key('\'', "\u{2019}", "\u{201D}"); // ’, ”
    layout.add_key('`', "\u{2018}", "\u{201C}");  // ‘, “
    layout.add_key('\\', "ৎ", "ঃ");

    // Top Row (QWERTY)
    layout.add_key('q', "ঙ", "ং");
    layout.add_key('w', "য", "য়");
    layout.add_key('e', "ড", "ঢ");
    layout.add_key('r', "প", "ফ");
    layout.add_key('t', "ট", "ঠ");
    layout.add_key('y', "চ", "ছ");
    layout.add_key('u', "জ", "ঝ");
    layout.add_key('i', "হ", "ঞ");
    layout.add_key('o', "গ", "ঘ");
    layout.add_key('p', "ড়", "ঢ়");

    // Home Row (ASDFGHJKL)
    layout.add_key('a', "ৃ", "র্"); // Shift_Option: MoveL
    layout.add_key('s', "ু", "ূ");
    layout.add_key('d', "ি", "ী");   // Normal_Option: Delay
    layout.add_key('f', "া", "অ");
    layout.add_key('g', "্", "।");   // Normal_Option: DeInc2, Shift: U+0964 Dari
    layout.add_key('h', "ব", "ভ");
    layout.add_key('j', "ক", "খ");
    layout.add_key('k', "ত", "থ");
    layout.add_key('l', "দ", "ধ");

    // Bottom Row (ZXCVBNM)
    layout.add_key('z', "্র", "্য"); // DeInc1
    layout.add_key('x', "ও", "ৗ");   // Shift: U+09D7 Au Length Mark
    layout.add_key('c', "ে", "ৈ");   // Delay
    layout.add_key('v', "র", "ল");   // Normal_Option: Xtra
    layout.add_key('b', "ন", "ণ");
    layout.add_key('n', "স", "ষ");
    layout.add_key('m', "ম", "শ");

    // Canonical <Juk> reference rules (executed by crate::syllable)
    layout.add_conjunct("্ি", "ই");
    layout.add_conjunct("্ী", "ঈ");
    layout.add_conjunct("্ু", "উ");
    layout.add_conjunct("্ূ", "ঊ");
    layout.add_conjunct("্ৃ", "ঋ");
    layout.add_conjunct("্ে", "এ");
    layout.add_conjunct("্ৈ", "ঐ");
    layout.add_conjunct("্ৗ", "ঔ");
    layout.add_conjunct("্া", "আ");
    layout.add_conjunct("অা", "আ");

    layout.add_conjunct("ো", "ো");
    layout.add_conjunct("ৌ", "ৌ");
    layout.add_conjunct("েৌ", "ৌ");
    layout.add_conjunct("েো", " ো");
    layout.add_conjunct("েঁা", "োঁ");
    layout.add_conjunct("েঁৗ", "ৌঁ");

    layout.add_conjunct("ঁা", "াঁ");
    layout.add_conjunct("ঁু", "ুঁ");
    layout.add_conjunct("ঁূ", "ূঁ");
    layout.add_conjunct("ঁৃ", "ৃঁ");

    // Canonical Unicode 5.0+ ZWJ for র‍্য and ZWNJ for explicit hasanta
    layout.add_conjunct("র\u{200C}্য", "র\u{200D}্য");
    layout.add_conjunct("র\u{200C}্যে", "র\u{200D}্যে");
    layout.add_conjunct("র\u{200C}্যৈ", "র\u{200D}্যৈ");
    layout.add_conjunct("্্", "্\u{200C}");

    // Kar + Phola inversions
    layout.add_conjunct("ু্র", "্রু");
    layout.add_conjunct("ু্য", "্যু");
    layout.add_conjunct("ূ্র", "্রূ");
    layout.add_conjunct("ূ্য", "্যূ");
    layout.add_conjunct("ৃ্র", "্রৃ");
    layout.add_conjunct("ৃ্য", "্যৃ");

    // Smart quotes & standalone post-kar after space
    layout.add_conjunct(" ু", " \u{200D}ু");
    layout.add_conjunct(" ূ", " \u{200D}ূ");
    layout.add_conjunct(" ৃ", " \u{200D}ৃ");
    layout.add_conjunct(" ”", " “");
    layout.add_conjunct(" ’", " ‘");

    layout
}
