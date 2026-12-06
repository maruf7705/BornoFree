#include "borno_ffi.h"

#include <cctype>
#include <string>

#include <fcitx/addonfactory.h>
#include <fcitx/addonmanager.h>
#include <fcitx/instance.h>
#include <fcitx/inputcontext.h>
#include <fcitx/inputcontextproperty.h>
#include <fcitx/inputmethodengine.h>
#include <fcitx/inputpanel.h>
#include <fcitx/text.h>
#include <fcitx-utils/keysym.h>

namespace {

class BornoState final : public fcitx::InputContextProperty {
public:
    BornoState() : engine_(borno_engine_new()) {}

    ~BornoState() override { borno_engine_free(engine_); }

    void reset() { borno_engine_reset(engine_); }

    BornoEngine *engine() const { return engine_; }

private:
    BornoEngine *engine_;
};

bool isFlushBeforePassthroughKey(const fcitx::KeyEvent &event) {
    const auto sym = event.key().sym();
    if (sym == FcitxKey_Return || sym == FcitxKey_KP_Enter ||
        sym == FcitxKey_Tab || sym == FcitxKey_KP_Tab ||
        sym == FcitxKey_ISO_Left_Tab ||
        sym == FcitxKey_Left || sym == FcitxKey_Right ||
        sym == FcitxKey_Up || sym == FcitxKey_Down ||
        sym == FcitxKey_Home || sym == FcitxKey_End ||
        sym == FcitxKey_Page_Up || sym == FcitxKey_Page_Down ||
        sym == FcitxKey_Delete || sym == FcitxKey_Insert) {
        return true;
    }

    const auto states = event.rawKey().states();
    return states.test(fcitx::KeyState::Ctrl) ||
           states.test(fcitx::KeyState::Alt) ||
           states.test(fcitx::KeyState::Super);
}

bool normalizeKey(const fcitx::KeyEvent &event, uint32_t *key) {
    const auto sym = event.key().sym();
    if (sym == FcitxKey_BackSpace) {
        *key = '\b';
        return true;
    }
    if (sym == FcitxKey_Escape) {
        *key = '\x1b';
        return true;
    }

    const auto text = fcitx::Key::keySymToUTF8(sym);
    if (text.size() == 1 && static_cast<unsigned char>(text[0]) <= 0x7f) {
        *key = static_cast<uint32_t>(static_cast<unsigned char>(text[0]));
        return true;
    }

    const auto rawText = fcitx::Key::keySymToUTF8(event.rawKey().sym());
    if (rawText.size() == 1 && static_cast<unsigned char>(rawText[0]) <= 0x7f) {
        *key = static_cast<uint32_t>(static_cast<unsigned char>(rawText[0]));
        return true;
    }

    return false;
}

void eraseBeforeCursor(fcitx::InputContext *inputContext, size_t count) {
    if (count == 0) {
        return;
    }

    if (inputContext->capabilityFlags().test(fcitx::CapabilityFlag::SurroundingText) &&
        inputContext->surroundingText().isValid()) {
        inputContext->deleteSurroundingText(-static_cast<int>(count), count);
        return;
    }

    // Fallback for clients without valid surrounding text: send press + release
    for (size_t i = 0; i < count; ++i) {
        inputContext->forwardKey(fcitx::Key(FcitxKey_BackSpace), false);
        inputContext->forwardKey(fcitx::Key(FcitxKey_BackSpace), true);
    }
}

void updatePreedit(fcitx::InputContext *inputContext, const std::string &text) {
    auto &panel = inputContext->inputPanel();
    panel.reset();

    if (!text.empty()) {
        fcitx::Text preeditText(text, fcitx::TextFormatFlag::Underline);
        preeditText.setCursor(static_cast<int>(text.size()));
        if (inputContext->capabilityFlags().test(fcitx::CapabilityFlag::Preedit)) {
            panel.setClientPreedit(preeditText);
        } else {
            panel.setPreedit(preeditText);
        }
    }

    inputContext->updatePreedit();
    inputContext->updateUserInterface(fcitx::UserInterfaceComponent::InputPanel);
}

void syncMode(const fcitx::InputMethodEntry &entry, BornoState *state) {
    if (entry.uniqueName() == "borno-phonetic") {
        borno_engine_set_mode(state->engine(), 3);
    } else {
        borno_engine_set_mode(state->engine(), 1);
    }
}

void flushPreedit(fcitx::InputContext *inputContext, BornoState *state) {
    const auto action = borno_engine_flush(state->engine());
    std::string text = action.text == nullptr ? "" : action.text;
    borno_action_free(action.text);
    borno_action_free(action.preedit);

    if (action.kind == BORNO_ACTION_COMMIT) {
        updatePreedit(inputContext, "");
        if (!text.empty()) {
            inputContext->commitString(text);
        }
    }
}

class BornoFcitxEngine final : public fcitx::InputMethodEngineV2 {
public:
    explicit BornoFcitxEngine(fcitx::Instance *instance) : instance_(instance) {
        if (instance_) {
            instance_->inputContextManager().registerProperty("bornoState", &stateFactory_);
        }
    }

    ~BornoFcitxEngine() override = default;

    void activate(const fcitx::InputMethodEntry &entry, fcitx::InputContextEvent &event) override {
        auto *inputContext = event.inputContext();
        updatePreedit(inputContext, "");
        auto *state = inputContext->propertyFor(&stateFactory_);
        state->reset();
        syncMode(entry, state);
    }

    void deactivate(const fcitx::InputMethodEntry &, fcitx::InputContextEvent &event) override {
        auto *inputContext = event.inputContext();
        updatePreedit(inputContext, "");
        inputContext->propertyFor(&stateFactory_)->reset();
    }

    void keyEvent(const fcitx::InputMethodEntry &entry, fcitx::KeyEvent &event) override {
        if (event.isRelease() || event.key().isModifier()) {
            return;
        }

        auto *inputContext = event.inputContext();
        auto *state = inputContext->propertyFor(&stateFactory_);
        syncMode(entry, state);

        // Flush active preedit cleanly before forwarding Return, Tab, navigation, or shortcuts.
        if (isFlushBeforePassthroughKey(event)) {
            flushPreedit(inputContext, state);
            return;
        }

        uint32_t key = 0;
        if (!normalizeKey(event, &key)) {
            flushPreedit(inputContext, state);
            return;
        }

        const auto states = event.rawKey().states();
        const auto shift = states.test(fcitx::KeyState::Shift) ? 1 : 0;
        const auto action = borno_engine_handle_key(state->engine(), key, shift, 0, 0);

        std::string text = action.text == nullptr ? "" : action.text;
        std::string preedit = action.preedit == nullptr ? "" : action.preedit;
        borno_action_free(action.text);
        borno_action_free(action.preedit);

        if (action.kind == BORNO_ACTION_PASSTHROUGH ||
            action.kind == BORNO_ACTION_MODE_SWITCH) {
            return;
        }

        if (action.kind == BORNO_ACTION_PREEDIT) {
            updatePreedit(inputContext, text);
            event.accept();
            return;
        }

        if (action.kind == BORNO_ACTION_COMMIT) {
            updatePreedit(inputContext, "");
            if (!text.empty()) {
                inputContext->commitString(text);
            }
            event.accept();
            return;
        }

        if (action.kind == BORNO_ACTION_COMMIT_AND_PREEDIT) {
            updatePreedit(inputContext, "");
            if (!text.empty()) {
                inputContext->commitString(text);
            }
            if (!preedit.empty()) {
                updatePreedit(inputContext, preedit);
            }
            event.accept();
            return;
        }

        if (action.kind == BORNO_ACTION_RESET) {
            updatePreedit(inputContext, "");
            event.accept();
            return;
        }

        if (action.kind == BORNO_ACTION_REPLACE) {
            eraseBeforeCursor(inputContext, action.backspaces);
        }
        if (!text.empty()) {
            inputContext->commitString(text);
        }
        event.accept();
    }

    void reset(const fcitx::InputMethodEntry &, fcitx::InputContextEvent &event) override {
        auto *inputContext = event.inputContext();
        updatePreedit(inputContext, "");
        inputContext->propertyFor(&stateFactory_)->reset();
    }

private:
    fcitx::Instance *instance_{nullptr};
    fcitx::FactoryFor<BornoState> stateFactory_{[](fcitx::InputContext &) { return new BornoState(); }};
};

class BornoFcitxFactory final : public fcitx::AddonFactory {
public:
    fcitx::AddonInstance *create(fcitx::AddonManager *manager) override {
        return new BornoFcitxEngine(manager ? manager->instance() : nullptr);
    }
};

} // namespace

FCITX_ADDON_FACTORY(BornoFcitxFactory)
