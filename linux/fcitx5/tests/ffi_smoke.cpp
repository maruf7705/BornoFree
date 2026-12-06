#include "borno_ffi.h"

#include <cassert>
#include <cstring>
#include <string>
#include <utility>

namespace {

std::pair<std::string, std::string> take(BornoAction action) {
    std::string text = action.text == nullptr ? "" : action.text;
    std::string preedit = action.preedit == nullptr ? "" : action.preedit;
    borno_action_free(action.text);
    borno_action_free(action.preedit);
    return {text, preedit};
}

} // namespace

int main() {
    auto *first = borno_engine_new();
    auto *second = borno_engine_new();
    assert(first != nullptr && second != nullptr);

    // 1. Multi-IC isolation in Zero-Backspace Preedit Bijoy 52 mode.
    auto pending = borno_engine_handle_key(first, 'd', 0, 0, 0);
    assert(pending.kind == BORNO_ACTION_PREEDIT);
    assert(pending.backspaces == 0);
    assert(take(pending).first == "ি");

    auto firstCluster = borno_engine_handle_key(first, 'j', 0, 0, 0);
    assert(firstCluster.kind == BORNO_ACTION_PREEDIT);
    assert(firstCluster.backspaces == 0);
    assert(take(firstCluster).first == "কি");

    auto secondCluster = borno_engine_handle_key(second, 'j', 0, 0, 0);
    assert(secondCluster.kind == BORNO_ACTION_PREEDIT);
    assert(take(secondCluster).first == "ক");

    // Conjunct on first IC still leaves second IC untouched.
    assert(borno_engine_handle_key(first, 'g', 0, 0, 0).kind == BORNO_ACTION_PREEDIT);
    auto kti = borno_engine_handle_key(first, 'k', 0, 0, 0);
    assert(kti.kind == BORNO_ACTION_PREEDIT);
    assert(kti.backspaces == 0);
    assert(take(kti).first == "ক্তি");

    auto flushed = borno_engine_flush(first);
    assert(flushed.kind == BORNO_ACTION_COMMIT);
    assert(take(flushed).first == "ক্তি");

    // 2. XKB shifted symbol normalization ('&' -> chandrabindu) and split kar
    borno_engine_reset(second);
    assert(take(borno_engine_handle_key(second, 'c', 0, 0, 0)).first == "ে");
    assert(take(borno_engine_handle_key(second, 'r', 0, 0, 0)).first == "পে");
    assert(take(borno_engine_handle_key(second, '&', 1, 0, 0)).first == "পেঁ");
    assert(take(borno_engine_handle_key(second, 'f', 0, 0, 0)).first == "পোঁ");

    // 3. Explicit halant + ZWNJ and ra-japhala ZWJ
    borno_engine_reset(second);
    borno_engine_handle_key(second, 'v', 0, 0, 0);
    auto rya = borno_engine_handle_key(second, 'Z', 1, 0, 0);
    assert(rya.kind == BORNO_ACTION_PREEDIT);
    assert(take(rya).first == "র\u{200D}্য");

    auto modifier = borno_engine_handle_key(second, 'v', 0, 1, 1);
    assert(modifier.kind == BORNO_ACTION_PASSTHROUGH);

    // 4. Test Avro Phonetic composition via C ABI
    borno_engine_set_mode(first, 3); // 3 = Phonetic

    auto p1 = borno_engine_handle_key(first, 'a', 0, 0, 0);
    assert(p1.kind == BORNO_ACTION_PREEDIT);
    assert(take(p1).first == "আ");

    auto p2 = borno_engine_handle_key(first, 'm', 0, 0, 0);
    assert(p2.kind == BORNO_ACTION_PREEDIT);
    assert(take(p2).first == "আম");

    auto p3 = borno_engine_handle_key(first, 'i', 0, 0, 0);
    assert(p3.kind == BORNO_ACTION_PREEDIT);
    assert(take(p3).first == "আমি");

    auto pBack = borno_engine_handle_key(first, '\b', 0, 0, 0);
    assert(pBack.kind == BORNO_ACTION_PREEDIT);
    assert(take(pBack).first == "আম");

    auto pRestore = borno_engine_handle_key(first, 'i', 0, 0, 0);
    assert(pRestore.kind == BORNO_ACTION_PREEDIT);
    assert(take(pRestore).first == "আমি");

    auto pSpace = borno_engine_handle_key(first, ' ', 0, 0, 0);
    assert(pSpace.kind == BORNO_ACTION_COMMIT);
    assert(take(pSpace).first == "আমি ");

    auto pCancel1 = borno_engine_handle_key(first, 'k', 0, 0, 0);
    assert(pCancel1.kind == BORNO_ACTION_PREEDIT);
    assert(take(pCancel1).first == "ক");

    auto pCancel2 = borno_engine_handle_key(first, '\x1b', 0, 0, 0);
    assert(pCancel2.kind == BORNO_ACTION_RESET);

    borno_engine_free(first);
    borno_engine_free(second);
    return 0;
}
