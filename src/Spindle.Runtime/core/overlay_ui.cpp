#include "overlay_ui.hpp"

#include "overlay_i18n.hpp"
#include "spindle_json.hpp"
#include "spindle_util.hpp"
#include "uid_hide.hpp"

#include <spindle/spindle.h>

#include <MinHook.h>

#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>
#include <windowsx.h>
#include <d3d11.h>
#include <dxgi1_2.h>
#include <d3dcompiler.h>
#include <gdiplus.h>
#include <wrl/client.h>

#include <algorithm>
#include <array>
#include <atomic>
#include <chrono>
#include <cmath>
#include <cstdarg>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <deque>
#include <filesystem>
#include <map>
#include <memory>
#include <mutex>
#include <string>
#include <string_view>
#include <utility>
#include <vector>

using Microsoft::WRL::ComPtr;
using namespace Gdiplus;

namespace spindle::overlay {
namespace {

// ---------------------------------------------------------------------------
// Constants and layout (design units; 1080p => 1.0 scale)
// ---------------------------------------------------------------------------

constexpr float kDesignW = 1120.0f;
constexpr float kDesignH = 720.0f;
constexpr float kHeaderH = 84.0f;
constexpr float kSidebarW = 284.0f;
constexpr float kFooterH = 44.0f;
constexpr float kFooterY = kDesignH - kFooterH;  // 676
constexpr float kContentX = 312.0f;
constexpr float kRowW = 780.0f;
constexpr float kRowRight = kContentX + kRowW;  // 1092
constexpr float kRowY0 = 190.0f;
constexpr float kRowH = 62.0f;
constexpr float kRowGap = 8.0f;
constexpr float kRowPadL = 16.0f;
constexpr float kRowPadR = 14.0f;
constexpr float kTabX = 20.0f;
constexpr float kTabW = 244.0f;
constexpr float kTabY0 = 132.0f;
constexpr float kTabH = 62.0f;
constexpr float kTabGap = 8.0f;
constexpr float kTabOutset = 6.0f;
constexpr float kSliderW = 222.0f;
constexpr float kValueW = 86.0f;
constexpr float kControlH = 30.0f;
constexpr float kSliderGap = 9.0f;
constexpr float kSliderX0 = kRowRight - kRowPadR - kValueW - kSliderGap - kSliderW;  // 761
constexpr UINT kDefaultToggleVk = VK_PAUSE;
constexpr int kDefaultUiScalePercent = 85;
constexpr int kMinUiScalePercent = 65;
constexpr int kMaxUiScalePercent = 100;
constexpr uint64_t kToastMs = 2600;
constexpr uint64_t kRightToastMs = 2600;
constexpr uint64_t kRightToastEnterMs = 220;
constexpr uint64_t kRightToastExitMs = 180;
constexpr uint64_t kRightToastReflowMs = 220;
constexpr uint64_t kBindIndicatorMs = 5200;
constexpr float kRightToastW = 318.0f;
constexpr float kRightToastH = 60.0f;
constexpr float kRightToastGap = 8.0f;
constexpr float kRightToastRightMargin = 28.0f;
constexpr float kRightToastBottomMargin = 28.0f;
constexpr float kRightToastSlideIn = 36.0f;
constexpr float kRightToastSlideOut = 40.0f;
constexpr int kRightToastMaxVisible = 4;
constexpr float kRightToastStackH =
    static_cast<float>(kRightToastMaxVisible) * kRightToastH +
    static_cast<float>(kRightToastMaxVisible - 1) * kRightToastGap;
constexpr UINT kFallbackModifierVk = VK_CONTROL;
constexpr UINT kFallbackKeyVk = VK_HOME;

// Dark utility design tokens (dark_gaming_ui_style_guide.md).
constexpr uint32_t kColCanvas = 0x0B090B;
constexpr uint32_t kColPanel = 0x0E0C0E;
constexpr uint32_t kColElevated = 0x141114;
constexpr uint32_t kColHover = 0x19161A;
constexpr uint32_t kColHeaderFooter = 0x0A090A;
constexpr uint32_t kColDivider = 0x292329;
constexpr uint32_t kColAccent = 0x006466;
constexpr uint32_t kColGlow = 0x07C2C5;
constexpr uint32_t kColSuccess = 0x058669;
constexpr uint32_t kColMagenta = 0xED52CB;
constexpr uint32_t kColLavender = 0x9A75AF;
constexpr uint32_t kColPink = 0xFA2A67;
constexpr uint32_t kColText = 0xFFFFFF;
constexpr uint32_t kColNeutral = 0xD1D1D1;
constexpr uint32_t kColSecondary = 0x7A7580;
constexpr uint32_t kColWarn = 0xFF6B00;
constexpr uint32_t kColWarnDark = 0x6B3500;
constexpr uint32_t kColErrorDark = 0x6E1230;

// The software cursor is drawn in design units just like the panel, so it
// shrinks with the loader UI scale. 22 design px matches the visual size of
// Genshin's built-in pointer (44 physical px at 4K / 100%).
constexpr int kCursorTextureSize = 64;
constexpr float kCursorDesignSize = 22.0f;
constexpr float kCursorHotspotTexels = 4.0f;

constexpr const char* kUiSchemaFile = "spindle.ui.json";
constexpr const wchar_t* kLoaderConfigFile = L"loader_ui.txt";

// ---------------------------------------------------------------------------
// Runtime host and shared state
// ---------------------------------------------------------------------------

Host g_host;
bool g_initialized = false;
std::mutex g_mutex;
std::atomic<bool> g_visible_flag{false};
std::atomic<HWND> g_hwnd{nullptr};
std::atomic<WNDPROC> g_prev_wndproc{nullptr};
bool g_wndproc_installed = false;

bool g_gdiplus_ready = false;
ULONG_PTR g_gdiplus_token = 0;

enum class FieldType { Int, Float, Bool, Key, String, Language };

struct UiField {
    std::string key;
    std::string label;
    std::string hint;
    std::string unit;
    FieldType type = FieldType::Int;
    double min = 0.0;
    double max = 100.0;
    double step = 1.0;
    double def = 0.0;
    double value = 0.0;
    bool bool_default = false;
    bool bool_value = false;
    std::string key_default = "PAUSE";
    std::string key_name = "PAUSE";
    std::string string_default;
    std::string string_value;
    // Key fields may opt into Toggle/Hold trigger modes with "holdMode": true.
    // The mode is persisted as "<field.key>_mode=TOGGLE|HOLD" in the page config.
    bool supports_hold = false;
    bool hold_mode = false;
};

struct UiPage {
    std::string mod_id;
    std::string title;
    std::string description;
    std::string config_file;
    std::wstring config_path;
    bool is_loader = false;
    int order = 100;
    bool scrollable = false;
    std::vector<UiField> fields;
};

enum class ToastSeverity { Info, Warn, Error };

struct RightToastState {
    uint64_t id = 0;
    std::wstring title;
    std::wstring message;
    std::wstring keycap;
    ToastSeverity severity = ToastSeverity::Info;
    uint64_t start_ms = 0;
    uint64_t until_ms = 0;
    uint64_t duration_ms = kRightToastMs;
    uint32_t count = 1;
    uint64_t born_ms = 0;
    // Current vertical position (texture design px) animates toward y_to.
    float y_from = 0.0f;
    float y_to = 0.0f;
    uint64_t move_start_ms = 0;
};

struct ExitingToastState {
    RightToastState toast;
    float y = 0.0f;
    float progress = 1.0f;
    uint64_t exit_start_ms = 0;
};

enum class InputType { MouseMove, MouseDown, MouseDownRight, MouseUp, Wheel, KeyDown, Char };

struct InputEvent {
    InputType type = InputType::MouseMove;
    float x = 0.0f;
    float y = 0.0f;
    int data = 0;
    bool shift = false;
};

struct UiState {
    std::vector<UiPage> pages;
    int active_page = 0;
    int drag_page = -1;
    int drag_field = -1;
    int capture_page = -1;
    int capture_field = -1;
    int edit_page = -1;
    int edit_field = -1;
    std::string edit_text;
    bool edit_replace = false;
    float mouse_x = 0.0f;
    float mouse_y = 0.0f;
    bool mouse_down = false;
    std::deque<InputEvent> events;
    float scroll_y = 0.0f;
    std::string toast;
    uint64_t toast_until_ms = 0;
    bool toast_was_active = false;
    // Multi-toast stack: oldest first (top) .. newest last (bottom).
    std::vector<RightToastState> toasts;
    std::vector<ExitingToastState> exiting_toasts;
    uint64_t next_toast_id = 1;
    int loaded_mod_count = 0;
};

UiState g_ui;
bool g_dirty = true;
UINT g_toggle_vk = kDefaultToggleVk;
int g_ui_scale_percent = kDefaultUiScalePercent;
bool g_hide_uid = false;
std::string g_language_setting = "auto";
i18n::Lang g_active_lang = i18n::Lang::ZhCn;
std::wstring g_cjk_family = L"Microsoft YaHei UI";
bool g_toggle_down = false;
bool g_fallback_down = false;
std::atomic<uint64_t> g_bind_indicator_until_ms{0};
std::atomic<uint64_t> g_right_toast_until_ms{0};
std::atomic<bool> g_hidden_gfx_in_use{false};
bool g_bind_indicator_logged = false;
int g_present_fps = 0;
int g_game_target_fps = -1;
uint64_t g_game_target_poll_ms = 0;
int g_loaded_mod_count = 0;

// Cursor state
bool g_clip_saved = false;
RECT g_saved_clip{};

// ---------------------------------------------------------------------------
// Small utilities
// ---------------------------------------------------------------------------

void Log(int32_t level, const char* format, ...) {
    if (g_host.log == nullptr) return;
    char message[640];
    va_list args;
    va_start(args, format);
    _vsnprintf_s(message, sizeof(message), _TRUNCATE, format, args);
    va_end(args);
    g_host.log(level, message);
}

uint64_t NowMs() {
    using namespace std::chrono;
    return static_cast<uint64_t>(duration_cast<milliseconds>(steady_clock::now().time_since_epoch()).count());
}

std::string Trim(std::string_view text) {
    size_t begin = 0;
    while (begin < text.size() && (text[begin] == ' ' || text[begin] == '\t' || text[begin] == '\r' || text[begin] == '\n')) ++begin;
    size_t end = text.size();
    while (end > begin && (text[end - 1] == ' ' || text[end - 1] == '\t' || text[end - 1] == '\r' || text[end - 1] == '\n')) --end;
    return std::string(text.substr(begin, end - begin));
}

bool FileExistsW(const std::wstring& path) {
    const DWORD attrs = GetFileAttributesW(path.c_str());
    return attrs != INVALID_FILE_ATTRIBUTES && (attrs & FILE_ATTRIBUTE_DIRECTORY) == 0;
}

std::wstring JoinPathW(const std::wstring& a, const std::wstring& b) {
    return util::JoinPath(a, b);
}

bool ParseBoolText(std::string_view value, bool fallback) {
    std::string v = Trim(value);
    if (_stricmp(v.c_str(), "1") == 0 || _stricmp(v.c_str(), "true") == 0 ||
        _stricmp(v.c_str(), "yes") == 0 || _stricmp(v.c_str(), "on") == 0) return true;
    if (_stricmp(v.c_str(), "0") == 0 || _stricmp(v.c_str(), "false") == 0 ||
        _stricmp(v.c_str(), "no") == 0 || _stricmp(v.c_str(), "off") == 0) return false;
    return fallback;
}

struct NamedKey {
    const char* name;
    UINT vk;
};

const NamedKey kNamedKeys[] = {
    {"BACKSPACE", VK_BACK}, {"TAB", VK_TAB}, {"CAPSLOCK", VK_CAPITAL}, {"PAUSE", VK_PAUSE},
    {"PAGEUP", VK_PRIOR}, {"PAGEDOWN", VK_NEXT}, {"END", VK_END}, {"HOME", VK_HOME},
    {"DELETE", VK_DELETE}, {"INSERT", VK_INSERT}, {"SCROLLLOCK", VK_SCROLL},
};

std::string KeyNameFromVk(UINT vk) {
    if (vk >= VK_F1 && vk <= VK_F12) return "F" + std::to_string(vk - VK_F1 + 1);
    for (const NamedKey& key : kNamedKeys) {
        if (key.vk == vk) return key.name;
    }
    if ((vk >= 'A' && vk <= 'Z') || (vk >= '0' && vk <= '9')) return std::string(1, static_cast<char>(vk));
    char buffer[16];
    std::snprintf(buffer, sizeof(buffer), "0x%02X", vk & 0xFFu);
    return buffer;
}

UINT ParseKeyName(std::string_view value) {
    std::string v = Trim(value);
    if (v.empty()) return 0;
    if ((v[0] == 'F' || v[0] == 'f') && v.size() >= 2 && v.size() <= 3) {
        char* end = nullptr;
        const long number = std::strtol(v.c_str() + 1, &end, 10);
        if (end != v.c_str() + 1 && *end == '\0' && number >= 1 && number <= 12) {
            return static_cast<UINT>(VK_F1 + number - 1);
        }
    }
    for (const NamedKey& key : kNamedKeys) {
        if (_stricmp(v.c_str(), key.name) == 0) return key.vk;
    }
    if (v.size() >= 2 && v[0] == '0' && (v[1] == 'x' || v[1] == 'X')) {
        char* end = nullptr;
        const unsigned long vk = std::strtoul(v.c_str() + 2, &end, 16);
        if (end != v.c_str() + 2 && *end == '\0' && vk > 0 && vk <= 0xFE) return static_cast<UINT>(vk);
        return 0;
    }
    if (v.size() == 1) {
        const char c = v[0];
        if (c >= 'a' && c <= 'z') return static_cast<UINT>(c - 'a' + 'A');
        if (c >= 'A' && c <= 'Z') return static_cast<UINT>(c);
        if (c >= '0' && c <= '9') return static_cast<UINT>(c);
    }
    return 0;
}

bool IsForegroundGameWindow() {
    const HWND foreground = GetForegroundWindow();
    if (foreground == nullptr) return false;
    DWORD pid = 0;
    GetWindowThreadProcessId(foreground, &pid);
    return pid == GetCurrentProcessId();
}

bool IsKeyDown(UINT vk) {
    return vk != 0 && (GetAsyncKeyState(static_cast<int>(vk)) & 0x8000) != 0;
}

void EnsureCursorFree() {
    // The game locks/hides the system cursor in gameplay, so the overlay draws
    // its own cursor. Only the clip rectangle needs to be released here.
    ClipCursor(nullptr);
}

// ---------------------------------------------------------------------------
// Config / schema handling
// ---------------------------------------------------------------------------

std::wstring LoaderConfigPath() {
    if (g_host.config_dir.empty()) return std::wstring();
    return JoinPathW(g_host.config_dir, kLoaderConfigFile);
}

bool ParseConfigValues(const std::wstring& path, std::map<std::string, std::string>& out) {
    out.clear();
    std::string text;
    if (!FileExistsW(path) || !util::ReadTextFile(path, text, 1024 * 1024)) return false;
    size_t pos = 0;
    while (pos <= text.size()) {
        size_t end = text.find('\n', pos);
        if (end == std::string::npos) end = text.size();
        std::string line = text.substr(pos, end - pos);
        pos = end + 1;
        std::string trimmed = Trim(line);
        if (trimmed.empty() || trimmed[0] == '#' || trimmed[0] == ';') {
            if (end == text.size()) break;
            continue;
        }
        const size_t eq = trimmed.find('=');
        if (eq != std::string::npos) {
            std::string key = Trim(trimmed.substr(0, eq));
            std::string value = trimmed.substr(eq + 1);
            const size_t hash = value.find('#');
            if (hash != std::string::npos) value.resize(hash);
            value = Trim(value);
            if (!key.empty()) out[key] = value;
        }
        if (end == text.size()) break;
    }
    return true;
}

void LoadLoaderConfig() {
    UINT vk = kDefaultToggleVk;
    bool found = false;
    int scale_percent = kDefaultUiScalePercent;
    bool scale_found = false;
    bool hide_uid = false;
    bool hide_uid_found = false;
    std::string language_setting = "auto";
    bool lang_found = false;
    std::map<std::string, std::string> values;
    const std::wstring path = LoaderConfigPath();
    if (!path.empty() && ParseConfigValues(path, values)) {
        auto it = values.find("toggle");
        if (it != values.end()) {
            const UINT parsed = ParseKeyName(it->second);
            if (parsed != 0) {
                vk = parsed;
                found = true;
            }
        }
        auto scale_it = values.find("scale");
        if (scale_it != values.end()) {
            char* end = nullptr;
            const double parsed = std::strtod(scale_it->second.c_str(), &end);
            if (end != scale_it->second.c_str() && *end == '\0') {
                // Accept either a percentage (65-100) or a factor (0.65-1.00).
                const double percent = parsed <= 1.0 ? parsed * 100.0 : parsed;
                if (percent >= kMinUiScalePercent && percent <= kMaxUiScalePercent) {
                    scale_percent = static_cast<int>(std::lround(percent));
                    scale_found = true;
                }
            }
        }
        auto hide_it = values.find("hide_uid");
        if (hide_it != values.end()) {
            hide_uid = ParseBoolText(hide_it->second, false);
            hide_uid_found = true;
        }
        auto lang_it = values.find("language");
        if (lang_it != values.end()) {
            language_setting = i18n::NormalizeLanguageSetting(lang_it->second);
            lang_found = true;
        }
    }
    g_toggle_vk = vk;
    g_ui_scale_percent = scale_percent;
    g_hide_uid = hide_uid;
    g_language_setting = language_setting;
    g_active_lang = i18n::ResolveLanguage(g_language_setting);
    g_toggle_down = IsKeyDown(vk);
    Log(SPINDLE_LOG_INFO, "overlay: toggle key=%s (%s), ui scale=%d%% (%s), hide_uid=%d (%s), language=%s->%s (%s)",
        KeyNameFromVk(vk).c_str(), found ? "loader_ui.txt" : "default PAUSE", g_ui_scale_percent,
        scale_found ? "loader_ui.txt" : "default 85%", g_hide_uid ? 1 : 0,
        hide_uid_found ? "loader_ui.txt" : "default off",
        g_language_setting.c_str(), i18n::LanguageCode(g_active_lang),
        lang_found ? "loader_ui.txt" : "default auto");
}

bool SaveLoaderConfig(UINT vk, int scale_percent, bool hide_uid, const std::string& language_setting) {
    const std::wstring path = LoaderConfigPath();
    if (path.empty()) return false;
    scale_percent = std::max(kMinUiScalePercent, std::min(scale_percent, kMaxUiScalePercent));
    const std::string norm_lang = i18n::NormalizeLanguageSetting(language_setting);
    const std::string content =
        "# Spindle loader overlay\n"
        "# PAUSE is the default key; it is not used by the game.\n"
        "# Allowed: F1-F12, PAUSE, SCROLLLOCK, INSERT, DELETE, HOME, END, PAGEUP, PAGEDOWN, TAB, CAPSLOCK, BACKSPACE, A-Z, 0-9, 0xVV\n"
        "# scale: interface size percentage, 65-100 (default 85)\n"
        "# hide_uid: hide the game's bottom-right UID text, 1=on 0=off (default 0)\n"
        "# language: auto, zh-CN, zh-TW, en-US, ja-JP, ko-KR, fr-FR, de-DE, es-ES, ru-RU (default auto)\n"
        "toggle=" + KeyNameFromVk(vk) + "\n"
        "scale=" + std::to_string(scale_percent) + "\n"
        "hide_uid=" + (hide_uid ? "1" : "0") + "\n"
        "language=" + norm_lang + "\n";
    return util::WriteTextFileAtomic(path, content);
}

double ClampDouble(double value, double low, double high) {
    if (value < low) return low;
    if (value > high) return high;
    return value;
}

void NormalizeField(UiField& field, bool snap_to_step = true) {
    switch (field.type) {
        case FieldType::Int:
        case FieldType::Float: {
            double v = ClampDouble(field.value, field.min, field.max);
            if (snap_to_step && field.step > 0.0) {
                const double steps = std::round((v - field.min) / field.step);
                v = field.min + steps * field.step;
            }
            v = ClampDouble(v, field.min, field.max);
            if (field.type == FieldType::Int) v = std::round(v);
            field.value = v;
            break;
        }
        case FieldType::Bool:
            break;
        case FieldType::String:
            if (field.string_value.size() > 120) field.string_value.resize(120);
            break;
        case FieldType::Language:
            field.string_value = i18n::NormalizeLanguageSetting(field.string_value);
            break;
        case FieldType::Key: {
            const UINT vk = ParseKeyName(field.key_name);
            if (vk != 0) {
                field.key_name = KeyNameFromVk(vk);
            } else {
                field.key_name = field.key_default;
                const UINT def_vk = ParseKeyName(field.key_name);
                if (def_vk != 0) field.key_name = KeyNameFromVk(def_vk);
            }
            break;
        }
    }
}

std::string FormatNumberValue(const UiField& field) {
    if (field.type == FieldType::Int) {
        char buf[32];
        std::snprintf(buf, sizeof(buf), "%d", static_cast<int>(std::lround(field.value)));
        return buf;
    }
    char buf[64];
    std::snprintf(buf, sizeof(buf), "%.4f", field.value);
    std::string text = buf;
    while (!text.empty() && text.back() == '0') text.pop_back();
    if (!text.empty() && text.back() == '.') text.pop_back();
    if (text.empty() || text == "-0") text = "0";
    return text;
}

std::string DisplayValue(const UiField& field) {
    switch (field.type) {
        case FieldType::Int:
        case FieldType::Float: {
            std::string text = FormatNumberValue(field);
            if (!field.unit.empty()) text += " " + field.unit;
            return text;
        }
        case FieldType::Bool:
            return i18n::Tr(g_active_lang, field.bool_value ? i18n::StrId::StateOn : i18n::StrId::StateOff);
        case FieldType::Key:
            return field.key_name;
        case FieldType::String:
            return field.string_value;
        case FieldType::Language:
            return i18n::LanguageSettingDisplay(field.string_value, g_active_lang);
    }
    return std::string();
}

std::string ConfigValue(const UiField& field) {
    switch (field.type) {
        case FieldType::Int:
        case FieldType::Float:
            return FormatNumberValue(field);
        case FieldType::Bool:
            return field.bool_value ? "1" : "0";
        case FieldType::Key:
            return field.key_name;
        case FieldType::String:
            return field.string_value;
        case FieldType::Language:
            return i18n::NormalizeLanguageSetting(field.string_value);
    }
    return std::string();
}

bool IsValidConfigKey(const std::string& key) {
    if (key.empty()) return false;
    for (char c : key) {
        const bool ok = (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') || c == '_';
        if (!ok) return false;
    }
    return true;
}

bool IsValidConfigFile(const std::string& file) {
    if (file.empty() || file == "." || file == "..") return false;
    for (char c : file) {
        const bool ok = (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9') ||
                        c == '_' || c == '-' || c == '.';
        if (!ok) return false;
    }
    return file.find("..") == std::string::npos;
}

std::string AutoHint(const UiField& field) {
    if (field.type == FieldType::Bool) return field.key + " · " + i18n::Tr(g_active_lang, i18n::StrId::HintBool);
    if (field.type == FieldType::Key) return field.key + " · " + i18n::Tr(g_active_lang, i18n::StrId::HintKey);
    if (field.type == FieldType::String || field.type == FieldType::Language) {
        return field.key + " · " + i18n::Tr(g_active_lang, i18n::StrId::HintString);
    }
    const std::string lo = FormatNumberValue(UiField{field.key, field.label, "", field.unit, field.type,
                                                    field.min, field.min, field.step, field.min, field.min});
    const std::string hi = FormatNumberValue(UiField{field.key, field.label, "", field.unit, field.type,
                                                    field.min, field.max, field.step, field.max, field.max});
    return field.key + " · " + lo + "–" + hi + (field.unit.empty() ? "" : " " + field.unit);
}

const json::Value* FindLocaleOverride(const json::Value* i18n_obj, i18n::Lang lang) {
    if (i18n_obj == nullptr || !i18n_obj->IsObject()) return nullptr;
    const char* code = i18n::LanguageCode(lang);
    if (const json::Value* exact = i18n_obj->Find(code)) {
        if (exact->IsObject()) return exact;
    }
    const std::string_view code_sv(code);
    const size_t dash = code_sv.find('-');
    const std::string_view prefix = dash != std::string_view::npos ? code_sv.substr(0, dash) : code_sv;
    for (const auto& pair : i18n_obj->AsObject()) {
        if (!pair.second.IsObject()) continue;
        if (_stricmp(pair.first.c_str(), code) == 0) return &pair.second;
        const size_t pd = pair.first.find('-');
        const std::string_view pp = pd != std::string::npos ? std::string_view(pair.first).substr(0, pd) : std::string_view(pair.first);
        if (prefix != "zh" && pp.size() == prefix.size() && _strnicmp(pp.data(), prefix.data(), prefix.size()) == 0) {
            return &pair.second;
        }
    }
    if (lang != i18n::Lang::ZhCn && lang != i18n::Lang::ZhTw) {
        if (const json::Value* en = i18n_obj->Find("en-US")) {
            if (en->IsObject()) return en;
        }
    }
    return nullptr;
}

bool ParseUiSchema(const ModSource& mod, UiPage& page, std::string& error) {
    const std::wstring schema_path = JoinPathW(mod.mod_dir, util::Utf8ToWide(kUiSchemaFile));
    if (!FileExistsW(schema_path)) return false;

    std::string text;
    if (!util::ReadTextFile(schema_path, text, 2 * 1024 * 1024)) {
        error = "failed to read spindle.ui.json";
        return false;
    }
    json::Value root;
    std::string parse_error;
    if (!json::Parse(text, root, parse_error) || !root.IsObject()) {
        error = "JSON parse error: " + parse_error;
        return false;
    }
    if (root.GetInt("schemaVersion", -1) != 1) {
        error = "unsupported schemaVersion";
        return false;
    }

    const json::Value* locale_override = FindLocaleOverride(root.Find("i18n"), g_active_lang);
    const json::Value* locale_fields = (locale_override != nullptr) ? locale_override->Find("fields") : nullptr;

    page = UiPage{};
    page.mod_id = mod.id;
    page.config_file = root.GetString("configFile");
    page.title = root.GetString("title", mod.id);
    page.description = root.GetString("description");
    if (locale_override != nullptr) {
        const std::string t = locale_override->GetString("title");
        if (!t.empty()) page.title = t;
        const std::string d = locale_override->GetString("description");
        if (!d.empty()) page.description = d;
    }
    page.order = static_cast<int>(root.GetInt("order", 100));
    page.scrollable = root.GetBool("scroll", false);
    if (!IsValidConfigFile(page.config_file)) {
        error = "invalid configFile";
        return false;
    }
    page.config_path = JoinPathW(mod.config_dir, util::Utf8ToWide(page.config_file));

    std::map<std::string, std::string> current;
    ParseConfigValues(page.config_path, current);

    const json::Value* fields = root.Find("fields");
    if (fields == nullptr || !fields->IsArray()) {
        error = "missing fields array";
        return false;
    }
    for (const auto& item : fields->AsArray()) {
        if (!item.IsObject()) continue;
        UiField field;
        field.key = item.GetString("key");
        field.label = item.GetString("label", field.key);
        field.hint = item.GetString("hint");
        field.unit = item.GetString("unit");
        const std::string type = item.GetString("type", "int");
        if (!IsValidConfigKey(field.key)) {
            error = "invalid field key '" + field.key + "'";
            return false;
        }
        if (type == "int") {
            field.type = FieldType::Int;
            field.min = static_cast<double>(item.GetInt("min", 0));
            field.max = static_cast<double>(item.GetInt("max", 100));
            field.step = static_cast<double>(item.GetInt("step", 1));
            field.def = static_cast<double>(item.GetInt("default", static_cast<int64_t>(field.min)));
            if (!(field.max > field.min) || !(field.step > 0.0)) {
                error = "invalid int range for '" + field.key + "'";
                return false;
            }
        } else if (type == "float") {
            field.type = FieldType::Float;
            const json::Value* v = item.Find("min");
            field.min = (v != nullptr && v->IsNumber()) ? v->AsDouble(0.0) : 0.0;
            v = item.Find("max");
            field.max = (v != nullptr && v->IsNumber()) ? v->AsDouble(100.0) : 100.0;
            v = item.Find("step");
            field.step = (v != nullptr && v->IsNumber()) ? v->AsDouble(0.1) : 0.1;
            v = item.Find("default");
            field.def = (v != nullptr && v->IsNumber()) ? v->AsDouble(field.min) : field.min;
            if (!(field.max > field.min) || !(field.step > 0.0)) {
                error = "invalid float range for '" + field.key + "'";
                return false;
            }
        } else if (type == "bool") {
            field.type = FieldType::Bool;
            field.bool_default = item.GetBool("default", false);
            field.bool_value = field.bool_default;
        } else if (type == "key") {
            field.type = FieldType::Key;
            field.key_default = item.GetString("default", "PAUSE");
            const UINT vk = ParseKeyName(field.key_default);
            if (vk == 0) {
                error = "invalid default key for '" + field.key + "'";
                return false;
            }
            field.key_default = KeyNameFromVk(vk);
            field.key_name = field.key_default;
            field.supports_hold = item.GetBool("holdMode", false);
        } else if (type == "string") {
            field.type = FieldType::String;
            field.string_default = item.GetString("default", "");
            field.string_value = field.string_default;
        } else {
            error = "unknown field type '" + type + "'";
            return false;
        }

        field.value = field.def;
        NormalizeField(field, false);

        auto it = current.find(field.key);
        if (it != current.end()) {
            const std::string& raw = it->second;
            if (field.type == FieldType::Int || field.type == FieldType::Float) {
                char* end = nullptr;
                const double parsed = std::strtod(raw.c_str(), &end);
                if (end != raw.c_str() && std::isfinite(parsed)) field.value = parsed;
            } else if (field.type == FieldType::Bool) {
                field.bool_value = ParseBoolText(raw, field.bool_default);
            } else if (field.type == FieldType::Key) {
                const UINT vk = ParseKeyName(raw);
                if (vk != 0) field.key_name = KeyNameFromVk(vk);
            } else if (field.type == FieldType::String) {
                field.string_value = raw;
            }
        }
        if (field.supports_hold) {
            auto mode_it = current.find(field.key + "_mode");
            if (mode_it != current.end()) {
                const std::string mode = Trim(mode_it->second);
                if (_stricmp(mode.c_str(), "HOLD") == 0 || _stricmp(mode.c_str(), "hold") == 0) {
                    field.hold_mode = true;
                } else if (_stricmp(mode.c_str(), "TOGGLE") == 0 || _stricmp(mode.c_str(), "toggle") == 0) {
                    field.hold_mode = false;
                } else {
                    field.hold_mode = ParseBoolText(mode, false);
                }
            }
        }
        NormalizeField(field, false);
        if (locale_fields != nullptr && locale_fields->IsObject()) {
            if (const json::Value* fo = locale_fields->Find(field.key)) {
                if (fo->IsObject()) {
                    const std::string ol = fo->GetString("label");
                    if (!ol.empty()) field.label = ol;
                    const std::string oh = fo->GetString("hint");
                    if (!oh.empty()) field.hint = oh;
                }
            }
        }
        if (field.hint.empty()) field.hint = AutoHint(field);
        page.fields.push_back(std::move(field));
    }
    if (page.fields.empty()) {
        error = "schema has no usable fields";
        return false;
    }
    return true;
}

UiPage MakeLoaderPage() {
    UiPage page;
    page.mod_id = "spindle.loader";
    page.title = i18n::Tr(g_active_lang, i18n::StrId::LoaderTitle);
    page.description = i18n::Tr(g_active_lang, i18n::StrId::LoaderDesc);
    page.config_file = util::WideToUtf8(kLoaderConfigFile);
    page.config_path = LoaderConfigPath();
    page.is_loader = true;
    page.order = 1000;

    UiField scale;
    scale.key = "scale";
    scale.label = i18n::Tr(g_active_lang, i18n::StrId::LoaderScaleLabel);
    scale.hint = i18n::Tr(g_active_lang, i18n::StrId::LoaderScaleHint);
    scale.type = FieldType::Int;
    scale.min = kMinUiScalePercent;
    scale.max = kMaxUiScalePercent;
    scale.step = 5.0;
    scale.def = kDefaultUiScalePercent;
    scale.value = g_ui_scale_percent;
    scale.unit = "%";
    page.fields.push_back(std::move(scale));

    UiField toggle;
    toggle.key = "toggle";
    toggle.label = i18n::Tr(g_active_lang, i18n::StrId::LoaderToggleLabel);
    toggle.hint = i18n::Tr(g_active_lang, i18n::StrId::LoaderToggleHint);
    toggle.type = FieldType::Key;
    toggle.key_default = "PAUSE";
    toggle.key_name = KeyNameFromVk(g_toggle_vk);
    page.fields.push_back(std::move(toggle));

    UiField hide_uid;
    hide_uid.key = "hide_uid";
    hide_uid.label = i18n::Tr(g_active_lang, i18n::StrId::LoaderHideUidLabel);
    hide_uid.hint = i18n::Tr(g_active_lang, i18n::StrId::LoaderHideUidHint);
    hide_uid.type = FieldType::Bool;
    hide_uid.bool_default = false;
    hide_uid.bool_value = g_hide_uid;
    page.fields.push_back(std::move(hide_uid));

    UiField language;
    language.key = "language";
    language.label = i18n::Tr(g_active_lang, i18n::StrId::LoaderLangLabel);
    language.hint = i18n::Tr(g_active_lang, i18n::StrId::LoaderLangHint);
    language.type = FieldType::Language;
    language.string_default = "auto";
    language.string_value = g_language_setting;
    page.fields.push_back(std::move(language));
    return page;
}

void RefreshPagesLocked() {
    std::string previous_id;
    if (g_ui.active_page >= 0 && g_ui.active_page < static_cast<int>(g_ui.pages.size())) {
        previous_id = g_ui.pages[static_cast<size_t>(g_ui.active_page)].mod_id;
    }

    std::vector<ModSource> mods;
    if (g_host.collect_mods != nullptr) g_host.collect_mods(mods);
    std::sort(mods.begin(), mods.end(), [](const ModSource& a, const ModSource& b) { return a.id < b.id; });

    std::vector<UiPage> pages;
    for (const ModSource& mod : mods) {
        UiPage page;
        std::string error;
        if (!ParseUiSchema(mod, page, error)) {
            if (!error.empty()) {
                Log(SPINDLE_LOG_WARN, "overlay: skip %s UI schema: %s", mod.id.c_str(), error.c_str());
            }
            continue;
        }
        pages.push_back(std::move(page));
    }
    std::sort(pages.begin(), pages.end(), [](const UiPage& a, const UiPage& b) {
        if (a.order != b.order) return a.order < b.order;
        return a.mod_id < b.mod_id;
    });
    pages.push_back(MakeLoaderPage());

    g_loaded_mod_count = static_cast<int>(mods.size());
    g_ui.pages = std::move(pages);
    g_ui.active_page = 0;
    if (!previous_id.empty()) {
        for (size_t i = 0; i < g_ui.pages.size(); ++i) {
            if (g_ui.pages[i].mod_id == previous_id) {
                g_ui.active_page = static_cast<int>(i);
                break;
            }
        }
    }
    g_ui.drag_page = -1;
    g_ui.drag_field = -1;
    g_ui.capture_page = -1;
    g_ui.capture_field = -1;
    g_ui.edit_page = -1;
    g_ui.edit_field = -1;
    g_ui.edit_text.clear();
    g_ui.edit_replace = false;
    g_ui.scroll_y = 0.0f;
    g_dirty = true;
}

bool WritePageConfigLocked(const UiPage& page) {
    std::string original;
    if (FileExistsW(page.config_path)) util::ReadTextFile(page.config_path, original, 1024 * 1024);

    std::vector<std::string> lines;
    size_t pos = 0;
    while (pos <= original.size()) {
        size_t line_end = original.find('\n', pos);
        if (line_end == std::string::npos) line_end = original.size();
        std::string line = original.substr(pos, line_end - pos);
        if (!line.empty() && line.back() == '\r') line.pop_back();
        lines.push_back(std::move(line));
        if (line_end == original.size()) break;
        pos = line_end + 1;
    }
    if (!original.empty() && original.back() == '\n' && !lines.empty() && lines.back().empty()) lines.pop_back();

    struct ModeWrite {
        std::string key;
        std::string value;
        bool written = false;
    };
    std::vector<ModeWrite> modes;
    for (const UiField& field : page.fields) {
        if (field.type == FieldType::Key && field.supports_hold) {
            modes.push_back({field.key + "_mode", field.hold_mode ? "HOLD" : "TOGGLE", false});
        }
    }

    std::vector<bool> written(page.fields.size(), false);
    std::string out;
    for (std::string line : lines) {
        const std::string trimmed = Trim(line);
        if (!trimmed.empty() && trimmed[0] != '#' && trimmed[0] != ';') {
            const size_t eq = trimmed.find('=');
            if (eq != std::string::npos) {
                const std::string key = Trim(trimmed.substr(0, eq));
                bool matched_field = false;
                for (size_t i = 0; i < page.fields.size(); ++i) {
                    if (page.fields[i].key == key) {
                        line = key + "=" + ConfigValue(page.fields[i]);
                        written[i] = true;
                        matched_field = true;
                        break;
                    }
                }
                if (!matched_field) {
                    for (ModeWrite& mode : modes) {
                        if (mode.key == key) {
                            line = mode.key + "=" + mode.value;
                            mode.written = true;
                            break;
                        }
                    }
                }
            }
        }
        out += line;
        out += "\n";
    }
    for (size_t i = 0; i < page.fields.size(); ++i) {
        if (!written[i]) out += page.fields[i].key + "=" + ConfigValue(page.fields[i]) + "\n";
    }
    for (const ModeWrite& mode : modes) {
        if (!mode.written) out += mode.key + "=" + mode.value + "\n";
    }
    return util::WriteTextFileAtomic(page.config_path, out);
}
std::wstring Utf8W(const std::string& utf8);

void SetToastLocked(const std::string& text) {
    g_ui.toast = text;
    g_ui.toast_until_ms = NowMs() + kToastMs;
    g_ui.toast_was_active = true;
    g_dirty = true;
}

float ToastClamp01(float value) {
    return std::max(0.0f, std::min(value, 1.0f));
}

// CSS cubic-bezier(0.22, 1, 0.36, 1) used by the demo's slide-in/reflow
// transitions. Solve the x polynomial with a binary search, then evaluate y.
float ToastEaseOutBezier(float x) {
    x = ToastClamp01(x);
    if (x <= 0.0f) return 0.0f;
    if (x >= 1.0f) return 1.0f;
    auto sample = [](float t, float p1, float p2) {
        const float u = 1.0f - t;
        return 3.0f * u * u * t * p1 + 3.0f * u * t * t * p2 + t * t * t;
    };
    float lo = 0.0f;
    float hi = 1.0f;
    for (int i = 0; i < 20; ++i) {
        const float mid = (lo + hi) * 0.5f;
        if (sample(mid, 0.22f, 0.36f) < x) lo = mid;
        else hi = mid;
    }
    return sample((lo + hi) * 0.5f, 1.0f, 1.0f);
}

float ToastEaseIn(float x) {
    x = ToastClamp01(x);
    return x * x;
}

float ToastProgressAt(uint64_t now_ms, uint64_t start_ms, uint64_t duration_ms) {
    if (duration_ms == 0 || now_ms <= start_ms) return 0.0f;
    if (now_ms >= start_ms + duration_ms) return 1.0f;
    return static_cast<float>(now_ms - start_ms) / static_cast<float>(duration_ms);
}

float ToastRemainingRatio(const RightToastState& toast, uint64_t now_ms) {
    if (toast.duration_ms == 0 || now_ms >= toast.until_ms) return 0.0f;
    if (now_ms <= toast.start_ms) return 1.0f;
    return ToastClamp01(static_cast<float>(toast.until_ms - now_ms) / static_cast<float>(toast.duration_ms));
}

float ToastYAt(const RightToastState& toast, uint64_t now_ms) {
    if (toast.move_start_ms == 0) return toast.y_to;
    if (now_ms <= toast.move_start_ms) return toast.y_from;
    if (now_ms >= toast.move_start_ms + kRightToastReflowMs) return toast.y_to;
    const float ratio = ToastProgressAt(now_ms, toast.move_start_ms, kRightToastReflowMs);
    return toast.y_from + (toast.y_to - toast.y_from) * ToastEaseOutBezier(ratio);
}

// Stack grows upward from the bottom-right anchor. index 0 is the oldest
// (top) card; count-1 is the newest card at the fixed bottom slot.
float ToastStackSlotY(size_t index, size_t count) {
    const float i = static_cast<float>(index);
    const float n = static_cast<float>(count);
    return kRightToastStackH - (n - i) * kRightToastH - (n - 1.0f - i) * kRightToastGap;
}

void RetargetToastsLocked(uint64_t now_ms) {
    const size_t count = g_ui.toasts.size();
    for (size_t i = 0; i < count; ++i) {
        RightToastState& toast = g_ui.toasts[i];
        const float current = ToastYAt(toast, now_ms);
        toast.y_from = current;
        toast.y_to = ToastStackSlotY(i, count);
        toast.move_start_ms = now_ms;
    }
}

void RecomputeRightToastDeadlineLocked() {
    uint64_t deadline = 0;
    for (const RightToastState& toast : g_ui.toasts) {
        deadline = std::max(deadline, toast.until_ms + kRightToastExitMs);
    }
    for (const ExitingToastState& exiting : g_ui.exiting_toasts) {
        deadline = std::max(deadline, exiting.exit_start_ms + kRightToastExitMs);
    }
    g_right_toast_until_ms.store(deadline, std::memory_order_release);
}

// Expire active cards one by one into the exit animation and drop exit
// animations that have finished. Called every rendered frame while visible.
void PruneToastQueueLocked(uint64_t now_ms) {
    for (auto it = g_ui.exiting_toasts.begin(); it != g_ui.exiting_toasts.end();) {
        if (now_ms >= it->exit_start_ms + kRightToastExitMs) it = g_ui.exiting_toasts.erase(it);
        else ++it;
    }

    bool active_changed = false;
    std::vector<std::string> expired_titles;
    for (auto it = g_ui.toasts.begin(); it != g_ui.toasts.end();) {
        if (now_ms < it->until_ms) {
            ++it;
            continue;
        }
        expired_titles.push_back(util::WideToUtf8(it->title));
        // If a long stall skipped the whole exit window, drop the card
        // instead of replaying its slide-out much later.
        if (now_ms >= it->until_ms + kRightToastExitMs) {
            it = g_ui.toasts.erase(it);
            active_changed = true;
            continue;
        }
        ExitingToastState exiting;
        exiting.y = ToastYAt(*it, now_ms);
        exiting.progress = 0.0f;
        exiting.exit_start_ms = now_ms;
        exiting.toast = std::move(*it);
        it = g_ui.toasts.erase(it);
        g_ui.exiting_toasts.push_back(std::move(exiting));
        active_changed = true;
    }
    if (active_changed) RetargetToastsLocked(now_ms);
    RecomputeRightToastDeadlineLocked();
    for (const std::string& title : expired_titles) {
        Log(SPINDLE_LOG_INFO, "overlay: toast expired title='%s' visible=%zu", title.c_str(), g_ui.toasts.size());
    }
}

void SetRightToastLocked(std::wstring title, std::wstring message, std::wstring keycap, ToastSeverity severity,
                         uint64_t duration_ms = kRightToastMs) {
    const uint64_t now = NowMs();
    if (duration_ms == 0) duration_ms = kRightToastMs;
    PruneToastQueueLocked(now);

    // Same toast key + severity refreshes the existing card, bumps its count
    // badge, restarts its lifetime, and moves it to the bottom (newest) slot.
    for (size_t i = 0; i < g_ui.toasts.size(); ++i) {
        RightToastState& existing = g_ui.toasts[i];
        if (existing.severity != severity || existing.title != title) continue;
        existing.message = std::move(message);
        existing.keycap = std::move(keycap);
        existing.count += 1;
        existing.start_ms = now;
        existing.duration_ms = duration_ms;
        existing.until_ms = now + duration_ms;
        if (i + 1 != g_ui.toasts.size()) {
            RightToastState moved = std::move(g_ui.toasts[i]);
            g_ui.toasts.erase(g_ui.toasts.begin() + static_cast<std::ptrdiff_t>(i));
            g_ui.toasts.push_back(std::move(moved));
        }
        RetargetToastsLocked(now);
        RecomputeRightToastDeadlineLocked();
        g_dirty = true;
        return;
    }

    // Cap visible cards at four; the oldest card slides out while the
    // remaining cards reflow upward to make room for the new bottom card.
    while (g_ui.toasts.size() >= static_cast<size_t>(kRightToastMaxVisible)) {
        RightToastState& oldest = g_ui.toasts.front();
        ExitingToastState exiting;
        exiting.y = ToastYAt(oldest, now);
        exiting.progress = ToastRemainingRatio(oldest, now);
        exiting.exit_start_ms = now;
        exiting.toast = std::move(oldest);
        g_ui.toasts.erase(g_ui.toasts.begin());
        g_ui.exiting_toasts.push_back(std::move(exiting));
    }

    RightToastState toast;
    toast.id = g_ui.next_toast_id++;
    toast.title = std::move(title);
    toast.message = std::move(message);
    toast.keycap = std::move(keycap);
    toast.severity = severity;
    toast.count = 1;
    toast.start_ms = now;
    toast.born_ms = now;
    toast.duration_ms = duration_ms;
    toast.until_ms = now + duration_ms;
    const float initial_y = ToastStackSlotY(g_ui.toasts.size(), g_ui.toasts.size() + 1);
    toast.y_from = initial_y;
    toast.y_to = initial_y;
    toast.move_start_ms = now;
    g_ui.toasts.push_back(std::move(toast));

    RetargetToastsLocked(now);
    RecomputeRightToastDeadlineLocked();
    g_dirty = true;
}

void ShowToggleToastLocked(const std::wstring& label, const std::wstring& context, bool enabled) {
    SetRightToastLocked(label, context, enabled ? L"ON" : L"OFF",
                        enabled ? ToastSeverity::Info : ToastSeverity::Warn);
}

void ShowWriteErrorToastLocked(const std::wstring& detail) {
    SetRightToastLocked(i18n::TrW(g_active_lang, i18n::StrId::ToastWriteFailTitle), detail, L"ERR", ToastSeverity::Error);
}

void EmitConfigChangedLocked(const UiPage& page, const std::string& key) {
    SpindleConfigChangedEvent event{};
    event.struct_size = sizeof(event);
    event.abi_version = SPINDLE_EVENT_ABI_VERSION;
    event.mod_id = page.mod_id.c_str();
    event.config_file = page.config_file.c_str();
    event.key = key.c_str();
    if (g_host.event_emit != nullptr) {
        g_host.event_emit(SPINDLE_EVENT_CONFIG_CHANGED, &event, sizeof(event));
    }
}

std::string SavedToastMessage(const UiPage& page, const UiField& field) {
    if (page.is_loader) {
        if (field.key == "scale") return i18n::Format(g_active_lang, i18n::StrId::ToastSavedScale, FormatNumberValue(field));
        if (field.key == "hide_uid") return i18n::Tr(g_active_lang, field.bool_value ? i18n::StrId::ToastUidHideOn : i18n::StrId::ToastUidHideOff);
        if (field.key == "toggle") return i18n::Format(g_active_lang, i18n::StrId::ToastSavedToggle, field.key_name);
        if (field.key == "language") {
            return i18n::Format(g_active_lang, i18n::StrId::ToastSavedLang,
                                i18n::LanguageSettingDisplay(g_language_setting, g_active_lang));
        }
    }
    if (field.type == FieldType::Int || field.type == FieldType::Float) {
        return i18n::Format(g_active_lang, i18n::StrId::ToastSavedField, field.label, DisplayValue(field));
    }
    if (field.type == FieldType::String) {
        return i18n::Format(g_active_lang, i18n::StrId::ToastSavedField, field.label, field.string_value);
    }
    if (field.type == FieldType::Bool) {
        return i18n::Format(g_active_lang, field.bool_value ? i18n::StrId::ToastEnabledField : i18n::StrId::ToastDisabledField, field.label);
    }
    return i18n::Format(g_active_lang, i18n::StrId::ToastSavedKey, field.key_name);
}

void ApplyFieldLocked(int page_index, int field_index, bool snap_to_step = true) {
    if (page_index < 0 || page_index >= static_cast<int>(g_ui.pages.size())) return;
    UiPage& page = g_ui.pages[static_cast<size_t>(page_index)];
    if (field_index < 0 || field_index >= static_cast<int>(page.fields.size())) return;
    UiField& field = page.fields[static_cast<size_t>(field_index)];
    NormalizeField(field, snap_to_step);

    if (page.is_loader) {
        if (field.key == "scale") {
            g_ui_scale_percent = static_cast<int>(std::lround(ClampDouble(field.value, kMinUiScalePercent, kMaxUiScalePercent)));
            if (SaveLoaderConfig(g_toggle_vk, g_ui_scale_percent, g_hide_uid, g_language_setting)) {
                SetToastLocked(i18n::Format(g_active_lang, i18n::StrId::ToastSavedScale, std::to_string(g_ui_scale_percent)));
                Log(SPINDLE_LOG_INFO, "overlay: loader ui scale saved scale=%d%%", g_ui_scale_percent);
            } else {
                SetToastLocked(i18n::Tr(g_active_lang, i18n::StrId::ToastWriteLoaderFail));
                ShowWriteErrorToastLocked(L"loader_ui.txt");
                Log(SPINDLE_LOG_WARN, "overlay: failed to write loader_ui.txt");
            }
            g_dirty = true;
            return;
        }
        if (field.key == "hide_uid") {
            g_hide_uid = field.bool_value;
            uid_hide::SetEnabled(g_hide_uid);
            if (SaveLoaderConfig(g_toggle_vk, g_ui_scale_percent, g_hide_uid, g_language_setting)) {
                SetToastLocked(i18n::Tr(g_active_lang, g_hide_uid ? i18n::StrId::ToastUidHideOn : i18n::StrId::ToastUidHideOff));
                ShowToggleToastLocked(field.label.empty() ? i18n::TrW(g_active_lang, i18n::StrId::LoaderHideUidLabel) : Utf8W(field.label),
                                      i18n::TrW(g_active_lang, i18n::StrId::LoaderContext), g_hide_uid);
                Log(SPINDLE_LOG_INFO, "overlay: uid hide saved enabled=%d", g_hide_uid ? 1 : 0);
            } else {
                SetToastLocked(i18n::Tr(g_active_lang, i18n::StrId::ToastWriteLoaderFail));
                ShowWriteErrorToastLocked(L"loader_ui.txt");
                Log(SPINDLE_LOG_WARN, "overlay: failed to write loader_ui.txt");
            }
            g_dirty = true;
            return;
        }
        if (field.key == "language") {
            g_language_setting = i18n::NormalizeLanguageSetting(field.string_value);
            g_active_lang = i18n::ResolveLanguage(g_language_setting);
            if (g_gdiplus_ready) {
                g_cjk_family = i18n::ChooseUiFontFamily(g_active_lang);
            }
            if (SaveLoaderConfig(g_toggle_vk, g_ui_scale_percent, g_hide_uid, g_language_setting)) {
                const std::string display = i18n::LanguageSettingDisplay(g_language_setting, g_active_lang);
                RefreshPagesLocked();
                SetToastLocked(i18n::Format(g_active_lang, i18n::StrId::ToastSavedLang, display));
                Log(SPINDLE_LOG_INFO, "overlay: language saved setting=%s resolved=%s",
                    g_language_setting.c_str(), i18n::LanguageCode(g_active_lang));
            } else {
                SetToastLocked(i18n::Tr(g_active_lang, i18n::StrId::ToastWriteLoaderFail));
                ShowWriteErrorToastLocked(L"loader_ui.txt");
                Log(SPINDLE_LOG_WARN, "overlay: failed to write loader_ui.txt");
            }
            g_dirty = true;
            return;
        }
        UINT vk = ParseKeyName(field.key_name);
        if (vk == 0) vk = kDefaultToggleVk;
        field.key_name = KeyNameFromVk(vk);
        g_toggle_vk = vk;
        g_toggle_down = IsKeyDown(vk);
        if (SaveLoaderConfig(vk, g_ui_scale_percent, g_hide_uid, g_language_setting)) {
            SetToastLocked(i18n::Format(g_active_lang, i18n::StrId::ToastSavedToggle, field.key_name));
            Log(SPINDLE_LOG_INFO, "overlay: loader toggle saved key=%s, scale=%d%%", field.key_name.c_str(), g_ui_scale_percent);
        } else {
            SetToastLocked(i18n::Tr(g_active_lang, i18n::StrId::ToastWriteLoaderFail));
            ShowWriteErrorToastLocked(L"loader_ui.txt");
            Log(SPINDLE_LOG_WARN, "overlay: failed to write loader_ui.txt");
        }
        g_dirty = true;
        return;
    }

    if (!WritePageConfigLocked(page)) {
        SetToastLocked(i18n::Format(g_active_lang, i18n::StrId::ToastWriteFailFile, page.config_file));
        ShowWriteErrorToastLocked(Utf8W(page.config_file));
        Log(SPINDLE_LOG_WARN, "overlay: failed to write %ls", page.config_path.c_str());
        return;
    }

    EmitConfigChangedLocked(page, field.key);
    SetToastLocked(SavedToastMessage(page, field));
    if (field.type == FieldType::Bool) {
        ShowToggleToastLocked(Utf8W(field.label), Utf8W(page.title), field.bool_value);
    }
    Log(SPINDLE_LOG_INFO, "overlay: applied %s %s=%s (%s)", page.mod_id.c_str(), field.key.c_str(),
        ConfigValue(field).c_str(), page.config_file.c_str());
}

void ApplyHoldModeLocked(int page_index, int field_index) {
    if (page_index < 0 || page_index >= static_cast<int>(g_ui.pages.size())) return;
    UiPage& page = g_ui.pages[static_cast<size_t>(page_index)];
    if (field_index < 0 || field_index >= static_cast<int>(page.fields.size())) return;
    UiField& field = page.fields[static_cast<size_t>(field_index)];
    if (field.type != FieldType::Key || !field.supports_hold) return;
    field.hold_mode = !field.hold_mode;
    if (!WritePageConfigLocked(page)) {
        SetToastLocked(i18n::Format(g_active_lang, i18n::StrId::ToastWriteFailFile, page.config_file));
        ShowWriteErrorToastLocked(Utf8W(page.config_file));
        Log(SPINDLE_LOG_WARN, "overlay: failed to write %ls", page.config_path.c_str());
        return;
    }
    const std::string mode_key = field.key + "_mode";
    EmitConfigChangedLocked(page, mode_key);
    SetToastLocked(i18n::Tr(g_active_lang, field.hold_mode ? i18n::StrId::ToastModeHold : i18n::StrId::ToastModeToggle));
    SetRightToastLocked(Utf8W(field.label), Utf8W(page.title), field.hold_mode ? L"HOLD" : L"TOGGLE",
                        ToastSeverity::Info);
    Log(SPINDLE_LOG_INFO, "overlay: applied %s %s=%s (%s)", page.mod_id.c_str(), mode_key.c_str(),
        field.hold_mode ? "HOLD" : "TOGGLE", page.config_file.c_str());
    g_dirty = true;
}

// ---------------------------------------------------------------------------
// Input / layout
// ---------------------------------------------------------------------------

struct FrameLayout {
    float scale = 1.0f;
    int fb_w = 0;
    int fb_h = 0;
    int client_w = 0;
    int client_h = 0;
    int panel_px = 0;
    int panel_py = 0;
    int panel_pw = 0;
    int panel_ph = 0;
    float mx = 0.0f;
    float my = 0.0f;
    bool mouse_inside = false;
};

struct RectBox {
    float x = 0.0f;
    float y = 0.0f;
    float w = 0.0f;
    float h = 0.0f;
    bool Contains(float px, float py) const {
        return px >= x && px <= x + w && py >= y && py <= y + h;
    }
};

float RowTop(int index) {
    return kRowY0 + static_cast<float>(index) * (kRowH + kRowGap) - g_ui.scroll_y;
}

float MaxScrollForPage(const UiPage& page) {
    if (!page.scrollable || page.fields.empty()) return 0.0f;
    const float content_h = static_cast<float>(page.fields.size()) * kRowH +
        static_cast<float>(page.fields.size() - 1) * kRowGap;
    const float visible_h = (kFooterY - 6.0f) - kRowY0;
    return std::max(0.0f, content_h - visible_h);
}

RectBox SliderHitBox(float row_y) { return {kSliderX0 - 10.0f, row_y + 8.0f, kSliderW + 20.0f, 46.0f}; }
RectBox ValueBoxRect(float row_y) { return {kSliderX0 + kSliderW + kSliderGap, row_y + 16.0f, kValueW, kControlH}; }
RectBox StringBoxRect(float row_y) { return {kRowRight - kRowPadR - 320.0f, row_y + 16.0f, 320.0f, kControlH}; }
RectBox LanguageBoxRect(float row_y) { return {kRowRight - kRowPadR - 220.0f, row_y + 15.0f, 220.0f, 32.0f}; }
RectBox BoolHitBox(float row_y) { return {kRowRight - kRowPadR - 120.0f, row_y + 12.0f, 120.0f, 38.0f}; }
RectBox SwitchRect(float row_y) { return {kRowRight - kRowPadR - 44.0f, row_y + 19.0f, 44.0f, 24.0f}; }

struct KeyControlLayout {
    bool has_mode = false;
    RectBox mode{};
    RectBox display{};
    RectBox button{};
};

KeyControlLayout KeyControlFor(const UiField& field, float row_y) {
    KeyControlLayout layout;
    layout.has_mode = field.type == FieldType::Key && field.supports_hold;
    const float right = kRowRight - kRowPadR;
    const float button_w = 78.0f;
    const float display_w = std::max(68.0f, 18.0f + 8.0f * static_cast<float>(field.key_name.size()));
    const float y = row_y + 16.0f;
    layout.button = {right - button_w, y, button_w, kControlH};
    const float display_x = layout.button.x - 8.0f - display_w;
    layout.display = {display_x, y, display_w, kControlH};
    if (layout.has_mode) {
        const float mode_w = field.hold_mode ? 46.0f : 52.0f;
        layout.mode = {display_x - 8.0f - mode_w, y + 5.0f, mode_w, 20.0f};
    }
    return layout;
}

float SliderFraction(const UiField& field) {
    if (!(field.max > field.min)) return 0.0f;
    return static_cast<float>(ClampDouble((field.value - field.min) / (field.max - field.min), 0.0, 1.0));
}

FrameLayout MakeLayout(int fb_w, int fb_h, int client_w, int client_h) {
    FrameLayout l;
    l.fb_w = fb_w;
    l.fb_h = fb_h;
    l.client_w = client_w > 0 ? client_w : fb_w;
    l.client_h = client_h > 0 ? client_h : fb_h;
    float scale = static_cast<float>(fb_h) / 1080.0f;
    scale = std::min(scale, (static_cast<float>(fb_w) - 48.0f) / kDesignW);
    scale = std::min(scale, (static_cast<float>(fb_h) - 48.0f) / kDesignH);
    const int scale_percent = std::max(kMinUiScalePercent, std::min(g_ui_scale_percent, kMaxUiScalePercent));
    scale *= static_cast<float>(scale_percent) / 100.0f;
    scale = std::max(0.4f, std::min(scale, 3.0f));
    l.scale = scale;
    l.panel_pw = static_cast<int>(std::lround(kDesignW * scale));
    l.panel_ph = static_cast<int>(std::lround(kDesignH * scale));
    l.panel_px = (fb_w - l.panel_pw) / 2;
    l.panel_py = (fb_h - l.panel_ph) / 2;

    float px = g_ui.mouse_x;
    float py = g_ui.mouse_y;
    if (l.client_w > 0 && l.client_h > 0) {
        px = g_ui.mouse_x * static_cast<float>(fb_w) / static_cast<float>(l.client_w);
        py = g_ui.mouse_y * static_cast<float>(fb_h) / static_cast<float>(l.client_h);
    }
    l.mx = (px - static_cast<float>(l.panel_px)) / scale;
    l.my = (py - static_cast<float>(l.panel_py)) / scale;
    l.mouse_inside = l.mx >= 0.0f && l.mx <= kDesignW && l.my >= 0.0f && l.my <= kDesignH;
    return l;
}

void ClientToDesign(const FrameLayout& l, float client_x, float client_y, float* out_x, float* out_y) {
    float px = client_x;
    float py = client_y;
    if (l.client_w > 0 && l.client_h > 0) {
        px = client_x * static_cast<float>(l.fb_w) / static_cast<float>(l.client_w);
        py = client_y * static_cast<float>(l.fb_h) / static_cast<float>(l.client_h);
    }
    *out_x = (px - static_cast<float>(l.panel_px)) / l.scale;
    *out_y = (py - static_cast<float>(l.panel_py)) / l.scale;
}

int TabAt(float x, float y, int page_count) {
    if (x < kTabX - kTabOutset || x > kTabX + kTabW + kTabOutset) return -1;
    for (int i = 0; i < page_count; ++i) {
        const float top = kTabY0 + static_cast<float>(i) * (kTabH + kTabGap);
        if (y >= top && y <= top + kTabH) return i;
    }
    return -1;
}

int RowAt(float x, float y, int row_count) {
    if (x < kContentX || x > kRowRight) return -1;
    if (y < kRowY0 || y > kFooterY - 6.0f) return -1;
    for (int i = 0; i < row_count; ++i) {
        const float top = RowTop(i);
        if (y >= top && y <= top + kRowH) return i;
    }
    return -1;
}

bool IsModifierKey(UINT vk) {
    switch (vk) {
        case VK_SHIFT: case VK_LSHIFT: case VK_RSHIFT:
        case VK_CONTROL: case VK_LCONTROL: case VK_RCONTROL:
        case VK_MENU: case VK_LMENU: case VK_RMENU:
        case VK_LWIN: case VK_RWIN:
            return true;
        default:
            return false;
    }
}

void PushEventLocked(const InputEvent& event) {
    if (g_ui.events.size() >= 256) g_ui.events.pop_front();
    g_ui.events.push_back(event);
}

void SetUiVisibleLocked(bool visible);
const UiField* ActiveField(int page_index, int field_index);

void HandleCapturedKeyLocked(UINT vk) {
    if (g_ui.capture_page < 0 || g_ui.capture_field < 0) return;
    if (vk == VK_ESCAPE) {
        g_ui.capture_page = -1;
        g_ui.capture_field = -1;
        SetToastLocked(i18n::Tr(g_active_lang, i18n::StrId::ToastBindCancelled));
        g_dirty = true;
        return;
    }
    if (IsModifierKey(vk)) {
        SetToastLocked(i18n::Tr(g_active_lang, i18n::StrId::ToastBindNormalKey));
        return;
    }
    const int page_index = g_ui.capture_page;
    const int field_index = g_ui.capture_field;
    if (page_index < 0 || page_index >= static_cast<int>(g_ui.pages.size())) {
        g_ui.capture_page = -1;
        g_ui.capture_field = -1;
        return;
    }
    UiPage& page = g_ui.pages[static_cast<size_t>(page_index)];
    if (field_index < 0 || field_index >= static_cast<int>(page.fields.size())) {
        g_ui.capture_page = -1;
        g_ui.capture_field = -1;
        return;
    }
    UiField& field = page.fields[static_cast<size_t>(field_index)];
    field.key_name = KeyNameFromVk(vk);
    g_ui.capture_page = -1;
    g_ui.capture_field = -1;
    ApplyFieldLocked(page_index, field_index);
    g_dirty = true;
}

bool IsNumericField(const UiField& field) {
    return field.type == FieldType::Int || field.type == FieldType::Float;
}

UiField* EditableFieldLocked(int page_index, int field_index) {
    if (page_index < 0 || page_index >= static_cast<int>(g_ui.pages.size())) return nullptr;
    UiPage& page = g_ui.pages[static_cast<size_t>(page_index)];
    if (field_index < 0 || field_index >= static_cast<int>(page.fields.size())) return nullptr;
    return &page.fields[static_cast<size_t>(field_index)];
}

void CancelNumericEditLocked(const char* message) {
    if (g_ui.edit_page < 0 && g_ui.edit_field < 0) return;
    g_ui.edit_page = -1;
    g_ui.edit_field = -1;
    g_ui.edit_text.clear();
    g_ui.edit_replace = false;
    if (message != nullptr && message[0] != '\0') SetToastLocked(message);
    g_dirty = true;
}

void BeginNumericEditLocked(int page_index, int field_index, bool clear) {
    UiField* field = EditableFieldLocked(page_index, field_index);
    if (field == nullptr || (!IsNumericField(*field) && field->type != FieldType::String)) return;
    g_ui.capture_page = -1;
    g_ui.capture_field = -1;
    g_ui.drag_page = -1;
    g_ui.drag_field = -1;
    g_ui.edit_page = page_index;
    g_ui.edit_field = field_index;
    g_ui.edit_text = clear ? std::string() : (field->type == FieldType::String ? field->string_value : FormatNumberValue(*field));
    g_ui.edit_replace = !clear;
    g_ui.toast.clear();
    g_ui.toast_until_ms = 0;
    g_ui.toast_was_active = false;
    g_dirty = true;
}

bool CommitNumericEditLocked(bool from_tab) {
    if (g_ui.edit_page < 0 || g_ui.edit_field < 0) return false;
    const int page_index = g_ui.edit_page;
    const int field_index = g_ui.edit_field;
    UiField* field = EditableFieldLocked(page_index, field_index);
    if (field == nullptr || (!IsNumericField(*field) && field->type != FieldType::String)) {
        CancelNumericEditLocked(nullptr);
        return false;
    }
    if (field->type == FieldType::String) {
        std::string text = Trim(g_ui.edit_text);
        if (text.empty()) text = field->string_default;
        if (text.size() > 120) text.resize(120);
        field->string_value = text;
        g_ui.edit_page = -1;
        g_ui.edit_field = -1;
        g_ui.edit_text.clear();
        g_ui.edit_replace = false;
        ApplyFieldLocked(page_index, field_index, false);
        g_dirty = true;
        return true;
    }
    const std::string raw = Trim(g_ui.edit_text);
    if (raw.empty()) {
        if (!from_tab) SetToastLocked(i18n::Tr(g_active_lang, i18n::StrId::ToastEditNumberHint));
        return false;
    }
    std::string normalized = raw;
    std::replace(normalized.begin(), normalized.end(), ',', '.');
    char* parse_end = nullptr;
    const double parsed = std::strtod(normalized.c_str(), &parse_end);
    if (parse_end == normalized.c_str() || *parse_end != '\0' || !std::isfinite(parsed)) {
        SetToastLocked(i18n::Tr(g_active_lang, i18n::StrId::ToastEditValidNumber));
        return false;
    }
    double value = parsed;
    if (field->type == FieldType::Int) {
        value = std::round(value);
    } else {
        value = std::round(value * 1000.0) / 1000.0;
    }
    value = ClampDouble(value, field->min, field->max);
    field->value = value;
    g_ui.edit_page = -1;
    g_ui.edit_field = -1;
    g_ui.edit_text.clear();
    g_ui.edit_replace = false;
    ApplyFieldLocked(page_index, field_index, false);
    g_dirty = true;
    return true;
}

void FinishNumericEditOnBlurLocked() {
    if (g_ui.edit_page < 0) return;
    const std::string raw = Trim(g_ui.edit_text);
    if (raw.empty()) {
        CancelNumericEditLocked(i18n::Tr(g_active_lang, i18n::StrId::ToastEditUnchanged));
        return;
    }
    if (!CommitNumericEditLocked(false)) {
        if (g_ui.edit_page >= 0) CancelNumericEditLocked(i18n::Tr(g_active_lang, i18n::StrId::ToastEditInvalidRestored));
    }
}

void HandleNumericCharLocked(UINT character) {
    if (g_ui.edit_page < 0) return;
    UiField* field = EditableFieldLocked(g_ui.edit_page, g_ui.edit_field);
    if (field == nullptr) return;
    if (field->type == FieldType::String) {
        if (character < 32) return;
        if (g_ui.edit_replace) {
            g_ui.edit_text.clear();
            g_ui.edit_replace = false;
        }
        if (g_ui.edit_text.size() >= 116) return;
        const std::wstring wide(1, static_cast<wchar_t>(character));
        const std::string utf8 = util::WideToUtf8(wide);
        if (!utf8.empty() && g_ui.edit_text.size() + utf8.size() <= 120) {
            g_ui.edit_text += utf8;
            g_dirty = true;
        }
        return;
    }
    if (character < 32 || character > 126) return;
    char c = static_cast<char>(character);
    if (c == ',') c = '.';
    const bool digit = c >= '0' && c <= '9';
    const bool dot = c == '.';
    const bool minus = c == '-';
    if (!digit && !dot && !minus) return;
    if (minus && (field->type == FieldType::Int || field->min >= 0.0)) return;
    if (dot && field->type == FieldType::Int) return;
    if (dot && g_ui.edit_text.find('.') != std::string::npos) return;
    if (g_ui.edit_replace) {
        g_ui.edit_text.clear();
        g_ui.edit_replace = false;
    }
    if (minus && !g_ui.edit_text.empty()) return;
    if (g_ui.edit_text.size() >= 16) return;
    g_ui.edit_text.push_back(c);
    g_dirty = true;
}

void CyclePageLocked(int direction) {
    const int count = static_cast<int>(g_ui.pages.size());
    if (count <= 0) return;
    g_ui.active_page = (g_ui.active_page + direction + count) % count;
    g_ui.drag_page = -1;
    g_ui.drag_field = -1;
    g_ui.capture_page = -1;
    g_ui.capture_field = -1;
    g_ui.edit_page = -1;
    g_ui.edit_field = -1;
    g_ui.edit_text.clear();
    g_ui.edit_replace = false;
    g_ui.scroll_y = 0.0f;
    SetToastLocked(i18n::Format(g_active_lang, i18n::StrId::ToastTabCycle, g_ui.pages[static_cast<size_t>(g_ui.active_page)].title));
    g_dirty = true;
}

void HandleNumericKeyDownLocked(UINT vk, bool shift) {
    if (vk == VK_RETURN) {
        CommitNumericEditLocked(false);
        return;
    }
    if (vk == VK_ESCAPE) {
        CancelNumericEditLocked(i18n::Tr(g_active_lang, i18n::StrId::ToastEditCancelled));
        return;
    }
    if (vk == VK_BACK) {
        if (g_ui.edit_replace) {
            g_ui.edit_text.clear();
            g_ui.edit_replace = false;
        } else if (!g_ui.edit_text.empty()) {
            size_t pos = g_ui.edit_text.size() - 1;
            const UiField* ef = EditableFieldLocked(g_ui.edit_page, g_ui.edit_field);
            if (ef != nullptr && ef->type == FieldType::String) {
                while (pos > 0 && (static_cast<unsigned char>(g_ui.edit_text[pos]) & 0xC0) == 0x80) --pos;
            }
            g_ui.edit_text.resize(pos);
        }
        g_dirty = true;
        return;
    }
    if (vk == VK_TAB) {
        const bool had_text = !Trim(g_ui.edit_text).empty();
        if (had_text) {
            if (!CommitNumericEditLocked(true)) {
                g_ui.edit_page = -1;
                g_ui.edit_field = -1;
                g_ui.edit_text.clear();
                g_ui.edit_replace = false;
            }
        } else {
            g_ui.edit_page = -1;
            g_ui.edit_field = -1;
            g_ui.edit_text.clear();
            g_ui.edit_replace = false;
        }
        CyclePageLocked(shift ? -1 : 1);
        return;
    }
    if (vk == 'A' && (GetAsyncKeyState(VK_CONTROL) & 0x8000) != 0) {
        g_ui.edit_replace = true;
        g_dirty = true;
    }
}

bool IsEditingActivePageLocked() {
    return g_ui.edit_page >= 0 && g_ui.edit_page == g_ui.active_page;
}

void ProcessEventsLocked(const FrameLayout& layout, uint64_t now_ms) {
    (void)now_ms;
    while (!g_ui.events.empty() && g_visible_flag.load(std::memory_order_relaxed)) {
        InputEvent event = g_ui.events.front();
        g_ui.events.pop_front();
        float dx = 0.0f;
        float dy = 0.0f;
        ClientToDesign(layout, event.x, event.y, &dx, &dy);

        switch (event.type) {
            case InputType::Char: {
                HandleNumericCharLocked(static_cast<UINT>(event.data));
                break;
            }
            case InputType::KeyDown: {
                const UINT vk = static_cast<UINT>(event.data);
                if (g_ui.capture_page >= 0) {
                    HandleCapturedKeyLocked(vk);
                    break;
                }
                if (g_ui.edit_page >= 0) {
                    HandleNumericKeyDownLocked(vk, event.shift);
                    break;
                }
                if (vk == VK_ESCAPE) {
                    SetUiVisibleLocked(false);
                    break;
                }
                if (vk == VK_TAB) {
                    CyclePageLocked(event.shift ? -1 : 1);
                }
                break;
            }
            case InputType::MouseMove:
                g_dirty = true;
                break;
            case InputType::MouseDownRight: {
                if (g_ui.capture_page >= 0) {
                    g_ui.capture_page = -1;
                    g_ui.capture_field = -1;
                    SetToastLocked(i18n::Tr(g_active_lang, i18n::StrId::ToastBindCancelled));
                }
                if (IsEditingActivePageLocked()) {
                    const float edit_y = RowTop(g_ui.edit_field);
                    const UiField* ef = EditableFieldLocked(g_ui.edit_page, g_ui.edit_field);
                    const RectBox eb = (ef != nullptr && ef->type == FieldType::String) ? StringBoxRect(edit_y) : ValueBoxRect(edit_y);
                    if (eb.Contains(dx, dy)) {
                        g_ui.edit_text.clear();
                        g_ui.edit_replace = false;
                        SetToastLocked(i18n::Tr(g_active_lang, (ef != nullptr && ef->type == FieldType::String) ? i18n::StrId::ToastEditClearedText : i18n::StrId::ToastEditClearedNumber));
                        g_dirty = true;
                        break;
                    }
                    FinishNumericEditOnBlurLocked();
                }
                if (g_ui.active_page < 0 || g_ui.active_page >= static_cast<int>(g_ui.pages.size())) break;
                UiPage& page = g_ui.pages[static_cast<size_t>(g_ui.active_page)];
                const int row = RowAt(dx, dy, static_cast<int>(page.fields.size()));
                if (row < 0) break;
                UiField& field = page.fields[static_cast<size_t>(row)];
                const float row_y = RowTop(row);
                if (IsNumericField(field) || field.type == FieldType::String) {
                    const RectBox box = field.type == FieldType::String ? StringBoxRect(row_y) : ValueBoxRect(row_y);
                    if (box.Contains(dx, dy)) {
                        BeginNumericEditLocked(g_ui.active_page, row, true);
                        SetToastLocked(i18n::Tr(g_active_lang, field.type == FieldType::String ? i18n::StrId::ToastEditClearedText : i18n::StrId::ToastEditClearedNumber));
                        g_dirty = true;
                    }
                } else if (field.type == FieldType::Language) {
                    if (LanguageBoxRect(row_y).Contains(dx, dy)) {
                        field.string_value = i18n::CycleLanguageSetting(field.string_value, -1);
                        ApplyFieldLocked(g_ui.active_page, row);
                        g_dirty = true;
                    }
                } else if (field.type == FieldType::Key) {
                    const KeyControlLayout key_layout = KeyControlFor(field, row_y);
                    if (key_layout.button.Contains(dx, dy)) {
                        field.key_name = field.key_default;
                        if (field.supports_hold) field.hold_mode = false;
                        ApplyFieldLocked(g_ui.active_page, row);
                        SetToastLocked(i18n::Format(g_active_lang, i18n::StrId::ToastBindResetDefault, field.key_name));
                        g_dirty = true;
                    }
                }
                break;
            }
            case InputType::MouseDown: {
                // Clicking away from an active capture cancels it, except clicking
                // the same rebind button (handled below as a toggle).
                if (g_ui.capture_page >= 0) {
                    bool on_capture_button = false;
                    if (g_ui.capture_page == g_ui.active_page) {
                        if (const UiField* cap = ActiveField(g_ui.capture_page, g_ui.capture_field)) {
                            on_capture_button = KeyControlFor(*cap, RowTop(g_ui.capture_field)).button.Contains(dx, dy);
                        }
                    }
                    if (!on_capture_button) {
                        g_ui.capture_page = -1;
                        g_ui.capture_field = -1;
                        g_dirty = true;
                    }
                }
                bool click_consumed = false;
                if (IsEditingActivePageLocked()) {
                    const UiField* ef = EditableFieldLocked(g_ui.edit_page, g_ui.edit_field);
                    const RectBox edit_box = (ef != nullptr && ef->type == FieldType::String) ? StringBoxRect(RowTop(g_ui.edit_field)) : ValueBoxRect(RowTop(g_ui.edit_field));
                    if (edit_box.Contains(dx, dy)) {
                        g_ui.edit_replace = true;
                        g_dirty = true;
                        click_consumed = true;
                    } else {
                        FinishNumericEditOnBlurLocked();
                    }
                }
                if (click_consumed) break;

                const int tab = TabAt(dx, dy, static_cast<int>(g_ui.pages.size()));
                if (tab >= 0) {
                    if (g_ui.active_page != tab) {
                        g_ui.active_page = tab;
                        g_ui.drag_page = -1;
                        g_ui.drag_field = -1;
                        g_ui.capture_page = -1;
                        g_ui.capture_field = -1;
                        g_ui.edit_page = -1;
                        g_ui.edit_field = -1;
                        g_ui.edit_text.clear();
                        g_ui.edit_replace = false;
                        g_ui.scroll_y = 0.0f;
                    }
                    g_dirty = true;
                    break;
                }
                if (g_ui.active_page < 0 || g_ui.active_page >= static_cast<int>(g_ui.pages.size())) break;
                UiPage& page = g_ui.pages[static_cast<size_t>(g_ui.active_page)];
                const int row = RowAt(dx, dy, static_cast<int>(page.fields.size()));
                if (row < 0) break;
                UiField& field = page.fields[static_cast<size_t>(row)];
                const float row_y = RowTop(row);
                if (IsNumericField(field) || field.type == FieldType::String) {
                    const RectBox box = field.type == FieldType::String ? StringBoxRect(row_y) : ValueBoxRect(row_y);
                    if (box.Contains(dx, dy)) {
                        BeginNumericEditLocked(g_ui.active_page, row, false);
                    } else if (IsNumericField(field) && SliderHitBox(row_y).Contains(dx, dy)) {
                        g_ui.edit_page = -1;
                        g_ui.edit_field = -1;
                        g_ui.edit_text.clear();
                        g_ui.edit_replace = false;
                        const float t = static_cast<float>(ClampDouble((dx - kSliderX0) / kSliderW, 0.0, 1.0));
                        field.value = field.min + static_cast<double>(t) * (field.max - field.min);
                        g_ui.drag_page = g_ui.active_page;
                        g_ui.drag_field = row;
                        g_dirty = true;
                    }
                } else if (field.type == FieldType::Bool) {
                    if (BoolHitBox(row_y).Contains(dx, dy)) {
                        field.bool_value = !field.bool_value;
                        ApplyFieldLocked(g_ui.active_page, row);
                        g_dirty = true;
                    }
                } else if (field.type == FieldType::Language) {
                    if (LanguageBoxRect(row_y).Contains(dx, dy)) {
                        field.string_value = i18n::CycleLanguageSetting(field.string_value, 1);
                        ApplyFieldLocked(g_ui.active_page, row);
                        g_dirty = true;
                    }
                } else if (field.type == FieldType::Key) {
                    const KeyControlLayout key_layout = KeyControlFor(field, row_y);
                    if (key_layout.button.Contains(dx, dy)) {
                        if (event.shift && field.supports_hold) {
                            g_ui.capture_page = -1;
                            g_ui.capture_field = -1;
                            ApplyHoldModeLocked(g_ui.active_page, row);
                        } else if (g_ui.capture_page == g_ui.active_page && g_ui.capture_field == row) {
                            g_ui.capture_page = -1;
                            g_ui.capture_field = -1;
                            SetToastLocked(i18n::Tr(g_active_lang, i18n::StrId::ToastBindCancelled));
                        } else {
                            g_ui.capture_page = g_ui.active_page;
                            g_ui.capture_field = row;
                            SetToastLocked(i18n::Tr(g_active_lang, i18n::StrId::ToastBindPressNew));
                        }
                        g_dirty = true;
                    }
                }
                break;
            }
            case InputType::MouseUp: {
                if (g_ui.drag_page >= 0 && g_ui.drag_field >= 0) {
                    ApplyFieldLocked(g_ui.drag_page, g_ui.drag_field);
                    g_ui.drag_page = -1;
                    g_ui.drag_field = -1;
                    g_dirty = true;
                }
                break;
            }
            case InputType::Wheel: {
                if (g_ui.edit_page >= 0) break;
                if (g_ui.active_page < 0 || g_ui.active_page >= static_cast<int>(g_ui.pages.size())) break;
                UiPage& page = g_ui.pages[static_cast<size_t>(g_ui.active_page)];
                if (page.scrollable) {
                    const float max_scroll = MaxScrollForPage(page);
                    if (max_scroll > 0.0f) {
                        const int direction = event.data > 0 ? 1 : (event.data < 0 ? -1 : 0);
                        if (direction != 0 && layout.mouse_inside) {
                            g_ui.scroll_y = std::max(0.0f, std::min(max_scroll, g_ui.scroll_y - static_cast<float>(direction) * 70.0f));
                            g_dirty = true;
                        }
                        break;
                    }
                }
                const int row = RowAt(dx, dy, static_cast<int>(page.fields.size()));
                if (row >= 0) {
                    UiField& field = page.fields[static_cast<size_t>(row)];
                    if (IsNumericField(field)) {
                        const int direction = event.data > 0 ? 1 : (event.data < 0 ? -1 : 0);
                        if (direction != 0) {
                            NormalizeField(field);
                            field.value += static_cast<double>(direction) * field.step;
                            ApplyFieldLocked(g_ui.active_page, row);
                        }
                    }
                }
                break;
            }
        }
    }

    if (g_visible_flag.load(std::memory_order_relaxed) && g_ui.drag_page >= 0 && g_ui.drag_field >= 0) {
        if (!g_ui.mouse_down) {
            ApplyFieldLocked(g_ui.drag_page, g_ui.drag_field);
            g_ui.drag_page = -1;
            g_ui.drag_field = -1;
        } else if (g_ui.drag_page == g_ui.active_page &&
                   g_ui.drag_page >= 0 && g_ui.drag_page < static_cast<int>(g_ui.pages.size())) {
            UiPage& page = g_ui.pages[static_cast<size_t>(g_ui.drag_page)];
            if (g_ui.drag_field >= 0 && g_ui.drag_field < static_cast<int>(page.fields.size())) {
                UiField& field = page.fields[static_cast<size_t>(g_ui.drag_field)];
                const float t = static_cast<float>(ClampDouble((layout.mx - kSliderX0) / kSliderW, 0.0, 1.0));
                const double new_value = field.min + static_cast<double>(t) * (field.max - field.min);
                if (std::fabs(new_value - field.value) > 1e-9) {
                    field.value = new_value;
                    g_dirty = true;
                }
            }
        }
    }

    // Hover changes trigger a redraw.
    int hover_tab = layout.mouse_inside ? TabAt(layout.mx, layout.my, static_cast<int>(g_ui.pages.size())) : -1;
    int hover_row = -1;
    if (layout.mouse_inside && g_ui.active_page >= 0 && g_ui.active_page < static_cast<int>(g_ui.pages.size())) {
        hover_row = RowAt(layout.mx, layout.my, static_cast<int>(g_ui.pages[static_cast<size_t>(g_ui.active_page)].fields.size()));
    }
    static int s_hover_tab = -2;
    static int s_hover_row = -2;
    if (hover_tab != s_hover_tab || hover_row != s_hover_row) {
        s_hover_tab = hover_tab;
        s_hover_row = hover_row;
        g_dirty = true;
    }
}

// ---------------------------------------------------------------------------
// Window subclass
// ---------------------------------------------------------------------------

LRESULT CALLBACK OverlayWndProc(HWND hwnd, UINT msg, WPARAM wparam, LPARAM lparam) {
    if (g_visible_flag.load(std::memory_order_relaxed)) {
        switch (msg) {
            case WM_INPUT:
                return 0;
            case WM_MOUSEMOVE: {
                std::lock_guard<std::mutex> lock(g_mutex);
                g_ui.mouse_x = static_cast<float>(GET_X_LPARAM(lparam));
                g_ui.mouse_y = static_cast<float>(GET_Y_LPARAM(lparam));
                InputEvent event;
                event.type = InputType::MouseMove;
                event.x = g_ui.mouse_x;
                event.y = g_ui.mouse_y;
                PushEventLocked(event);
                return 0;
            }
            case WM_LBUTTONDOWN:
            case WM_LBUTTONUP: {
                std::lock_guard<std::mutex> lock(g_mutex);
                g_ui.mouse_x = static_cast<float>(GET_X_LPARAM(lparam));
                g_ui.mouse_y = static_cast<float>(GET_Y_LPARAM(lparam));
                g_ui.mouse_down = (msg == WM_LBUTTONDOWN);
                InputEvent event;
                event.type = (msg == WM_LBUTTONDOWN) ? InputType::MouseDown : InputType::MouseUp;
                event.x = g_ui.mouse_x;
                event.y = g_ui.mouse_y;
                event.shift = (GetKeyState(VK_SHIFT) & 0x8000) != 0;
                PushEventLocked(event);
                return 0;
            }
            case WM_RBUTTONDOWN: {
                std::lock_guard<std::mutex> lock(g_mutex);
                g_ui.mouse_x = static_cast<float>(GET_X_LPARAM(lparam));
                g_ui.mouse_y = static_cast<float>(GET_Y_LPARAM(lparam));
                InputEvent event;
                event.type = InputType::MouseDownRight;
                event.x = g_ui.mouse_x;
                event.y = g_ui.mouse_y;
                event.shift = (GetKeyState(VK_SHIFT) & 0x8000) != 0;
                PushEventLocked(event);
                return 0;
            }
            case WM_LBUTTONDBLCLK:
            case WM_RBUTTONUP:
            case WM_RBUTTONDBLCLK:
            case WM_MBUTTONDOWN:
            case WM_MBUTTONUP:
            case WM_MBUTTONDBLCLK:
            case WM_XBUTTONDOWN:
            case WM_XBUTTONUP:
            case WM_XBUTTONDBLCLK:
                return 0;
            case WM_MOUSEWHEEL: {
                POINT pt{GET_X_LPARAM(lparam), GET_Y_LPARAM(lparam)};
                ScreenToClient(hwnd, &pt);
                std::lock_guard<std::mutex> lock(g_mutex);
                InputEvent event;
                event.type = InputType::Wheel;
                event.x = static_cast<float>(pt.x);
                event.y = static_cast<float>(pt.y);
                event.data = GET_WHEEL_DELTA_WPARAM(wparam);
                PushEventLocked(event);
                return 0;
            }
            case WM_MOUSEHWHEEL:
                return 0;
            case WM_KEYDOWN: {
                if ((lparam & 0x40000000) == 0) {  // ignore auto-repeat
                    std::lock_guard<std::mutex> lock(g_mutex);
                    InputEvent event;
                    event.type = InputType::KeyDown;
                    event.data = static_cast<int>(wparam);
                    event.shift = (GetKeyState(VK_SHIFT) & 0x8000) != 0;
                    PushEventLocked(event);
                }
                return 0;
            }
            case WM_CHAR: {
                std::lock_guard<std::mutex> lock(g_mutex);
                InputEvent event;
                event.type = InputType::Char;
                event.data = static_cast<int>(wparam);
                PushEventLocked(event);
                return 0;
            }
            case WM_KEYUP:
            case WM_SYSKEYDOWN:
            case WM_SYSKEYUP:
            case WM_DEADCHAR:
            case WM_SYSCHAR:
            case WM_UNICHAR:
                return 0;
            case WM_SETCURSOR:
                // Hide the system cursor while the overlay is open; the overlay
                // renders its own arrow so it stays visible even when the game
                // keeps ShowCursor(FALSE) active.
                SetCursor(nullptr);
                return TRUE;
            case WM_MOUSEACTIVATE:
                return MA_ACTIVATE;
            default:
                break;
        }
    }
    const WNDPROC previous = g_prev_wndproc.load(std::memory_order_acquire);
    if (previous == nullptr) return DefWindowProcW(hwnd, msg, wparam, lparam);
    return CallWindowProcW(previous, hwnd, msg, wparam, lparam);
}

struct EnumWindowContext {
    DWORD pid;
    HWND best;
    LONGLONG area;
};

BOOL CALLBACK EnumGameWindowProc(HWND hwnd, LPARAM lparam) {
    auto* ctx = reinterpret_cast<EnumWindowContext*>(lparam);
    DWORD pid = 0;
    GetWindowThreadProcessId(hwnd, &pid);
    if (pid != ctx->pid || !IsWindowVisible(hwnd)) return TRUE;
    RECT rc{};
    if (!GetClientRect(hwnd, &rc)) return TRUE;
    const LONG w = rc.right - rc.left;
    const LONG h = rc.bottom - rc.top;
    if (w < 320 || h < 240) return TRUE;
    const LONGLONG area = static_cast<LONGLONG>(w) * static_cast<LONGLONG>(h);
    if (area > ctx->area) {
        ctx->area = area;
        ctx->best = hwnd;
    }
    return TRUE;
}

HWND FindGameWindow() {
    const DWORD pid = GetCurrentProcessId();
    const HWND foreground = GetForegroundWindow();
    if (foreground != nullptr) {
        DWORD fg_pid = 0;
        GetWindowThreadProcessId(foreground, &fg_pid);
        if (fg_pid == pid) return foreground;
    }
    EnumWindowContext ctx{pid, nullptr, 0};
    EnumWindows(&EnumGameWindowProc, reinterpret_cast<LPARAM>(&ctx));
    return ctx.best;
}

bool InstallWindowProc(HWND hwnd) {
    if (g_wndproc_installed) return true;
    if (hwnd == nullptr) return false;
    g_hwnd.store(hwnd, std::memory_order_release);
    SetLastError(0);
    const LONG_PTR previous = SetWindowLongPtrW(hwnd, GWLP_WNDPROC, reinterpret_cast<LONG_PTR>(&OverlayWndProc));
    if (previous == 0) {
        const DWORD error = GetLastError();
        if (error != 0) {
            Log(SPINDLE_LOG_WARN, "overlay: SetWindowLongPtrW failed error=%lu", error);
            g_hwnd.store(nullptr, std::memory_order_release);
            return false;
        }
    }
    g_prev_wndproc.store(reinterpret_cast<WNDPROC>(previous), std::memory_order_release);
    g_wndproc_installed = true;
    Log(SPINDLE_LOG_INFO, "overlay: window subclass installed hwnd=0x%llX",
        static_cast<unsigned long long>(reinterpret_cast<uintptr_t>(hwnd)));
    return true;
}

// ---------------------------------------------------------------------------
// GDI+ UI drawing (panel bitmap, rendered at device pixel scale)
// ---------------------------------------------------------------------------

Color Rgb(uint32_t rgb, BYTE a = 255) {
    return Color(a, static_cast<BYTE>((rgb >> 16) & 0xFF), static_cast<BYTE>((rgb >> 8) & 0xFF), static_cast<BYTE>(rgb & 0xFF));
}

Color Hairline(BYTE alpha = 15) { return Rgb(0xFFFFFF, alpha); }

void RoundRectPath(GraphicsPath& path, float x, float y, float w, float h, float r) {
    if (r * 2.0f > w) r = w * 0.5f;
    if (r * 2.0f > h) r = h * 0.5f;
    const float d = r * 2.0f;
    path.AddArc(x, y, d, d, 180.0f, 90.0f);
    path.AddArc(x + w - d, y, d, d, 270.0f, 90.0f);
    path.AddArc(x + w - d, y + h - d, d, d, 0.0f, 90.0f);
    path.AddArc(x, y + h - d, d, d, 90.0f, 90.0f);
    path.CloseFigure();
}

void FillRounded(Graphics& g, float x, float y, float w, float h, float r, const Color& color) {
    if (w <= 0.0f || h <= 0.0f) return;
    GraphicsPath path;
    RoundRectPath(path, x, y, w, h, r);
    SolidBrush brush(color);
    g.FillPath(&brush, &path);
}

void StrokeRounded(Graphics& g, float x, float y, float w, float h, float r, const Color& color, float width = 1.0f) {
    if (w <= 0.0f || h <= 0.0f) return;
    GraphicsPath path;
    RoundRectPath(path, x, y, w, h, r);
    Pen pen(color, width);
    g.DrawPath(&pen, &path);
}

void DrawDiamond(Graphics& g, float cx, float cy, float side, const Color& color) {
    const float r = side * 0.70710678f;
    PointF pts[4] = {{cx, cy - r}, {cx + r, cy}, {cx, cy + r}, {cx - r, cy}};
    SolidBrush brush(color);
    g.FillPolygon(&brush, pts, 4);
}

void FillPoly(Graphics& g, std::initializer_list<PointF> pts, const Color& color) {
    SolidBrush brush(color);
    g.FillPolygon(&brush, pts.begin(), static_cast<INT>(pts.size()));
}

void FillPolyHole(Graphics& g, std::initializer_list<PointF> outer, std::initializer_list<PointF> hole, const Color& color) {
    GraphicsPath path(FillModeAlternate);
    path.AddPolygon(outer.begin(), static_cast<INT>(outer.size()));
    path.AddPolygon(hole.begin(), static_cast<INT>(hole.size()));
    SolidBrush brush(color);
    g.FillPath(&brush, &path);
}

std::wstring Utf8W(const std::string& utf8) {
    return util::Utf8ToWide(utf8);
}

const UiField* ActiveField(int page_index, int field_index) {
    if (page_index < 0 || page_index >= static_cast<int>(g_ui.pages.size())) return nullptr;
    const UiPage& page = g_ui.pages[static_cast<size_t>(page_index)];
    if (field_index < 0 || field_index >= static_cast<int>(page.fields.size())) return nullptr;
    return &page.fields[static_cast<size_t>(field_index)];
}

// ---------------------------------------------------------------------------
// Typography: private Poppins faces embedded as RCDATA + HarmonyOS Sans SC
// ---------------------------------------------------------------------------

enum class UiFont { PoppinsRegular, PoppinsMedium, PoppinsSemiBold, PoppinsBold, CjkRegular, CjkBold };

struct PrivateFontSlot {
    PrivateFontCollection* collection = nullptr;
    FontFamily* family = nullptr;
};

PrivateFontSlot g_poppins_slots[4];
bool g_fonts_initialized = false;
bool g_font_fallback_logged = false;

constexpr int kFontResourceRegular = 101;
constexpr int kFontResourceMedium = 102;
constexpr int kFontResourceSemiBold = 103;
constexpr int kFontResourceBold = 104;

void LoadPrivateFontSlot(int resource_id, PrivateFontSlot& slot) {
    HMODULE module = nullptr;
    if (!GetModuleHandleExW(GET_MODULE_HANDLE_EX_FLAG_FROM_ADDRESS | GET_MODULE_HANDLE_EX_FLAG_UNCHANGED_REFCOUNT,
                            reinterpret_cast<LPCWSTR>(&LoadPrivateFontSlot), &module) || module == nullptr) {
        return;
    }
    HRSRC resource = FindResourceW(module, MAKEINTRESOURCEW(resource_id), MAKEINTRESOURCEW(10));
    if (resource == nullptr) return;
    const DWORD size = SizeofResource(module, resource);
    HGLOBAL data = LoadResource(module, resource);
    const void* bytes = data != nullptr ? LockResource(data) : nullptr;
    if (bytes == nullptr || size == 0) return;
    slot.collection = new PrivateFontCollection();
    if (slot.collection->AddMemoryFont(bytes, static_cast<INT>(size)) != Ok) {
        delete slot.collection;
        slot.collection = nullptr;
        return;
    }
    const INT count = slot.collection->GetFamilyCount();
    if (count <= 0) {
        delete slot.collection;
        slot.collection = nullptr;
        return;
    }
    std::unique_ptr<FontFamily[]> families(new FontFamily[static_cast<size_t>(count)]);
    INT found = 0;
    slot.collection->GetFamilies(count, families.get(), &found);
    if (found <= 0) {
        delete slot.collection;
        slot.collection = nullptr;
        return;
    }
    WCHAR name[LF_FACESIZE]{};
    families[0].GetFamilyName(name);
    slot.family = new FontFamily(name, slot.collection);
    if (slot.family->GetLastStatus() != Ok || !slot.family->IsAvailable()) {
        delete slot.family;
        slot.family = nullptr;
        delete slot.collection;
        slot.collection = nullptr;
    }
}

void ChooseCjkFamily() {
    g_cjk_family = i18n::ChooseUiFontFamily(g_active_lang);
}

void InitializeUiFonts() {
    if (g_fonts_initialized) return;
    g_fonts_initialized = true;
    LoadPrivateFontSlot(kFontResourceRegular, g_poppins_slots[0]);
    LoadPrivateFontSlot(kFontResourceMedium, g_poppins_slots[1]);
    LoadPrivateFontSlot(kFontResourceSemiBold, g_poppins_slots[2]);
    LoadPrivateFontSlot(kFontResourceBold, g_poppins_slots[3]);
    ChooseCjkFamily();
    if (!g_font_fallback_logged) {
        g_font_fallback_logged = true;
        Log(SPINDLE_LOG_INFO, "overlay: fonts cjk=%ls poppins=%s%s%s%s",
            g_cjk_family.c_str(), g_poppins_slots[0].family ? "regular" : "-",
            g_poppins_slots[1].family ? "+medium" : "", g_poppins_slots[2].family ? "+semibold" : "",
            g_poppins_slots[3].family ? "+bold" : "");
    }
}

void ReleaseUiFonts() {
    for (PrivateFontSlot& slot : g_poppins_slots) {
        delete slot.family;
        slot.family = nullptr;
        delete slot.collection;
        slot.collection = nullptr;
    }
    g_fonts_initialized = false;
}

std::unique_ptr<Font> CreateUiFont(UiFont face, float size_px) {
    if (face <= UiFont::PoppinsBold) {
        const size_t index = static_cast<size_t>(face);
        if (g_poppins_slots[index].family != nullptr) {
            return std::make_unique<Font>(g_poppins_slots[index].family, size_px, FontStyleRegular, UnitPixel);
        }
        const bool bold = face == UiFont::PoppinsSemiBold || face == UiFont::PoppinsBold;
        return std::make_unique<Font>(L"Segoe UI", size_px, bold ? FontStyleBold : FontStyleRegular, UnitPixel);
    }
    const bool bold = face == UiFont::CjkBold;
    return std::make_unique<Font>(g_cjk_family.c_str(), size_px, bold ? FontStyleBold : FontStyleRegular, UnitPixel);
}

void DrawText(Graphics& g, const std::wstring& text, float x, float y, float w, float h, float size,
              UiFont face, const Color& color, int align = 0, bool ellipsis = true) {
    if (text.empty() || w <= 0.0f || h <= 0.0f) return;
    std::unique_ptr<Font> font = CreateUiFont(face, size);
    if (!font || font->GetLastStatus() != Ok) return;
    StringFormat format(StringFormat::GenericTypographic());
    format.SetAlignment(align == 0 ? StringAlignmentNear : (align == 1 ? StringAlignmentCenter : StringAlignmentFar));
    format.SetLineAlignment(StringAlignmentCenter);
    format.SetFormatFlags(StringFormatFlagsNoWrap);
    format.SetTrimming(ellipsis ? StringTrimmingEllipsisCharacter : StringTrimmingNone);
    SolidBrush brush(color);
    g.DrawString(text.c_str(), static_cast<INT>(text.size()), font.get(), RectF(x, y, w, h), &format, &brush);
}

float MeasureTextWidth(Graphics& g, const std::wstring& text, float size, UiFont face) {
    if (text.empty()) return 0.0f;
    std::unique_ptr<Font> font = CreateUiFont(face, size);
    if (!font || font->GetLastStatus() != Ok) return 0.0f;
    StringFormat format(StringFormat::GenericTypographic());
    format.SetFormatFlags(StringFormatFlagsNoWrap | StringFormatFlagsMeasureTrailingSpaces);
    RectF layout(0.0f, 0.0f, 4096.0f, 256.0f);
    g.MeasureString(text.c_str(), static_cast<INT>(text.size()), font.get(), PointF(0.0f, 0.0f), &format, &layout);
    return layout.Width;
}

float TrackedTextWidth(Graphics& g, const std::wstring& text, float size, UiFont face, float tracking) {
    if (text.empty()) return 0.0f;
    std::unique_ptr<Font> font = CreateUiFont(face, size);
    if (!font || font->GetLastStatus() != Ok) return 0.0f;
    StringFormat format(StringFormat::GenericTypographic());
    format.SetFormatFlags(StringFormatFlagsNoWrap | StringFormatFlagsMeasureTrailingSpaces);
    float total = 0.0f;
    for (size_t i = 0; i < text.size(); ++i) {
        const wchar_t one[2] = {text[i], L'\0'};
        RectF layout(0.0f, 0.0f, 4096.0f, 256.0f);
        g.MeasureString(one, 1, font.get(), PointF(0.0f, 0.0f), &format, &layout);
        total += layout.Width;
        if (i + 1 < text.size()) total += tracking;
    }
    return total;
}

void DrawTrackedText(Graphics& g, const std::wstring& text, float x, float y, float w, float h, float size,
                     UiFont face, const Color& color, float tracking, int align = 0) {
    if (text.empty() || h <= 0.0f) return;
    std::unique_ptr<Font> font = CreateUiFont(face, size);
    if (!font || font->GetLastStatus() != Ok) return;
    StringFormat format(StringFormat::GenericTypographic());
    format.SetAlignment(StringAlignmentNear);
    format.SetLineAlignment(StringAlignmentCenter);
    format.SetFormatFlags(StringFormatFlagsNoWrap);
    format.SetTrimming(StringTrimmingNone);
    SolidBrush brush(color);
    const float total = TrackedTextWidth(g, text, size, face, tracking);
    float cursor = x;
    if (align == 1) cursor = x + (w - total) * 0.5f;
    else if (align == 2) cursor = x + w - total;
    for (size_t i = 0; i < text.size(); ++i) {
        const wchar_t one[2] = {text[i], L'\0'};
        RectF layout(0.0f, 0.0f, 4096.0f, 256.0f);
        format.SetFormatFlags(StringFormatFlagsNoWrap | StringFormatFlagsMeasureTrailingSpaces);
        g.MeasureString(one, 1, font.get(), PointF(0.0f, 0.0f), &format, &layout);
        format.SetFormatFlags(StringFormatFlagsNoWrap);
        g.DrawString(one, 1, font.get(), RectF(cursor, y, layout.Width + 16.0f, h), &format, &brush);
        cursor += layout.Width + tracking;
    }
}

float KeycapWidth(Graphics& g, const std::wstring& text, float font_size, float min_width) {
    return std::max(min_width, TrackedTextWidth(g, text, font_size, UiFont::PoppinsSemiBold, 0.45f) + 12.0f);
}

void DrawKeycap(Graphics& g, const std::wstring& text, float x, float y, float h, float font_size, float min_width = 22.0f) {
    const float w = KeycapWidth(g, text, font_size, min_width);
    FillRounded(g, x, y, w, h, 6.0f, Rgb(kColElevated));
    StrokeRounded(g, x, y, w, h, 6.0f, Hairline(31), 1.0f);
    Pen bottom(Rgb(0x000000, 140), 1.0f);
    g.DrawLine(&bottom, x + 5.0f, y + h - 0.8f, x + w - 5.0f, y + h - 0.8f);
    DrawTrackedText(g, text, x, y, w, h, font_size, UiFont::PoppinsSemiBold, Rgb(kColNeutral), 0.45f, 1);
}

// ---------------------------------------------------------------------------
// Brand lockups (vector version of spindle-icon.svg and spindle-wordmark-white.svg)
// ---------------------------------------------------------------------------

void DrawBrandGlyph(Graphics& g, float x, float y, float size, float alpha = 1.0f) {
    const BYTE glyph_alpha = static_cast<BYTE>(std::lround(255.0f * ToastClamp01(alpha)));
    const GraphicsState state = g.Save();
    g.TranslateTransform(x, y);
    g.ScaleTransform(size / 128.0f, size / 128.0f);
    FillPoly(g, {{44, 28}, {78, 28}, {67, 39}, {46, 39}, {46, 58}, {52, 58}, {41, 69}, {35, 63}, {35, 37}}, Rgb(kColAccent, glyph_alpha));
    FillPoly(g, {{87, 59}, {93, 65}, {93, 91}, {84, 100}, {50, 100}, {61, 89}, {82, 89}, {82, 70}, {76, 70}}, Rgb(kColAccent, glyph_alpha));

    const GraphicsState spindle_state = g.Save();
    g.TranslateTransform(64.0f, 64.0f);
    g.RotateTransform(-45.0f);
    FillPolyHole(g, {{-24, 0}, {-10, -9}, {14, -9}, {50, 0}, {14, 9}, {-10, 9}},
                 {{-5, 0}, {4, -2.6f}, {15, -2.6f}, {23, 0}, {15, 2.6f}, {4, 2.6f}}, Rgb(kColGlow, glyph_alpha));
    FillPoly(g, {{-47, -5}, {-35, -9}, {-28, 0}, {-35, 9}, {-47, 5}, {-40, 0}}, Rgb(kColGlow, glyph_alpha));
    g.Restore(spindle_state);
    g.Restore(state);
}

void DrawBrandIcon(Graphics& g, float x, float y, float size) {
    const GraphicsState state = g.Save();
    g.TranslateTransform(x, y);
    g.ScaleTransform(size / 128.0f, size / 128.0f);

    FillRounded(g, 0.0f, 0.0f, 128.0f, 128.0f, 28.0f, Rgb(kColHover));
    DrawBrandGlyph(g, 0.0f, 0.0f, 128.0f);
    g.Restore(state);
}

void DrawWordmark(Graphics& g, float x, float y, float height) {
    const float s = height / 60.0f;
    const GraphicsState state = g.Save();
    g.TranslateTransform(x, y);
    g.ScaleTransform(s, s);
    auto P = [](float px, float py) { return PointF(px + 8.0f, py + 6.0f); };
    const Color white = Rgb(kColText);
    FillPoly(g, {P(5, 0), P(34, 0), P(29, 10), P(10, 10), P(10, 19), P(29, 19), P(34, 24), P(34, 43), P(29, 48), P(0, 48), P(5, 38), P(24, 38), P(24, 29), P(5, 29), P(0, 24), P(0, 5)}, white);
    FillPolyHole(g, {P(42, 0), P(75, 0), P(75, 29), P(52, 29), P(52, 48), P(42, 48)},
                 {P(52, 10), P(65, 10), P(65, 19), P(52, 19)}, white);
    FillPoly(g, {P(83, 0), P(93, 0), P(93, 17), P(83, 27)}, white);
    FillPoly(g, {P(83, 32), P(93, 22), P(93, 48), P(83, 48)}, white);
    FillPoly(g, {P(101, 0), P(112, 0), P(126, 29), P(126, 0), P(136, 0), P(136, 48), P(125, 48), P(111, 19), P(111, 48), P(101, 48)}, white);
    FillPolyHole(g, {P(145, 0), P(169, 0), P(179, 10), P(179, 38), P(169, 48), P(145, 48)},
                 {P(155, 10), P(155, 38), P(165, 38), P(169, 34), P(169, 14), P(165, 10)}, white);
    FillPoly(g, {P(187, 0), P(197, 0), P(197, 38), P(216, 38), P(216, 48), P(187, 48)}, white);
    FillPoly(g, {P(221, 0), P(252, 0), P(252, 10), P(231, 10), P(231, 19), P(246, 19), P(246, 29), P(231, 29), P(231, 38), P(252, 38), P(252, 48), P(221, 48)}, white);
    g.Restore(state);
}

void DrawFileIcon(Graphics& g, float x, float y, float size, const Color& color) {
    const GraphicsState state = g.Save();
    g.TranslateTransform(x, y);
    g.ScaleTransform(size / 16.0f, size / 16.0f);
    Pen pen(color, 1.35f);
    pen.SetLineJoin(LineJoinRound);
    pen.SetStartCap(LineCapRound);
    pen.SetEndCap(LineCapRound);
    g.DrawLine(&pen, 8.6f, 2.2f, 4.6f, 2.2f);
    g.DrawLine(&pen, 4.6f, 2.2f, 3.3f, 3.5f);
    g.DrawLine(&pen, 3.3f, 3.5f, 3.3f, 12.5f);
    g.DrawLine(&pen, 3.3f, 12.5f, 4.6f, 13.8f);
    g.DrawLine(&pen, 4.6f, 13.8f, 11.4f, 13.8f);
    g.DrawLine(&pen, 11.4f, 13.8f, 12.7f, 12.5f);
    g.DrawLine(&pen, 12.7f, 12.5f, 12.7f, 6.3f);
    g.DrawLine(&pen, 12.7f, 6.3f, 8.6f, 2.2f);
    g.DrawLine(&pen, 8.6f, 2.2f, 8.6f, 6.3f);
    g.DrawLine(&pen, 8.6f, 6.3f, 12.7f, 6.3f);
    g.Restore(state);
}

// ---------------------------------------------------------------------------
// Page helpers
// ---------------------------------------------------------------------------

Color DiamondColorForPage(const UiPage& page) {
    if (page.is_loader) return Rgb(kColNeutral);
    if (page.mod_id.find("freecam") != std::string::npos) return Rgb(kColMagenta);
    if (page.mod_id.find("fps") != std::string::npos) return Rgb(kColGlow);
    return Rgb(kColGlow);
}

std::wstring PageEyebrow(const UiPage& page) {
    if (page.is_loader) return L"SYSTEM / OVERLAY";
    if (page.mod_id.find("fps_unlock") != std::string::npos) return L"MODULE / FPS_UNLOCK";
    if (page.mod_id.find("freecam") != std::string::npos) return L"MODULE / FREECAM";
    std::wstring out = L"MODULE / ";
    for (char c : page.mod_id) {
        if (c >= 'a' && c <= 'z') out.push_back(static_cast<wchar_t>(c - 'a' + 'A'));
        else if ((c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9')) out.push_back(static_cast<wchar_t>(c));
        else out.push_back(L'_');
    }
    return out;
}

void DrawStatCard(Graphics& g, float x, float y, float w, float h, const std::wstring& label,
                  const std::wstring& value, const std::wstring& unit, const std::wstring& sub,
                  const Color& accent, bool text_value = false) {
    FillRounded(g, x, y, w, h, 12.0f, Rgb(kColElevated));
    StrokeRounded(g, x, y, w, h, 12.0f, Hairline(15), 1.0f);
    DrawDiamond(g, x + w - 17.5f, y + 19.5f, 7.0f, Color(192, accent.GetR(), accent.GetG(), accent.GetB()));
    DrawText(g, label, x + 14.0f, y + 11.0f, w - 44.0f, 15.0f, 11.0f, UiFont::CjkRegular, Rgb(kColSecondary));
    const float value_size = text_value ? 19.0f : 24.0f;
    DrawText(g, value, x + 14.0f, y + 29.0f, w - 28.0f, 30.0f, value_size, UiFont::PoppinsSemiBold, Rgb(kColText), 0, false);
    if (!unit.empty()) {
        const float value_w = MeasureTextWidth(g, value, value_size, UiFont::PoppinsSemiBold);
        DrawTrackedText(g, unit, x + 14.0f + value_w + 5.0f, y + 36.0f, 80.0f, 18.0f, 9.0f,
                        UiFont::PoppinsSemiBold, Rgb(kColSecondary), 0.75f, 0);
    }
    if (!sub.empty()) {
        DrawText(g, sub, x + 14.0f, y + 62.0f, w - 30.0f, 15.0f, 10.5f, UiFont::CjkRegular, Rgb(kColSecondary));
    }
}

void DrawRichNoteLine(Graphics& g, const std::wstring& text, float x, float y) {
    const float kSize = 12.0f;
    size_t pos = 0;
    bool bold = false;
    float cursor = x;
    while (pos < text.size()) {
        const size_t marker = text.find(L"**", pos);
        const std::wstring part = text.substr(pos, marker == std::wstring::npos ? std::wstring::npos : marker - pos);
        if (!part.empty()) {
            const UiFont face = bold ? UiFont::CjkBold : UiFont::CjkRegular;
            const Color color = bold ? Rgb(kColNeutral) : Rgb(kColSecondary);
            const float width = MeasureTextWidth(g, part, kSize, face);
            DrawText(g, part, cursor, y, width + 6.0f, 18.0f, kSize, face, color, 0, false);
            cursor += width;
        }
        if (marker == std::wstring::npos) break;
        bold = !bold;
        pos = marker + 2;
    }
}

// ---------------------------------------------------------------------------
// Main panel renderer
// ---------------------------------------------------------------------------

void DrawUiGraphics(Graphics& g, const FrameLayout& layout, uint64_t now_ms, bool toast_active, bool capture_active) {
    (void)now_ms;
    const float W = kDesignW;
    const float H = kDesignH;
    const float mx = layout.mx;
    const float my = layout.my;

    GraphicsPath panel_path;
    RoundRectPath(panel_path, 0.0f, 0.0f, W, H, 16.0f);
    SolidBrush panel_brush(Rgb(kColPanel));
    g.FillPath(&panel_brush, &panel_path);

    g.SetClip(&panel_path);
    SolidBrush sidebar_brush(Rgb(kColCanvas));
    g.FillRectangle(&sidebar_brush, 0.0f, kHeaderH, kSidebarW, kFooterY - kHeaderH);
    SolidBrush footer_brush(Rgb(kColHeaderFooter));
    g.FillRectangle(&footer_brush, 0.0f, kFooterY, W, kFooterH);
    g.ResetClip();

    Pen divider_pen(Hairline(15), 1.0f);
    g.DrawLine(&divider_pen, 0.0f, kHeaderH, W, kHeaderH);
    g.DrawLine(&divider_pen, kSidebarW, kHeaderH, kSidebarW, kFooterY);
    g.DrawLine(&divider_pen, 0.0f, kFooterY, W, kFooterY);

    // ---------------- Header ----------------
    DrawBrandIcon(g, 24.0f, 24.0f, 36.0f);
    const float word_h = 26.0f;
    const float word_w = 268.0f * (word_h / 60.0f);
    const float word_x = 70.0f;
    const float word_y = 21.5f;
    DrawWordmark(g, word_x, word_y, word_h);

    const std::wstring pill_text = L"LOADER";
    const float pill_text_w = TrackedTextWidth(g, pill_text, 9.5f, UiFont::PoppinsSemiBold, 1.15f);
    const float pill_w = 9.0f + 4.0f + 6.0f + pill_text_w + 9.0f;
    const float pill_x = word_x + word_w + 10.0f;
    const float pill_y = word_y + (word_h - 20.0f) * 0.5f;
    FillRounded(g, pill_x, pill_y, pill_w, 20.0f, 10.0f, Rgb(kColAccent, 56));
    StrokeRounded(g, pill_x, pill_y, pill_w, 20.0f, 10.0f, Rgb(kColGlow, 64), 1.0f);
    DrawDiamond(g, pill_x + 9.0f + 2.0f, pill_y + 10.0f, 4.0f, Rgb(kColGlow));
    DrawTrackedText(g, pill_text, pill_x + 9.0f + 4.0f + 6.0f, pill_y, pill_text_w + 8.0f, 20.0f, 9.5f,
                    UiFont::PoppinsSemiBold, Rgb(0x9FE9EA), 1.15f, 0);

    std::wstring runtime_version = Utf8W(g_host.runtime_version);
    std::wstring brand_sub = L"IN-GAME OVERLAY · RUNTIME";
    if (!runtime_version.empty()) brand_sub += L" V" + runtime_version;
    DrawTrackedText(g, brand_sub, 72.0f, 50.0f, 460.0f, 14.0f, 10.0f, UiFont::PoppinsMedium,
                    Rgb(kColSecondary), 1.1f, 0);

    // FPS pill (right aligned).
    const std::wstring fps_num = std::to_wstring(g_present_fps);
    const std::wstring fps_label = L"FPS";
    const float fps_num_w = MeasureTextWidth(g, fps_num, 13.0f, UiFont::PoppinsSemiBold);
    const float fps_label_w = TrackedTextWidth(g, fps_label, 10.0f, UiFont::PoppinsMedium, 0.65f);
    const float fps_pill_w = 10.0f + 6.0f + 7.0f + fps_num_w + 5.0f + fps_label_w + 11.0f;
    const float fps_pill_x = W - 24.0f - fps_pill_w;
    const float fps_pill_y = 16.0f;
    FillRounded(g, fps_pill_x, fps_pill_y, fps_pill_w, 26.0f, 13.0f, Rgb(kColElevated));
    StrokeRounded(g, fps_pill_x, fps_pill_y, fps_pill_w, 26.0f, 13.0f, Hairline(15), 1.0f);
    SolidBrush live_halo(Rgb(kColSuccess, 42));
    g.FillEllipse(&live_halo, fps_pill_x + 10.0f - 3.0f, fps_pill_y + 13.0f - 6.0f, 12.0f, 12.0f);
    SolidBrush live_dot(Rgb(kColSuccess));
    g.FillEllipse(&live_dot, fps_pill_x + 10.0f, fps_pill_y + 13.0f - 3.0f, 6.0f, 6.0f);
    const float fps_text_x = fps_pill_x + 10.0f + 6.0f + 7.0f;
    DrawText(g, fps_num, fps_text_x, fps_pill_y, fps_num_w + 2.0f, 26.0f, 13.0f, UiFont::PoppinsSemiBold, Rgb(kColText), 0, false);
    DrawTrackedText(g, fps_label, fps_text_x + fps_num_w + 5.0f, fps_pill_y, fps_label_w + 6.0f, 26.0f, 10.0f,
                    UiFont::PoppinsMedium, Rgb(kColNeutral), 0.65f, 0);

    // Header hints: [toggle] 打开 / 关闭 · [CTRL] + [HOME] 兜底
    {
        const std::wstring toggle_text = Utf8W(KeyNameFromVk(g_toggle_vk));
        const float w_toggle = KeycapWidth(g, toggle_text, 10.0f, 22.0f);
        const std::wstring open_text = i18n::TrW(g_active_lang, i18n::StrId::HeaderOpenClose);
        const std::wstring sep_text = L"·";
        const std::wstring plus_text = L"+";
        const std::wstring fallback_text = i18n::TrW(g_active_lang, i18n::StrId::HeaderFallback);
        const float w_open = MeasureTextWidth(g, open_text, 11.0f, UiFont::CjkRegular);
        const float w_sep = MeasureTextWidth(g, sep_text, 11.0f, UiFont::CjkRegular);
        const float w_ctrl = KeycapWidth(g, L"CTRL", 10.0f, 22.0f);
        const float w_home = KeycapWidth(g, L"HOME", 10.0f, 22.0f);
        const float w_plus = MeasureTextWidth(g, plus_text, 11.0f, UiFont::CjkRegular);
        const float w_fallback = MeasureTextWidth(g, fallback_text, 11.0f, UiFont::CjkRegular);
        const float total = w_toggle + 6.0f + w_open + 6.0f + w_sep + 6.0f + w_ctrl + 4.0f + w_plus + 4.0f + w_home + 6.0f + w_fallback;
        float x = W - 24.0f - total;
        const float y = 48.0f;
        DrawKeycap(g, toggle_text, x, y, 20.0f, 10.0f, 22.0f);
        x += w_toggle + 6.0f;
        DrawText(g, open_text, x, y, w_open + 4.0f, 20.0f, 11.0f, UiFont::CjkRegular, Rgb(kColSecondary), 0, false);
        x += w_open + 6.0f;
        DrawText(g, sep_text, x, y, w_sep + 4.0f, 20.0f, 11.0f, UiFont::CjkRegular, Rgb(kColSecondary, 150), 0, false);
        x += w_sep + 6.0f;
        DrawKeycap(g, L"CTRL", x, y, 20.0f, 10.0f, 22.0f);
        x += w_ctrl + 4.0f;
        DrawText(g, plus_text, x, y, w_plus + 4.0f, 20.0f, 11.0f, UiFont::CjkRegular, Rgb(kColSecondary), 0, false);
        x += w_plus + 4.0f;
        DrawKeycap(g, L"HOME", x, y, 20.0f, 10.0f, 22.0f);
        x += w_home + 6.0f;
        DrawText(g, fallback_text, x, y, w_fallback + 4.0f, 20.0f, 11.0f, UiFont::CjkRegular, Rgb(kColSecondary), 0, false);
    }

    // ---------------- Sidebar ----------------
    const int page_count = static_cast<int>(g_ui.pages.size());
    {
        const std::wstring modules = L"MODULES";
        const std::wstring count_text = page_count < 10 ? (L"0" + std::to_wstring(page_count)) : std::to_wstring(page_count);
        const float count_w = TrackedTextWidth(g, count_text, 10.5f, UiFont::PoppinsMedium, 0.7f);
        DrawTrackedText(g, modules, 24.0f, 104.0f, 180.0f, 16.0f, 10.5f, UiFont::PoppinsSemiBold, Rgb(kColSecondary), 1.35f, 0);
        DrawTrackedText(g, count_text, 260.0f - count_w - 2.0f, 104.0f, count_w + 4.0f, 16.0f, 10.5f,
                        UiFont::PoppinsMedium, Rgb(kColSecondary, 184), 0.7f, 2);
    }

    const int hover_tab = layout.mouse_inside ? TabAt(mx, my, page_count) : -1;
    for (int i = 0; i < page_count; ++i) {
        const UiPage& page = g_ui.pages[static_cast<size_t>(i)];
        const float top = kTabY0 + static_cast<float>(i) * (kTabH + kTabGap);
        const bool active = i == g_ui.active_page;
        const bool hover = i == hover_tab;
        float tab_x = kTabX;
        float tab_w = kTabW;
        if (active) {
            tab_x -= kTabOutset;
            tab_w += kTabOutset * 2.0f;
            FillRounded(g, tab_x + 2.0f, top + 7.0f, tab_w - 4.0f, kTabH, 12.0f, Rgb(0x000000, 30));
            FillRounded(g, tab_x + 5.0f, top + 11.0f, tab_w - 10.0f, kTabH, 12.0f, Rgb(0x000000, 22));
            FillRounded(g, tab_x, top, tab_w, kTabH, 12.0f, Rgb(kColAccent));
            StrokeRounded(g, tab_x, top, tab_w, kTabH, 12.0f, Hairline(31), 1.0f);
        } else if (hover) {
            FillRounded(g, tab_x, top, tab_w, kTabH, 12.0f, Rgb(kColHover));
            StrokeRounded(g, tab_x, top, tab_w, kTabH, 12.0f, Hairline(28), 1.0f);
        } else {
            FillRounded(g, tab_x, top, tab_w, kTabH, 12.0f, Rgb(kColElevated));
            StrokeRounded(g, tab_x, top, tab_w, kTabH, 12.0f, Hairline(15), 1.0f);
        }
        const float diamond_cx = 39.5f;
        const float diamond_cy = top + kTabH * 0.5f;
        if (active) {
            DrawDiamond(g, diamond_cx, diamond_cy, 15.0f, Rgb(0xFFFFFF, 36));
            DrawDiamond(g, diamond_cx, diamond_cy, 9.0f, Rgb(kColText));
        } else {
            DrawDiamond(g, diamond_cx, diamond_cy, 9.0f, DiamondColorForPage(page));
        }
        const float copy_x = 55.0f;
        DrawText(g, Utf8W(page.title), copy_x, top + 12.0f, 166.0f, 20.0f, 15.0f, UiFont::CjkBold,
                 active ? Rgb(kColText) : Rgb(kColNeutral));
        const std::wstring sub = page.is_loader ? i18n::TrW(g_active_lang, i18n::StrId::LoaderSub) : Utf8W(page.config_file);
        DrawText(g, sub, copy_x, top + 33.0f, 170.0f, 16.0f, 11.0f, UiFont::CjkRegular,
                 active ? Rgb(0xFFFFFF, 184) : Rgb(kColSecondary));
        std::wstring index_text = i + 1 < 10 ? (L"0" + std::to_wstring(i + 1)) : std::to_wstring(i + 1);
        DrawTrackedText(g, index_text, 224.0f, top, 27.0f, kTabH, 10.0f, UiFont::PoppinsMedium,
                        active ? Rgb(0xFFFFFF, 164) : Rgb(kColSecondary), 0.45f, 2);
    }

    // Sidebar runtime card.
    {
        Pen foot_line(Hairline(15), 1.0f);
        g.DrawLine(&foot_line, 20.0f, 615.0f, 264.0f, 615.0f);
        SolidBrush halo(Rgb(kColSuccess, 42));
        g.FillEllipse(&halo, 20.0f - 2.5f, 644.0f - 6.0f, 12.0f, 12.0f);
        SolidBrush dot(Rgb(kColSuccess));
        g.FillEllipse(&dot, 20.0f, 644.0f - 3.5f, 7.0f, 7.0f);
        DrawText(g, L"Spindle Runtime", 37.0f, 629.0f, 220.0f, 16.0f, 12.0f, UiFont::PoppinsSemiBold, Rgb(kColNeutral));
        DrawTrackedText(g, L"D3D11 · OVERLAY READY", 37.0f, 646.0f, 224.0f, 13.0f, 9.5f, UiFont::PoppinsMedium,
                        Rgb(kColSecondary), 0.85f, 0);
    }

    // ---------------- Content ----------------
    if (g_ui.active_page < 0 || g_ui.active_page >= page_count) return;
    const UiPage& page = g_ui.pages[static_cast<size_t>(g_ui.active_page)];

    // File chip first so the title/description width can avoid it.
    const std::wstring file_badge = Utf8W(page.is_loader ? "loader_ui.txt" : page.config_file);
    const float file_text_w = TrackedTextWidth(g, file_badge, 10.0f, UiFont::PoppinsMedium, 0.35f);
    constexpr float kChipPadX = 11.0f;
    constexpr float kChipIconSize = 11.0f;
    constexpr float kChipIconGap = 7.0f;
    const float chip_w = kChipPadX + kChipIconSize + kChipIconGap + file_text_w + kChipPadX;
    const float chip_x = kRowRight - chip_w;
    const float chip_y = 108.0f;
    FillRounded(g, chip_x, chip_y, chip_w, 28.0f, 8.0f, Rgb(kColElevated));
    StrokeRounded(g, chip_x, chip_y, chip_w, 28.0f, 8.0f, Hairline(15), 1.0f);
    DrawFileIcon(g, chip_x + kChipPadX, chip_y + (28.0f - kChipIconSize) * 0.5f, kChipIconSize,
                 Rgb(kColNeutral, 180));
    DrawTrackedText(g, file_badge, chip_x + kChipPadX + kChipIconSize + kChipIconGap, chip_y,
                    file_text_w + 10.0f, 28.0f, 10.0f, UiFont::PoppinsMedium, Rgb(kColNeutral), 0.35f, 0);

    const std::wstring eyebrow = PageEyebrow(page);
    DrawDiamond(g, kContentX + 3.0f, 111.5f, 5.0f, Rgb(kColGlow));
    DrawTrackedText(g, eyebrow, kContentX + 11.0f, 104.0f, 420.0f, 15.0f, 10.0f, UiFont::PoppinsSemiBold,
                    Rgb(kColGlow), 1.25f, 0);
    DrawText(g, Utf8W(page.title), kContentX, 123.0f, chip_x - kContentX - 18.0f, 32.0f, 26.0f, UiFont::CjkBold, Rgb(kColText));
    DrawText(g, Utf8W(page.description), kContentX, 158.0f, chip_x - kContentX - 18.0f, 18.0f, 12.5f,
             UiFont::CjkRegular, Rgb(kColSecondary));

    GraphicsState content_state{};
    bool content_clipped = false;
    if (page.scrollable) {
        content_state = g.Save();
        RectF content_rect(kContentX - 6.0f, kRowY0 - 6.0f, kRowW + 12.0f, kFooterY - kRowY0 - 2.0f);
        g.SetClip(content_rect);
        content_clipped = true;
    }
    const int hover_row = layout.mouse_inside ? RowAt(mx, my, static_cast<int>(page.fields.size())) : -1;
    for (int i = 0; i < static_cast<int>(page.fields.size()); ++i) {
        const UiField& field = page.fields[static_cast<size_t>(i)];
        const float row_y = RowTop(i);
        const bool dragging = g_ui.drag_page == g_ui.active_page && g_ui.drag_field == i;
        const bool capturing = g_ui.capture_page == g_ui.active_page && g_ui.capture_field == i;
        const bool editing = g_ui.edit_page == g_ui.active_page && g_ui.edit_field == i;
        const bool row_active = dragging || capturing || editing;
        const bool row_hover = layout.mouse_inside && (i == hover_row);

        Color row_bg = Rgb(kColElevated);
        Color row_border = Hairline(15);
        if (row_active) {
            row_bg = Rgb(0x0B1C1E);
            row_border = Rgb(0x0B6366);
        } else if (row_hover) {
            row_bg = Rgb(kColHover);
            row_border = Hairline(26);
        }
        FillRounded(g, kContentX, row_y, kRowW, kRowH, 12.0f, row_bg);
        StrokeRounded(g, kContentX, row_y, kRowW, kRowH, 12.0f, row_border, 1.0f);

        const float label_x = kContentX + kRowPadL;
        DrawText(g, Utf8W(field.label), label_x, row_y + 11.0f, 320.0f, 20.0f, 15.0f, UiFont::CjkBold, Rgb(kColText));

        float controls_x = kRowRight - kRowPadR - 100.0f;
        if (IsNumericField(field)) controls_x = kSliderX0;
        else if (field.type == FieldType::String) controls_x = StringBoxRect(row_y).x;
        else if (field.type == FieldType::Language) controls_x = LanguageBoxRect(row_y).x;
        else if (field.type == FieldType::Bool) controls_x = kRowRight - kRowPadR - 120.0f;
        else if (field.type == FieldType::Key) {
            const KeyControlLayout key_layout = KeyControlFor(field, row_y);
            controls_x = key_layout.has_mode ? key_layout.mode.x : key_layout.display.x;
        }
        const float hint_w = std::max(80.0f, controls_x - label_x - 12.0f);
        DrawText(g, Utf8W(field.hint), label_x, row_y + 33.0f, hint_w, 16.0f, 12.0f, UiFont::CjkRegular, Rgb(kColSecondary));

        if (IsNumericField(field)) {
            const float track_y = row_y + 29.0f;
            FillRounded(g, kSliderX0, track_y, kSliderW, 4.0f, 2.0f, Rgb(kColDivider));
            const float fraction = SliderFraction(field);
            const float knob_x = kSliderX0 + fraction * kSliderW;
            const float fill_w = fraction * kSliderW;
            if (fill_w > 0.5f) {
                FillRounded(g, kSliderX0, track_y, std::max(4.0f, fill_w), 4.0f, 2.0f, Rgb(kColAccent));
            }
            const bool slider_hot = row_active || row_hover;
            const float knob_y = row_y + 31.0f;
            if (slider_hot) {
                SolidBrush glow(Rgb(kColGlow, 30));
                g.FillEllipse(&glow, knob_x - 15.0f, knob_y - 15.0f, 30.0f, 30.0f);
            }
            const float ring_r = slider_hot ? 8.5f : 7.5f;
            const float dot_r = slider_hot ? 6.5f : 5.5f;
            SolidBrush ring(slider_hot ? Rgb(kColGlow) : Rgb(kColAccent));
            g.FillEllipse(&ring, knob_x - ring_r, knob_y - ring_r, ring_r * 2.0f, ring_r * 2.0f);
            SolidBrush thumb(Rgb(kColText));
            g.FillEllipse(&thumb, knob_x - dot_r, knob_y - dot_r, dot_r * 2.0f, dot_r * 2.0f);

            const RectBox value_box = ValueBoxRect(row_y);
            const bool value_hover = layout.mouse_inside && value_box.Contains(mx, my);
            const Color value_bg = (editing || value_hover) ? Rgb(kColHover) : Rgb(kColCanvas);
            const Color value_border = editing ? Rgb(kColGlow, 148) : (value_hover ? Rgb(kColGlow, 107) : Hairline(20));
            if (editing) {
                StrokeRounded(g, value_box.x - 1.5f, value_box.y - 1.5f, value_box.w + 3.0f, value_box.h + 3.0f,
                              9.5f, Rgb(kColGlow, 20), 3.0f);
            }
            FillRounded(g, value_box.x, value_box.y, value_box.w, value_box.h, 8.0f, value_bg);
            StrokeRounded(g, value_box.x, value_box.y, value_box.w, value_box.h, 8.0f, value_border, 1.0f);
            if (editing) {
                const std::wstring unit = Utf8W(field.unit);
                const float unit_w = unit.empty() ? 0.0f : MeasureTextWidth(g, unit, 9.5f, UiFont::PoppinsMedium) + 4.0f;
                const float right_edge = value_box.x + value_box.w - 8.0f - unit_w;
                const GraphicsState clip_state = g.Save();
                g.SetClip(RectF(value_box.x + 6.0f, value_box.y + 1.0f, value_box.w - 12.0f - unit_w, value_box.h - 2.0f));
                DrawText(g, Utf8W(g_ui.edit_text), value_box.x + 4.0f, value_box.y, right_edge - (value_box.x + 4.0f), value_box.h,
                         12.5f, UiFont::PoppinsSemiBold, Rgb(kColText), 2, false);
                g.Restore(clip_state);
                Pen caret(Rgb(kColGlow), 1.2f);
                g.DrawLine(&caret, right_edge + 1.5f, value_box.y + 8.0f, right_edge + 1.5f, value_box.y + value_box.h - 8.0f);
                if (!unit.empty()) {
                    DrawText(g, unit, value_box.x, value_box.y, value_box.w - 8.0f, value_box.h, 9.5f,
                             UiFont::PoppinsMedium, Rgb(kColSecondary), 2, false);
                }
            } else {
                DrawText(g, Utf8W(DisplayValue(field)), value_box.x + 8.0f, value_box.y, value_box.w - 16.0f, value_box.h,
                         12.0f, UiFont::PoppinsSemiBold, Rgb(kColText), 2, true);
            }
        } else if (field.type == FieldType::String) {
            const RectBox box = StringBoxRect(row_y);
            const bool box_hover = layout.mouse_inside && box.Contains(mx, my);
            const Color box_bg = (editing || box_hover) ? Rgb(kColHover) : Rgb(kColCanvas);
            const Color box_border = editing ? Rgb(kColGlow, 148) : (box_hover ? Rgb(kColGlow, 107) : Hairline(20));
            if (editing) {
                StrokeRounded(g, box.x - 1.5f, box.y - 1.5f, box.w + 3.0f, box.h + 3.0f, 9.5f, Rgb(kColGlow, 20), 3.0f);
            }
            FillRounded(g, box.x, box.y, box.w, box.h, 8.0f, box_bg);
            StrokeRounded(g, box.x, box.y, box.w, box.h, 8.0f, box_border, 1.0f);
            if (editing) {
                const GraphicsState clip_state = g.Save();
                g.SetClip(RectF(box.x + 6.0f, box.y + 1.0f, box.w - 12.0f, box.h - 2.0f));
                DrawText(g, Utf8W(g_ui.edit_text), box.x + 8.0f, box.y, box.w - 20.0f, box.h, 12.5f,
                         UiFont::CjkRegular, Rgb(kColText), 2, false);
                g.Restore(clip_state);
                Pen caret(Rgb(kColGlow), 1.2f);
                g.DrawLine(&caret, box.x + box.w - 12.0f, box.y + 8.0f, box.x + box.w - 12.0f, box.y + box.h - 8.0f);
            } else {
                DrawText(g, Utf8W(DisplayValue(field)), box.x + 8.0f, box.y, box.w - 16.0f, box.h, 12.0f,
                         UiFont::CjkRegular, Rgb(kColText), 2, true);
            }
        } else if (field.type == FieldType::Language) {
            const RectBox box = LanguageBoxRect(row_y);
            const bool box_hover = layout.mouse_inside && box.Contains(mx, my);
            FillRounded(g, box.x, box.y, box.w, box.h, 8.0f, box_hover ? Rgb(kColHover) : Rgb(kColCanvas));
            StrokeRounded(g, box.x, box.y, box.w, box.h, 8.0f,
                          box_hover ? Rgb(kColGlow, 140) : Hairline(26), 1.0f);
            DrawText(g, Utf8W(DisplayValue(field)), box.x + 12.0f, box.y, box.w - 36.0f, box.h, 12.0f,
                     UiFont::CjkBold, box_hover ? Rgb(kColText) : Rgb(0x9FE9EA), 1, true);
            DrawText(g, L"‹ ›", box.x + box.w - 28.0f, box.y, 20.0f, box.h, 12.5f,
                     UiFont::CjkRegular, Rgb(kColSecondary), 1, false);
        } else if (field.type == FieldType::Bool) {
            const RectBox sw = SwitchRect(row_y);
            const bool hover = layout.mouse_inside && BoolHitBox(row_y).Contains(mx, my);
            DrawText(g, i18n::TrW(g_active_lang, field.bool_value ? i18n::StrId::StateOn : i18n::StrId::StateOff),
                     sw.x - 10.0f - 92.0f, sw.y, 92.0f, sw.h, 11.5f,
                     UiFont::CjkRegular, field.bool_value ? Rgb(0x9FE9EA) : Rgb(kColSecondary), 2);
            FillRounded(g, sw.x, sw.y, sw.w, sw.h, sw.h * 0.5f, field.bool_value ? Rgb(kColAccent) : Rgb(kColDivider));
            StrokeRounded(g, sw.x, sw.y, sw.w, sw.h, sw.h * 0.5f,
                          field.bool_value ? Rgb(kColGlow, 115) : (hover ? Hairline(46) : Hairline(23)), 1.0f);
            const float thumb_cx = sw.x + (field.bool_value ? 32.0f : 12.0f);
            const float thumb_cy = sw.y + sw.h * 0.5f;
            SolidBrush thumb_halo(Rgb(0x000000, 90));
            g.FillEllipse(&thumb_halo, thumb_cx - 8.5f, thumb_cy - 7.5f, 17.0f, 17.0f);
            SolidBrush thumb(field.bool_value ? Rgb(kColText) : Rgb(kColNeutral));
            g.FillEllipse(&thumb, thumb_cx - 8.0f, thumb_cy - 8.0f, 16.0f, 16.0f);
        } else if (field.type == FieldType::Key) {
            const KeyControlLayout key_layout = KeyControlFor(field, row_y);
            if (key_layout.has_mode) {
                const RectBox mode = key_layout.mode;
                FillRounded(g, mode.x, mode.y, mode.w, mode.h, 10.0f, Rgb(kColAccent, 41));
                StrokeRounded(g, mode.x, mode.y, mode.w, mode.h, 10.0f, Rgb(kColGlow, 56), 1.0f);
                const std::wstring mode_text = field.hold_mode ? L"HOLD" : L"TOGGLE";
                DrawTrackedText(g, mode_text, mode.x, mode.y, mode.w, mode.h, 8.5f, UiFont::PoppinsSemiBold,
                                Rgb(0x9FE9EA), 0.65f, 1);
            }
            const RectBox key_box = key_layout.display;
            FillRounded(g, key_box.x, key_box.y, key_box.w, key_box.h, 6.0f, capturing ? Rgb(kColAccent, 56) : Rgb(kColCanvas));
            StrokeRounded(g, key_box.x, key_box.y, key_box.w, key_box.h, 6.0f,
                          capturing ? Rgb(kColGlow, 158) : Hairline(31), 1.0f);
            const std::wstring key_text = capturing ? L"…" : Utf8W(field.key_name);
            DrawTrackedText(g, key_text, key_box.x, key_box.y, key_box.w, key_box.h, 11.0f, UiFont::PoppinsSemiBold,
                            capturing ? Rgb(0xA8F5F2) : Rgb(kColText), 0.8f, 1);
            if (field.hold_mode) {
                FillRounded(g, key_box.x + 11.0f, key_box.y + key_box.h - 5.0f, key_box.w - 22.0f, 2.0f, 1.0f, Rgb(kColText));
            }

            const RectBox button = key_layout.button;
            const bool button_hover = layout.mouse_inside && button.Contains(mx, my);
            if (button_hover || capturing) {
                FillRounded(g, button.x, button.y, button.w, button.h, 8.0f, Rgb(kColAccent, capturing ? 56 : 48));
                StrokeRounded(g, button.x, button.y, button.w, button.h, 8.0f,
                              capturing ? Rgb(kColGlow, 158) : Rgb(kColGlow, 115), 1.0f);
            } else {
                FillRounded(g, button.x, button.y, button.w, button.h, 8.0f, Rgb(kColElevated));
                StrokeRounded(g, button.x, button.y, button.w, button.h, 8.0f, Hairline(15), 1.0f);
            }
            DrawText(g, i18n::TrW(g_active_lang, capturing ? i18n::StrId::KeyPressNew : i18n::StrId::KeyRebind),
                     button.x, button.y, button.w, button.h, 11.5f,
                     UiFont::CjkBold, capturing ? Rgb(0xA8F5F2) : (button_hover ? Rgb(kColText) : Rgb(kColNeutral)), 1);
        }
    }

    if (content_clipped) {
        g.Restore(content_state);
        content_clipped = false;
    }
    const float fields_bottom = page.scrollable
        ? (RowTop(static_cast<int>(page.fields.size())) - kRowGap)
        : (kRowY0 + static_cast<float>(page.fields.size()) * kRowH +
           static_cast<float>(page.fields.size() > 0 ? page.fields.size() - 1 : 0) * kRowGap);
    float notes_y = fields_bottom + 12.0f;
    std::vector<std::wstring> notes;

    if (page.mod_id == "spindle.sample.fps_unlock") {
        const float stats_y = fields_bottom + 14.0f;
        const UiField* fov_field = nullptr;
        for (const UiField& field : page.fields) {
            if (field.key == "fov") {
                fov_field = &field;
                break;
            }
        }
        const float card_gap = 10.0f;
        const float card_w = fov_field != nullptr ? (kRowW - card_gap * 2.0f) / 3.0f : (kRowW - card_gap) * 0.5f;
        const std::wstring target_value = g_game_target_fps >= 0 ? std::to_wstring(g_game_target_fps) : L"—";
        DrawStatCard(g, kContentX, stats_y, card_w, 88.0f, i18n::TrW(g_active_lang, i18n::StrId::StatTargetFps), target_value,
                     g_game_target_fps >= 0 ? L"FPS" : L"", L"Application.targetFrameRate", Rgb(kColGlow));
        DrawStatCard(g, kContentX + card_w + card_gap, stats_y, card_w, 88.0f, i18n::TrW(g_active_lang, i18n::StrId::StatPresentFps),
                     std::to_wstring(g_present_fps), L"FPS", i18n::TrW(g_active_lang, i18n::StrId::StatD3dPresent), Rgb(kColLavender));
        if (fov_field != nullptr) {
            DrawStatCard(g, kContentX + (card_w + card_gap) * 2.0f, stats_y, card_w, 88.0f, i18n::TrW(g_active_lang, i18n::StrId::StatFov),
                         Utf8W(FormatNumberValue(*fov_field)), Utf8W(fov_field->unit),
                         i18n::TrW(g_active_lang, i18n::StrId::StatFovSub), Rgb(kColGlow));
        }
        notes_y = stats_y + 88.0f + 12.0f;
        notes.push_back(i18n::TrW(g_active_lang, i18n::StrId::NoteFps1));
        notes.push_back(i18n::TrW(g_active_lang, i18n::StrId::NoteFps2));
        notes.push_back(i18n::TrW(g_active_lang, i18n::StrId::NoteFps3));
    } else if (page.is_loader) {
        const float stats_y = fields_bottom + 14.0f;
        const float card_w = (kRowW - 20.0f) / 3.0f;
        DrawStatCard(g, kContentX, stats_y, card_w, 88.0f, i18n::TrW(g_active_lang, i18n::StrId::StatLoadedMods), std::to_wstring(g_loaded_mod_count),
                     L"MODS", L"spindle.mod.json", Rgb(kColGlow));
        DrawStatCard(g, kContentX + card_w + 10.0f, stats_y, card_w, 88.0f, i18n::TrW(g_active_lang, i18n::StrId::StatResolution),
                     std::to_wstring(layout.fb_w) + L" × " + std::to_wstring(layout.fb_h), L"",
                     i18n::TrW(g_active_lang, i18n::StrId::StatBackbuffer), Rgb(kColLavender), true);
        DrawStatCard(g, kContentX + (card_w + 10.0f) * 2.0f, stats_y, card_w, 88.0f, i18n::TrW(g_active_lang, i18n::StrId::StatPresentFps),
                     std::to_wstring(g_present_fps), L"FPS", i18n::TrW(g_active_lang, i18n::StrId::StatSharedUi), Rgb(kColMagenta));
        notes_y = stats_y + 88.0f + 12.0f;
        notes.push_back(i18n::TrW(g_active_lang, i18n::StrId::NoteLoader1));
        notes.push_back(i18n::TrW(g_active_lang, i18n::StrId::NoteLoader2));
        notes.push_back(i18n::TrW(g_active_lang, i18n::StrId::NoteLoader3));
    } else if (page.mod_id == "spindle.sample.freecam") {
        notes.push_back(i18n::TrW(g_active_lang, i18n::StrId::NoteFreecam1));
        notes.push_back(i18n::TrW(g_active_lang, i18n::StrId::NoteFreecam2));
    }

    if (!notes.empty()) {
        float line_y = notes_y;
        float note_bottom = notes_y;
        for (const std::wstring& line : notes) {
            DrawRichNoteLine(g, line, kContentX + 12.0f, line_y);
            note_bottom = line_y + 18.0f;
            line_y += 21.0f;
        }
        SolidBrush accent_bar(Rgb(kColAccent));
        g.FillRectangle(&accent_bar, kContentX, notes_y + 1.0f, 2.0f, std::max(18.0f, note_bottom - notes_y - 1.0f));
    }

    // ---------------- Footer ----------------
    {
        const float center_y = kFooterY + kFooterH * 0.5f;
        Color dot_color = Rgb(kColSuccess);
        std::wstring left_text = i18n::TrW(g_active_lang, i18n::StrId::FooterDefault);
        Color left_color = Rgb(kColSecondary);
        if (g_ui.edit_page >= 0) {
            dot_color = Rgb(kColGlow);
            left_text = i18n::TrW(g_active_lang, i18n::StrId::FooterEditing);
            left_color = Rgb(kColNeutral);
        } else if (capture_active) {
            dot_color = Rgb(kColGlow);
            left_text = i18n::TrW(g_active_lang, i18n::StrId::FooterBinding);
            left_color = Rgb(kColGlow);
        } else if (toast_active && !g_ui.toast.empty()) {
            dot_color = Rgb(kColGlow);
            left_text = Utf8W(g_ui.toast);
            left_color = Rgb(kColGlow);
        }
        SolidBrush halo(Color(38, dot_color.GetR(), dot_color.GetG(), dot_color.GetB()));
        g.FillEllipse(&halo, 24.0f - 3.0f, center_y - 6.0f, 12.0f, 12.0f);
        SolidBrush dot(dot_color);
        g.FillEllipse(&dot, 24.0f, center_y - 3.0f, 6.0f, 6.0f);
        DrawText(g, left_text, 38.0f, kFooterY, kSidebarW + 400.0f, kFooterH, 11.0f, UiFont::CjkRegular, left_color);

        const std::wstring tab_label = i18n::TrW(g_active_lang, i18n::StrId::FooterTabSwitch);
        const std::wstring esc_label = i18n::TrW(g_active_lang, i18n::StrId::FooterClose);
        const float w_tab_key = KeycapWidth(g, L"TAB", 10.0f, 22.0f);
        const float w_tab_label = MeasureTextWidth(g, tab_label, 11.0f, UiFont::CjkRegular);
        const float w_sep = MeasureTextWidth(g, L"·", 11.0f, UiFont::CjkRegular);
        const float w_esc_key = KeycapWidth(g, L"ESC", 10.0f, 22.0f);
        const float w_esc_label = MeasureTextWidth(g, esc_label, 11.0f, UiFont::CjkRegular);
        const float total = w_tab_key + 6.0f + w_tab_label + 6.0f + w_sep + 6.0f + w_esc_key + 6.0f + w_esc_label;
        float x = W - 26.0f - total;
        const float key_y = kFooterY + (kFooterH - 20.0f) * 0.5f;
        DrawKeycap(g, L"TAB", x, key_y, 20.0f, 10.0f, 22.0f);
        x += w_tab_key + 6.0f;
        DrawText(g, tab_label, x, kFooterY, w_tab_label + 4.0f, kFooterH, 11.0f, UiFont::CjkRegular, Rgb(kColSecondary), 0, false);
        x += w_tab_label + 6.0f;
        DrawText(g, L"·", x, kFooterY, w_sep + 4.0f, kFooterH, 11.0f, UiFont::CjkRegular, Rgb(kColSecondary, 150), 0, false);
        x += w_sep + 6.0f;
        DrawKeycap(g, L"ESC", x, key_y, 20.0f, 10.0f, 22.0f);
        x += w_esc_key + 6.0f;
        DrawText(g, esc_label, x, kFooterY, w_esc_label + 4.0f, kFooterH, 11.0f, UiFont::CjkRegular, Rgb(kColSecondary), 0, false);
    }

    // Hairline border on top of everything.
    StrokeRounded(g, 0.5f, 0.5f, W - 1.0f, H - 1.0f, 15.5f, Hairline(23), 1.0f);
}

// ---------------------------------------------------------------------------
// D3D11 renderer
// ---------------------------------------------------------------------------

struct Vertex {
    float x, y, u, v;
    float r, g, b, a;
};

constexpr int kVertexCount = 18;

struct SavedD3DState {
    ID3D11RenderTargetView* rtvs[8]{};
    ID3D11DepthStencilView* dsv = nullptr;
    D3D11_VIEWPORT viewports[16]{};
    UINT viewport_count = 0;
    D3D11_RECT scissor_rects[16]{};
    UINT scissor_count = 0;
    ID3D11BlendState* blend = nullptr;
    FLOAT blend_factor[4]{};
    UINT sample_mask = 0xFFFFFFFFu;
    ID3D11RasterizerState* raster = nullptr;
    ID3D11DepthStencilState* depth = nullptr;
    UINT stencil_ref = 0;
    ID3D11InputLayout* input_layout = nullptr;
    D3D11_PRIMITIVE_TOPOLOGY topology = D3D11_PRIMITIVE_TOPOLOGY_UNDEFINED;
    ID3D11Buffer* vb = nullptr;
    UINT vb_stride = 0;
    UINT vb_offset = 0;
    ID3D11Buffer* ib = nullptr;
    DXGI_FORMAT ib_format = DXGI_FORMAT_UNKNOWN;
    UINT ib_offset = 0;
    ID3D11VertexShader* vs = nullptr;
    ID3D11PixelShader* ps = nullptr;
    ID3D11GeometryShader* gs = nullptr;
    ID3D11HullShader* hs = nullptr;
    ID3D11DomainShader* ds = nullptr;
    ID3D11SamplerState* sampler = nullptr;
    ID3D11ShaderResourceView* srv = nullptr;
};

template <typename T>
void SafeRelease(T*& ptr) {
    if (ptr != nullptr) {
        ptr->Release();
        ptr = nullptr;
    }
}

void SaveD3DState(ID3D11DeviceContext* ctx, SavedD3DState& state) {
    ctx->OMGetRenderTargets(8, state.rtvs, &state.dsv);
    ctx->RSGetViewports(&state.viewport_count, nullptr);
    if (state.viewport_count > 16) state.viewport_count = 16;
    if (state.viewport_count > 0) ctx->RSGetViewports(&state.viewport_count, state.viewports);
    state.scissor_count = 16;
    ctx->RSGetScissorRects(&state.scissor_count, state.scissor_rects);
    ctx->OMGetBlendState(&state.blend, state.blend_factor, &state.sample_mask);
    ctx->RSGetState(&state.raster);
    ctx->OMGetDepthStencilState(&state.depth, &state.stencil_ref);
    ctx->IAGetInputLayout(&state.input_layout);
    ctx->IAGetPrimitiveTopology(&state.topology);
    ctx->IAGetVertexBuffers(0, 1, &state.vb, &state.vb_stride, &state.vb_offset);
    ctx->IAGetIndexBuffer(&state.ib, &state.ib_format, &state.ib_offset);
    ctx->VSGetShader(&state.vs, nullptr, nullptr);
    ctx->PSGetShader(&state.ps, nullptr, nullptr);
    ctx->GSGetShader(&state.gs, nullptr, nullptr);
    ctx->HSGetShader(&state.hs, nullptr, nullptr);
    ctx->DSGetShader(&state.ds, nullptr, nullptr);
    ctx->PSGetSamplers(0, 1, &state.sampler);
    ctx->PSGetShaderResources(0, 1, &state.srv);
}

void RestoreD3DState(ID3D11DeviceContext* ctx, SavedD3DState& state) {
    ctx->OMSetRenderTargets(8, state.rtvs, state.dsv);
    if (state.viewport_count > 0) ctx->RSSetViewports(state.viewport_count, state.viewports);
    if (state.scissor_count > 0) ctx->RSSetScissorRects(state.scissor_count, state.scissor_rects);
    ctx->OMSetBlendState(state.blend, state.blend_factor, state.sample_mask);
    ctx->RSSetState(state.raster);
    ctx->OMSetDepthStencilState(state.depth, state.stencil_ref);
    ctx->IASetInputLayout(state.input_layout);
    ctx->IASetPrimitiveTopology(state.topology);
    ctx->IASetVertexBuffers(0, 1, &state.vb, &state.vb_stride, &state.vb_offset);
    ctx->IASetIndexBuffer(state.ib, state.ib_format, state.ib_offset);
    ctx->VSSetShader(state.vs, nullptr, 0);
    ctx->PSSetShader(state.ps, nullptr, 0);
    ctx->GSSetShader(state.gs, nullptr, 0);
    ctx->HSSetShader(state.hs, nullptr, 0);
    ctx->DSSetShader(state.ds, nullptr, 0);
    ctx->PSSetSamplers(0, 1, &state.sampler);
    ctx->PSSetShaderResources(0, 1, &state.srv);

    for (ID3D11RenderTargetView* rtv : state.rtvs) SafeRelease(rtv);
    SafeRelease(state.dsv);
    SafeRelease(state.blend);
    SafeRelease(state.raster);
    SafeRelease(state.depth);
    SafeRelease(state.input_layout);
    SafeRelease(state.vb);
    SafeRelease(state.ib);
    SafeRelease(state.vs);
    SafeRelease(state.ps);
    SafeRelease(state.gs);
    SafeRelease(state.hs);
    SafeRelease(state.ds);
    SafeRelease(state.sampler);
    SafeRelease(state.srv);
    state = SavedD3DState{};
}

struct GfxState {
    ComPtr<ID3D11Device> device;
    ComPtr<ID3D11DeviceContext> context;
    // Deliberately no cached swapchain or back-buffer/RTV here. NVIDIA Smooth
    // Motion (NvPresent64) wraps the game's swapchain and recreates/rotates
    // back buffers during Present and ResizeBuffers; holding an RTV across
    // Present makes DXGI refuse ResizeBuffers and crashes NvPresent64 when the
    // player switches window/display mode. Back buffers are acquired and
    // released inside one Present call instead.

    ComPtr<ID3D11VertexShader> vs;
    ComPtr<ID3D11PixelShader> ps;
    ComPtr<ID3D11InputLayout> input_layout;
    ComPtr<ID3D11BlendState> blend;
    ComPtr<ID3D11RasterizerState> raster;
    ComPtr<ID3D11DepthStencilState> depth;
    ComPtr<ID3D11SamplerState> sampler;
    ComPtr<ID3D11SamplerState> cursor_sampler;
    ComPtr<ID3D11Buffer> vb;
    ComPtr<ID3D11Texture2D> white_tex;
    ComPtr<ID3D11ShaderResourceView> white_srv;
    ComPtr<ID3D11Texture2D> cursor_tex;
    ComPtr<ID3D11ShaderResourceView> cursor_srv;
    ComPtr<ID3D11Texture2D> panel_tex;
    ComPtr<ID3D11ShaderResourceView> panel_srv;
    UINT panel_tex_w = 0;
    UINT panel_tex_h = 0;
    ComPtr<ID3D11Texture2D> toast_tex;
    ComPtr<ID3D11ShaderResourceView> toast_srv;
    UINT toast_tex_w = 0;
    UINT toast_tex_h = 0;
    // Game swapchains are commonly DXGI_FORMAT_*_UNORM_SRGB. GDI+ works in
    // sRGB-encoded values, so sampling a UNORM texture would get linearized on
    // output a second time and make every dark token look washed out. Select
    // matching sRGB texture formats when the back buffer is sRGB.
    DXGI_FORMAT texture_format = DXGI_FORMAT_B8G8R8A8_UNORM;

    bool shaders_ready = false;
    bool failed = false;
    std::vector<uint8_t> pixels;
};

GfxState g_gfx;
bool IsSrgbFormat(DXGI_FORMAT format) {
    return format == DXGI_FORMAT_R8G8B8A8_UNORM_SRGB || format == DXGI_FORMAT_B8G8R8A8_UNORM_SRGB ||
           format == DXGI_FORMAT_B8G8R8X8_UNORM_SRGB;
}

bool gg_present_logged = false;
bool g_gfx_error_logged = false;
bool g_cursor_texture_attempted = false;
std::atomic<bool> g_present_busy{false};
int g_last_rendered_fps = -1;

bool CompileOverlayShader(const char* source, const char* entry, const char* target, ComPtr<ID3DBlob>& blob) {
    ComPtr<ID3DBlob> errors;
    const HRESULT hr = D3DCompile(source, std::strlen(source), "spindle_overlay.hlsl", nullptr, nullptr,
                                  entry, target, D3DCOMPILE_OPTIMIZATION_LEVEL3, 0, &blob, &errors);
    if (FAILED(hr)) {
        if (errors) {
            Log(SPINDLE_LOG_ERROR, "overlay: shader %s compile failed: %.*s", entry,
                static_cast<int>(errors->GetBufferSize()), static_cast<const char*>(errors->GetBufferPointer()));
        } else {
            Log(SPINDLE_LOG_ERROR, "overlay: shader %s compile failed hr=0x%08lx", entry, hr);
        }
        return false;
    }
    return true;
}

bool CreateOverlayPipeline() {
    static const char kShaderSource[] =
        "struct VSIn { float2 pos : POSITION; float2 uv : TEXCOORD0; float4 color : COLOR0; };\n"
        "struct VSOut { float4 pos : SV_Position; float2 uv : TEXCOORD0; float4 color : COLOR0; };\n"
        "VSOut VSMain(VSIn i) { VSOut o; o.pos = float4(i.pos, 0.0f, 1.0f); o.uv = i.uv; o.color = i.color; return o; }\n"
        "Texture2D uiTex : register(t0);\n"
        "SamplerState uiSamp : register(s0);\n"
        "float4 PSMain(VSOut i) : SV_Target { return uiTex.Sample(uiSamp, i.uv) * i.color; }\n";

    ComPtr<ID3DBlob> vs_blob;
    ComPtr<ID3DBlob> ps_blob;
    if (!CompileOverlayShader(kShaderSource, "VSMain", "vs_5_0", vs_blob)) return false;
    if (!CompileOverlayShader(kShaderSource, "PSMain", "ps_5_0", ps_blob)) return false;

    HRESULT hr = g_gfx.device->CreateVertexShader(vs_blob->GetBufferPointer(), vs_blob->GetBufferSize(), nullptr, &g_gfx.vs);
    if (FAILED(hr)) return false;
    hr = g_gfx.device->CreatePixelShader(ps_blob->GetBufferPointer(), ps_blob->GetBufferSize(), nullptr, &g_gfx.ps);
    if (FAILED(hr)) return false;

    const D3D11_INPUT_ELEMENT_DESC layout_desc[] = {
        {"POSITION", 0, DXGI_FORMAT_R32G32_FLOAT, 0, 0, D3D11_INPUT_PER_VERTEX_DATA, 0},
        {"TEXCOORD", 0, DXGI_FORMAT_R32G32_FLOAT, 0, 8, D3D11_INPUT_PER_VERTEX_DATA, 0},
        {"COLOR", 0, DXGI_FORMAT_R32G32B32A32_FLOAT, 0, 16, D3D11_INPUT_PER_VERTEX_DATA, 0},
    };
    hr = g_gfx.device->CreateInputLayout(layout_desc, ARRAYSIZE(layout_desc), vs_blob->GetBufferPointer(),
                                         vs_blob->GetBufferSize(), &g_gfx.input_layout);
    if (FAILED(hr)) return false;

    D3D11_BLEND_DESC blend_desc{};
    blend_desc.RenderTarget[0].BlendEnable = TRUE;
    blend_desc.RenderTarget[0].SrcBlend = D3D11_BLEND_ONE;
    blend_desc.RenderTarget[0].DestBlend = D3D11_BLEND_INV_SRC_ALPHA;
    blend_desc.RenderTarget[0].BlendOp = D3D11_BLEND_OP_ADD;
    blend_desc.RenderTarget[0].SrcBlendAlpha = D3D11_BLEND_ONE;
    blend_desc.RenderTarget[0].DestBlendAlpha = D3D11_BLEND_INV_SRC_ALPHA;
    blend_desc.RenderTarget[0].BlendOpAlpha = D3D11_BLEND_OP_ADD;
    blend_desc.RenderTarget[0].RenderTargetWriteMask = D3D11_COLOR_WRITE_ENABLE_ALL;
    if (FAILED(g_gfx.device->CreateBlendState(&blend_desc, &g_gfx.blend))) return false;

    D3D11_RASTERIZER_DESC raster_desc{};
    raster_desc.FillMode = D3D11_FILL_SOLID;
    raster_desc.CullMode = D3D11_CULL_NONE;
    raster_desc.DepthClipEnable = FALSE;
    raster_desc.ScissorEnable = FALSE;
    raster_desc.MultisampleEnable = FALSE;
    raster_desc.AntialiasedLineEnable = FALSE;
    if (FAILED(g_gfx.device->CreateRasterizerState(&raster_desc, &g_gfx.raster))) return false;

    D3D11_DEPTH_STENCIL_DESC depth_desc{};
    depth_desc.DepthEnable = FALSE;
    depth_desc.DepthWriteMask = D3D11_DEPTH_WRITE_MASK_ZERO;
    depth_desc.DepthFunc = D3D11_COMPARISON_ALWAYS;
    depth_desc.StencilEnable = FALSE;
    if (FAILED(g_gfx.device->CreateDepthStencilState(&depth_desc, &g_gfx.depth))) return false;

    D3D11_SAMPLER_DESC sampler_desc{};
    sampler_desc.Filter = D3D11_FILTER_MIN_MAG_MIP_POINT;
    sampler_desc.AddressU = D3D11_TEXTURE_ADDRESS_CLAMP;
    sampler_desc.AddressV = D3D11_TEXTURE_ADDRESS_CLAMP;
    sampler_desc.AddressW = D3D11_TEXTURE_ADDRESS_CLAMP;
    sampler_desc.ComparisonFunc = D3D11_COMPARISON_NEVER;
    sampler_desc.MaxLOD = D3D11_FLOAT32_MAX;
    if (FAILED(g_gfx.device->CreateSamplerState(&sampler_desc, &g_gfx.sampler))) return false;
    D3D11_SAMPLER_DESC cursor_sampler_desc = sampler_desc;
    cursor_sampler_desc.Filter = D3D11_FILTER_MIN_MAG_MIP_LINEAR;
    if (FAILED(g_gfx.device->CreateSamplerState(&cursor_sampler_desc, &g_gfx.cursor_sampler))) return false;

    D3D11_BUFFER_DESC vb_desc{};
    vb_desc.ByteWidth = sizeof(Vertex) * kVertexCount;
    vb_desc.Usage = D3D11_USAGE_DYNAMIC;
    vb_desc.BindFlags = D3D11_BIND_VERTEX_BUFFER;
    vb_desc.CPUAccessFlags = D3D11_CPU_ACCESS_WRITE;
    if (FAILED(g_gfx.device->CreateBuffer(&vb_desc, nullptr, &g_gfx.vb))) return false;

    const uint8_t white_pixel[4] = {255, 255, 255, 255};
    D3D11_TEXTURE2D_DESC tex_desc{};
    tex_desc.Width = 1;
    tex_desc.Height = 1;
    tex_desc.MipLevels = 1;
    tex_desc.ArraySize = 1;
    tex_desc.Format = g_gfx.texture_format;
    tex_desc.SampleDesc.Count = 1;
    tex_desc.Usage = D3D11_USAGE_IMMUTABLE;
    tex_desc.BindFlags = D3D11_BIND_SHADER_RESOURCE;
    D3D11_SUBRESOURCE_DATA init{};
    init.pSysMem = white_pixel;
    init.SysMemPitch = 4;
    if (FAILED(g_gfx.device->CreateTexture2D(&tex_desc, &init, &g_gfx.white_tex))) return false;
    if (FAILED(g_gfx.device->CreateShaderResourceView(g_gfx.white_tex.Get(), nullptr, &g_gfx.white_srv))) return false;

    g_gfx.shaders_ready = true;
    return true;
}

bool EnsureOverlayDevice(IDXGISwapChain* swapchain) {
    if (g_gfx.failed) return false;
    if (g_gfx.device == nullptr) {
        if (FAILED(swapchain->GetDevice(__uuidof(ID3D11Device), reinterpret_cast<void**>(g_gfx.device.GetAddressOf())))) {
            g_gfx.failed = true;
            return false;
        }
        DXGI_FORMAT backbuffer_format = DXGI_FORMAT_UNKNOWN;
        ComPtr<ID3D11Texture2D> probe_backbuffer;
        if (SUCCEEDED(swapchain->GetBuffer(0, __uuidof(ID3D11Texture2D), reinterpret_cast<void**>(probe_backbuffer.GetAddressOf()))) &&
            probe_backbuffer != nullptr) {
            D3D11_TEXTURE2D_DESC probe_desc{};
            probe_backbuffer->GetDesc(&probe_desc);
            backbuffer_format = probe_desc.Format;
        }
        g_gfx.texture_format = IsSrgbFormat(backbuffer_format) ? DXGI_FORMAT_B8G8R8A8_UNORM_SRGB : DXGI_FORMAT_B8G8R8A8_UNORM;
        g_gfx.device->GetImmediateContext(&g_gfx.context);
        if (g_gfx.context == nullptr) {
            g_gfx.failed = true;
            return false;
        }
        if (!CreateOverlayPipeline()) {
            g_gfx.failed = true;
            return false;
        }
    }
    return g_gfx.device != nullptr && g_gfx.context != nullptr;
}

// Acquire the swapchain's current back buffer for exactly one frame. The RTV
// is a local object owned by OnBeforePresent and is destroyed before the
// original Present runs, so the game (or NvPresent) can always rotate/resize
// its swapchain between presents and an outstanding view never makes
// IDXGISwapChain::ResizeBuffers fail with DXGI_ERROR_INVALID_CALL.
bool AcquireFrameBackbuffer(IDXGISwapChain* swapchain, ID3D11RenderTargetView** out_rtv, UINT* out_w, UINT* out_h,
                            DXGI_FORMAT* out_format) {
    if (out_rtv == nullptr || out_w == nullptr || out_h == nullptr || out_format == nullptr) return false;
    *out_rtv = nullptr;
    *out_w = 0;
    *out_h = 0;
    *out_format = DXGI_FORMAT_UNKNOWN;
    if (!EnsureOverlayDevice(swapchain)) return false;

    ComPtr<ID3D11Texture2D> backbuffer;
    HRESULT hr = swapchain->GetBuffer(0, __uuidof(ID3D11Texture2D), reinterpret_cast<void**>(backbuffer.GetAddressOf()));
    if (FAILED(hr) || backbuffer == nullptr) {
        if (!g_gfx_error_logged) {
            g_gfx_error_logged = true;
            Log(SPINDLE_LOG_WARN, "overlay: GetBuffer(0) failed hr=0x%08lx", hr);
        }
        return false;
    }
    D3D11_TEXTURE2D_DESC tex_desc{};
    backbuffer->GetDesc(&tex_desc);
    D3D11_RENDER_TARGET_VIEW_DESC rtv_desc{};
    rtv_desc.Format = tex_desc.Format;
    rtv_desc.ViewDimension = D3D11_RTV_DIMENSION_TEXTURE2D;
    hr = g_gfx.device->CreateRenderTargetView(backbuffer.Get(), &rtv_desc, out_rtv);
    if (FAILED(hr) || *out_rtv == nullptr) {
        if (!g_gfx_error_logged) {
            g_gfx_error_logged = true;
            Log(SPINDLE_LOG_WARN, "overlay: CreateRenderTargetView failed hr=0x%08lx", hr);
        }
        return false;
    }
    *out_w = tex_desc.Width;
    *out_h = tex_desc.Height;
    *out_format = tex_desc.Format;
    return true;
}

bool EnsurePanelTexture(UINT width, UINT height) {
    if (g_gfx.panel_tex != nullptr && g_gfx.panel_tex_w == width && g_gfx.panel_tex_h == height) return true;
    g_gfx.panel_srv.Reset();
    g_gfx.panel_tex.Reset();
    g_gfx.panel_tex_w = 0;
    g_gfx.panel_tex_h = 0;
    if (width == 0 || height == 0) return false;
    D3D11_TEXTURE2D_DESC desc{};
    desc.Width = width;
    desc.Height = height;
    desc.MipLevels = 1;
    desc.ArraySize = 1;
    desc.Format = g_gfx.texture_format;
    desc.SampleDesc.Count = 1;
    desc.Usage = D3D11_USAGE_DYNAMIC;
    desc.BindFlags = D3D11_BIND_SHADER_RESOURCE;
    desc.CPUAccessFlags = D3D11_CPU_ACCESS_WRITE;
    HRESULT hr = g_gfx.device->CreateTexture2D(&desc, nullptr, &g_gfx.panel_tex);
    if (FAILED(hr)) {
        Log(SPINDLE_LOG_WARN, "overlay: CreateTexture2D(panel) failed hr=0x%08lx", hr);
        return false;
    }
    hr = g_gfx.device->CreateShaderResourceView(g_gfx.panel_tex.Get(), nullptr, &g_gfx.panel_srv);
    if (FAILED(hr)) {
        Log(SPINDLE_LOG_WARN, "overlay: CreateShaderResourceView(panel) failed hr=0x%08lx", hr);
        g_gfx.panel_tex.Reset();
        return false;
    }
    g_gfx.panel_tex_w = width;
    g_gfx.panel_tex_h = height;
    return true;
}

bool EnsureToastTexture(UINT width, UINT height) {
    if (g_gfx.toast_tex != nullptr && g_gfx.toast_tex_w == width && g_gfx.toast_tex_h == height) return true;
    g_gfx.toast_srv.Reset();
    g_gfx.toast_tex.Reset();
    g_gfx.toast_tex_w = 0;
    g_gfx.toast_tex_h = 0;
    if (width == 0 || height == 0) return false;
    D3D11_TEXTURE2D_DESC desc{};
    desc.Width = width;
    desc.Height = height;
    desc.MipLevels = 1;
    desc.ArraySize = 1;
    desc.Format = g_gfx.texture_format;
    desc.SampleDesc.Count = 1;
    desc.Usage = D3D11_USAGE_DYNAMIC;
    desc.BindFlags = D3D11_BIND_SHADER_RESOURCE;
    desc.CPUAccessFlags = D3D11_CPU_ACCESS_WRITE;
    HRESULT hr = g_gfx.device->CreateTexture2D(&desc, nullptr, &g_gfx.toast_tex);
    if (FAILED(hr)) {
        Log(SPINDLE_LOG_WARN, "overlay: CreateTexture2D(toast) failed hr=0x%08lx", hr);
        return false;
    }
    hr = g_gfx.device->CreateShaderResourceView(g_gfx.toast_tex.Get(), nullptr, &g_gfx.toast_srv);
    if (FAILED(hr)) {
        Log(SPINDLE_LOG_WARN, "overlay: CreateShaderResourceView(toast) failed hr=0x%08lx", hr);
        g_gfx.toast_tex.Reset();
        return false;
    }
    g_gfx.toast_tex_w = width;
    g_gfx.toast_tex_h = height;
    return true;
}

bool RenderPanelBitmap(const FrameLayout& layout, uint64_t now_ms, bool toast_active, bool capture_active) {
    if (!g_gdiplus_ready) return false;
    const UINT pw = static_cast<UINT>(layout.panel_pw);
    const UINT ph = static_cast<UINT>(layout.panel_ph);
    if (pw == 0 || ph == 0 || pw > 8192 || ph > 8192) return false;
    if (!EnsurePanelTexture(pw, ph)) return false;

    const size_t stride = static_cast<size_t>(pw) * 4u;
    g_gfx.pixels.resize(stride * ph);
    // The bitmap wraps a reused buffer; clear it so pixels outside the rounded
    // panel path (and any transparent corners) never keep stale rows from a
    // previous scale or frame.
    std::memset(g_gfx.pixels.data(), 0, g_gfx.pixels.size());
    {
        Bitmap bitmap(static_cast<INT>(pw), static_cast<INT>(ph), static_cast<INT>(stride),
                      PixelFormat32bppPARGB, g_gfx.pixels.data());
        if (bitmap.GetLastStatus() != Ok) return false;
        Graphics graphics(&bitmap);
        if (graphics.GetLastStatus() != Ok) return false;
        graphics.SetSmoothingMode(SmoothingModeAntiAlias);
        graphics.SetTextRenderingHint(TextRenderingHintAntiAliasGridFit);
        graphics.SetPixelOffsetMode(PixelOffsetModeHighQuality);
        graphics.SetCompositingMode(CompositingModeSourceOver);
        graphics.SetInterpolationMode(InterpolationModeHighQualityBilinear);
        graphics.ScaleTransform(layout.scale, layout.scale);
        DrawUiGraphics(graphics, layout, now_ms, toast_active, capture_active);
    }

    D3D11_MAPPED_SUBRESOURCE mapped{};
    HRESULT hr = g_gfx.context->Map(g_gfx.panel_tex.Get(), 0, D3D11_MAP_WRITE_DISCARD, 0, &mapped);
    if (FAILED(hr)) return false;
    for (UINT y = 0; y < ph; ++y) {
        std::memcpy(static_cast<uint8_t*>(mapped.pData) + static_cast<size_t>(y) * mapped.RowPitch,
                    g_gfx.pixels.data() + static_cast<size_t>(y) * stride, stride);
    }
    g_gfx.context->Unmap(g_gfx.panel_tex.Get(), 0);
    return true;
}

bool EnsureCursorTexture() {
    if (g_gfx.cursor_srv != nullptr) return true;
    if (!g_gdiplus_ready || g_gfx.device == nullptr) return false;
    constexpr int kSize = kCursorTextureSize;
    std::vector<uint8_t> pixels(static_cast<size_t>(kSize) * kSize * 4, 0);
    {
        Bitmap bitmap(kSize, kSize, kSize * 4, PixelFormat32bppPARGB, pixels.data());
        if (bitmap.GetLastStatus() != Ok) return false;
        Graphics graphics(&bitmap);
        if (graphics.GetLastStatus() != Ok) return false;
        graphics.SetSmoothingMode(SmoothingModeAntiAlias);
        graphics.SetPixelOffsetMode(PixelOffsetModeHighQuality);
        graphics.ScaleTransform(2.0f, 2.0f);
        PointF points[] = {
            {2.0f, 2.0f}, {2.0f, 26.0f}, {8.0f, 20.0f}, {13.0f, 31.0f},
            {17.5f, 29.0f}, {12.5f, 18.0f}, {21.0f, 18.0f},
        };
        GraphicsPath path;
        path.AddPolygon(points, ARRAYSIZE(points));
        SolidBrush fill(Color(255, 248, 250, 252));
        graphics.FillPath(&fill, &path);
        Pen outline(Color(255, 15, 23, 42), 1.6f);
        outline.SetLineJoin(LineJoinRound);
        graphics.DrawPath(&outline, &path);
    }
    D3D11_TEXTURE2D_DESC desc{};
    desc.Width = kSize;
    desc.Height = kSize;
    desc.MipLevels = 1;
    desc.ArraySize = 1;
    desc.Format = g_gfx.texture_format;
    desc.SampleDesc.Count = 1;
    desc.Usage = D3D11_USAGE_IMMUTABLE;
    desc.BindFlags = D3D11_BIND_SHADER_RESOURCE;
    D3D11_SUBRESOURCE_DATA init{};
    init.pSysMem = pixels.data();
    init.SysMemPitch = kSize * 4;
    if (FAILED(g_gfx.device->CreateTexture2D(&desc, &init, &g_gfx.cursor_tex))) return false;
    if (FAILED(g_gfx.device->CreateShaderResourceView(g_gfx.cursor_tex.Get(), nullptr, &g_gfx.cursor_srv))) return false;
    return true;
}

void BuildQuad(Vertex* out, float x0, float y0, float x1, float y1, float fb_w, float fb_h,
               float r, float g, float b, float a) {
    auto nx = [fb_w](float x) { return (x / fb_w) * 2.0f - 1.0f; };
    auto ny = [fb_h](float y) { return 1.0f - (y / fb_h) * 2.0f; };
    const float l = nx(x0), rr = nx(x1), t = ny(y0), bb = ny(y1);
    const Vertex tl{l, t, 0.0f, 0.0f, r, g, b, a};
    const Vertex tr{rr, t, 1.0f, 0.0f, r, g, b, a};
    const Vertex bl{l, bb, 0.0f, 1.0f, r, g, b, a};
    const Vertex br{rr, bb, 1.0f, 1.0f, r, g, b, a};
    out[0] = tl; out[1] = tr; out[2] = bl;
    out[3] = tr; out[4] = br; out[5] = bl;
}

bool DrawOverlayD3D(const FrameLayout& layout, ID3D11RenderTargetView* frame_rtv, UINT frame_w, UINT frame_h) {
    ID3D11DeviceContext* ctx = g_gfx.context.Get();
    if (ctx == nullptr || frame_rtv == nullptr || g_gfx.panel_srv == nullptr || frame_w == 0 || frame_h == 0) return false;

    Vertex vertices[kVertexCount]{};
    BuildQuad(vertices, 0.0f, 0.0f, static_cast<float>(frame_w), static_cast<float>(frame_h),
              static_cast<float>(frame_w), static_cast<float>(frame_h), 0.0f, 0.0f, 0.0f, 0.46f);
    BuildQuad(vertices + 6, static_cast<float>(layout.panel_px), static_cast<float>(layout.panel_py),
              static_cast<float>(layout.panel_px + layout.panel_pw), static_cast<float>(layout.panel_py + layout.panel_ph),
              static_cast<float>(frame_w), static_cast<float>(frame_h), 1.0f, 1.0f, 1.0f, 1.0f);

    const bool draw_cursor = g_gfx.cursor_srv != nullptr && g_gfx.cursor_sampler != nullptr &&
                             layout.client_w > 0 && layout.client_h > 0;
    if (draw_cursor) {
        const float mouse_px = g_ui.mouse_x * static_cast<float>(frame_w) / static_cast<float>(layout.client_w);
        const float mouse_py = g_ui.mouse_y * static_cast<float>(frame_h) / static_cast<float>(layout.client_h);
        const float display_size = kCursorDesignSize * layout.scale;
        const float hotspot = display_size * (kCursorHotspotTexels / static_cast<float>(kCursorTextureSize));
        BuildQuad(vertices + 12, mouse_px - hotspot, mouse_py - hotspot,
                  mouse_px - hotspot + display_size, mouse_py - hotspot + display_size,
                  static_cast<float>(frame_w), static_cast<float>(frame_h), 1.0f, 1.0f, 1.0f, 1.0f);
    }

    SavedD3DState saved;
    SaveD3DState(ctx, saved);

    D3D11_MAPPED_SUBRESOURCE mapped{};
    if (SUCCEEDED(ctx->Map(g_gfx.vb.Get(), 0, D3D11_MAP_WRITE_DISCARD, 0, &mapped))) {
        std::memcpy(mapped.pData, vertices, sizeof(vertices));
        ctx->Unmap(g_gfx.vb.Get(), 0);
    }

    D3D11_VIEWPORT viewport{};
    viewport.Width = static_cast<float>(frame_w);
    viewport.Height = static_cast<float>(frame_h);
    viewport.MinDepth = 0.0f;
    viewport.MaxDepth = 1.0f;
    ctx->RSSetViewports(1, &viewport);
    ID3D11RenderTargetView* rtv = frame_rtv;
    ctx->OMSetRenderTargets(1, &rtv, nullptr);
    ctx->OMSetBlendState(g_gfx.blend.Get(), nullptr, 0xFFFFFFFFu);
    ctx->OMSetDepthStencilState(g_gfx.depth.Get(), 0);
    ctx->RSSetState(g_gfx.raster.Get());
    ctx->IASetInputLayout(g_gfx.input_layout.Get());
    UINT stride = sizeof(Vertex);
    UINT offset = 0;
    ID3D11Buffer* vb = g_gfx.vb.Get();
    ctx->IASetVertexBuffers(0, 1, &vb, &stride, &offset);
    ctx->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    ctx->VSSetShader(g_gfx.vs.Get(), nullptr, 0);
    ctx->PSSetShader(g_gfx.ps.Get(), nullptr, 0);
    ctx->GSSetShader(nullptr, nullptr, 0);
    ctx->HSSetShader(nullptr, nullptr, 0);
    ctx->DSSetShader(nullptr, nullptr, 0);
    ID3D11SamplerState* sampler = g_gfx.sampler.Get();
    ctx->PSSetSamplers(0, 1, &sampler);

    ID3D11ShaderResourceView* srv = g_gfx.white_srv.Get();
    ctx->PSSetShaderResources(0, 1, &srv);
    ctx->Draw(6, 0);

    srv = g_gfx.panel_srv.Get();
    ctx->PSSetShaderResources(0, 1, &srv);
    ctx->Draw(6, 6);

    if (draw_cursor) {
        ID3D11SamplerState* linear_sampler = g_gfx.cursor_sampler.Get();
        ctx->PSSetSamplers(0, 1, &linear_sampler);
        srv = g_gfx.cursor_srv.Get();
        ctx->PSSetShaderResources(0, 1, &srv);
        ctx->Draw(6, 12);
    }

    RestoreD3DState(ctx, saved);
    return true;
}

// ---------------------------------------------------------------------------
// Bind Indicator (top-center transient overlay shown on genshin:game_ready)
// ---------------------------------------------------------------------------

struct IndicatorItem {
    enum class Kind { Icon, Title, Divider, Text, Keycap, Plus, Dot };
    Kind kind;
    std::wstring text;
    float width = 0.0f;
};

constexpr float kIndicatorHeight = 50.0f;
constexpr float kIndicatorPadLeft = 14.0f;
constexpr float kIndicatorPadRight = 18.0f;
constexpr float kIndicatorGap = 11.0f;

std::vector<IndicatorItem> BuildBindIndicatorItems(Graphics& g) {
    std::vector<IndicatorItem> items;
    items.push_back({IndicatorItem::Kind::Icon, L"", 24.0f});
    const std::wstring title = L"SPINDLE READY";
    items.push_back({IndicatorItem::Kind::Title, title, TrackedTextWidth(g, title, 13.0f, UiFont::PoppinsSemiBold, 1.15f)});
    items.push_back({IndicatorItem::Kind::Divider, L"", 1.0f});
    const std::wstring lead = i18n::TrW(g_active_lang, i18n::StrId::IndicatorLead);
    items.push_back({IndicatorItem::Kind::Text, lead, MeasureTextWidth(g, lead, 16.0f, UiFont::CjkRegular)});
    const std::wstring toggle = Utf8W(KeyNameFromVk(g_toggle_vk));
    items.push_back({IndicatorItem::Kind::Keycap, toggle, KeycapWidth(g, toggle, 11.0f, 28.0f)});
    const std::wstring open_text = i18n::TrW(g_active_lang, i18n::StrId::IndicatorOpenMenu);
    items.push_back({IndicatorItem::Kind::Text, open_text, MeasureTextWidth(g, open_text, 16.0f, UiFont::CjkRegular)});
    items.push_back({IndicatorItem::Kind::Dot, L"·", MeasureTextWidth(g, L"·", 16.0f, UiFont::CjkRegular)});
    items.push_back({IndicatorItem::Kind::Keycap, L"CTRL", KeycapWidth(g, L"CTRL", 11.0f, 28.0f)});
    items.push_back({IndicatorItem::Kind::Plus, L"+", MeasureTextWidth(g, L"+", 16.0f, UiFont::CjkRegular)});
    items.push_back({IndicatorItem::Kind::Keycap, L"HOME", KeycapWidth(g, L"HOME", 11.0f, 28.0f)});
    const std::wstring fallback = i18n::TrW(g_active_lang, i18n::StrId::IndicatorFallback);
    items.push_back({IndicatorItem::Kind::Text, fallback, MeasureTextWidth(g, fallback, 16.0f, UiFont::CjkRegular)});
    return items;
}

float BindIndicatorDesignWidth(const std::vector<IndicatorItem>& items) {
    float width = kIndicatorPadLeft + kIndicatorPadRight;
    for (size_t i = 0; i < items.size(); ++i) {
        width += items[i].width;
        if (i + 1 < items.size()) width += kIndicatorGap;
    }
    return width;
}

void DrawBindIndicatorGraphics(Graphics& g, float width) {
    const float H = kIndicatorHeight;
    FillRounded(g, 0.0f, 0.0f, width, H, 12.0f, Rgb(kColPanel));
    StrokeRounded(g, 0.0f, 0.0f, width, H, 12.0f, Hairline(26), 1.0f);
    const std::vector<IndicatorItem> items = BuildBindIndicatorItems(g);
    float x = kIndicatorPadLeft;
    for (size_t i = 0; i < items.size(); ++i) {
        if (i > 0) x += kIndicatorGap;
        const IndicatorItem& item = items[i];
        switch (item.kind) {
            case IndicatorItem::Kind::Icon:
                DrawBrandIcon(g, x, (H - 24.0f) * 0.5f, 24.0f);
                break;
            case IndicatorItem::Kind::Title:
                DrawTrackedText(g, item.text, x, 0.0f, item.width + 8.0f, H, 13.0f, UiFont::PoppinsSemiBold,
                                Rgb(kColGlow), 1.15f, 0);
                break;
            case IndicatorItem::Kind::Divider: {
                SolidBrush divider(Rgb(0xFFFFFF, 31));
                g.FillRectangle(&divider, x, 16.0f, 1.0f, 18.0f);
                break;
            }
            case IndicatorItem::Kind::Text:
                DrawText(g, item.text, x, 0.0f, item.width + 8.0f, H, 16.0f, UiFont::CjkRegular,
                         Rgb(kColNeutral), 0, false);
                break;
            case IndicatorItem::Kind::Keycap:
                DrawKeycap(g, item.text, x, (H - 26.0f) * 0.5f, 26.0f, 11.0f, 28.0f);
                break;
            case IndicatorItem::Kind::Plus:
            case IndicatorItem::Kind::Dot:
                DrawText(g, item.text, x, 0.0f, item.width + 8.0f, H, 16.0f, UiFont::CjkRegular,
                         Rgb(kColSecondary), 0, false);
                break;
        }
        x += item.width;
    }
}

bool RenderBindIndicatorBitmap(UINT fb_w, UINT fb_h, RECT* out_quad) {
    if (!g_gdiplus_ready || out_quad == nullptr) return false;
    float design_w = 0.0f;
    {
        uint8_t dummy[4] = {0, 0, 0, 0};
        Bitmap measure_bitmap(1, 1, 4, PixelFormat32bppPARGB, dummy);
        if (measure_bitmap.GetLastStatus() != Ok) return false;
        Graphics measure_graphics(&measure_bitmap);
        if (measure_graphics.GetLastStatus() != Ok) return false;
        design_w = BindIndicatorDesignWidth(BuildBindIndicatorItems(measure_graphics));
    }
    float scale = static_cast<float>(fb_h) / 1080.0f;
    scale = std::max(0.5f, std::min(scale, 3.0f));
    const UINT pw = static_cast<UINT>(std::lround(design_w * scale));
    const UINT ph = static_cast<UINT>(std::lround(kIndicatorHeight * scale));
    if (pw == 0 || ph == 0 || pw > 8192 || ph > 8192) return false;
    if (!EnsurePanelTexture(pw, ph)) return false;

    const size_t stride = static_cast<size_t>(pw) * 4u;
    g_gfx.pixels.resize(stride * ph);
    std::memset(g_gfx.pixels.data(), 0, g_gfx.pixels.size());
    {
        Bitmap bitmap(static_cast<INT>(pw), static_cast<INT>(ph), static_cast<INT>(stride),
                      PixelFormat32bppPARGB, g_gfx.pixels.data());
        if (bitmap.GetLastStatus() != Ok) return false;
        Graphics graphics(&bitmap);
        if (graphics.GetLastStatus() != Ok) return false;
        graphics.SetSmoothingMode(SmoothingModeAntiAlias);
        graphics.SetTextRenderingHint(TextRenderingHintAntiAliasGridFit);
        graphics.SetPixelOffsetMode(PixelOffsetModeHighQuality);
        graphics.SetCompositingMode(CompositingModeSourceOver);
        graphics.SetInterpolationMode(InterpolationModeHighQualityBilinear);
        graphics.ScaleTransform(scale, scale);
        DrawBindIndicatorGraphics(graphics, design_w);
    }

    D3D11_MAPPED_SUBRESOURCE mapped{};
    HRESULT hr = g_gfx.context->Map(g_gfx.panel_tex.Get(), 0, D3D11_MAP_WRITE_DISCARD, 0, &mapped);
    if (FAILED(hr)) return false;
    for (UINT y = 0; y < ph; ++y) {
        std::memcpy(static_cast<uint8_t*>(mapped.pData) + static_cast<size_t>(y) * mapped.RowPitch,
                    g_gfx.pixels.data() + static_cast<size_t>(y) * stride, stride);
    }
    g_gfx.context->Unmap(g_gfx.panel_tex.Get(), 0);

    const LONG left = static_cast<LONG>((static_cast<INT>(fb_w) - static_cast<INT>(pw)) / 2);
    const LONG top = static_cast<LONG>(std::lround(42.0f * scale));
    out_quad->left = left;
    out_quad->top = top;
    out_quad->right = left + static_cast<LONG>(pw);
    out_quad->bottom = top + static_cast<LONG>(ph);
    return true;
}

// ---------------------------------------------------------------------------
// Right-side feature toggle toast (SVG-styled transient notification)
// ---------------------------------------------------------------------------

struct ToastPalette {
    uint32_t accent = kColGlow;
    uint32_t dark = kColAccent;
};

ToastPalette ToastPaletteFor(ToastSeverity severity) {
    switch (severity) {
        case ToastSeverity::Warn: return {kColWarn, kColWarnDark};
        case ToastSeverity::Error: return {kColPink, kColErrorDark};
        default: return {kColGlow, kColAccent};
    }
}

bool HasWideChar(const std::wstring& text) {
    for (wchar_t c : text) {
        if (c > 0x7F) return true;
    }
    return false;
}

BYTE ToastAlpha(float alpha, BYTE base = 255) {
    return static_cast<BYTE>(std::lround(ToastClamp01(alpha) * static_cast<float>(base)));
}

UiFont ToastFaceFor(const std::wstring& text, bool bold) {
    if (HasWideChar(text)) return bold ? UiFont::CjkBold : UiFont::CjkRegular;
    return bold ? UiFont::PoppinsSemiBold : UiFont::PoppinsMedium;
}

void DrawToastText(Graphics& g, const std::wstring& text, float x, float y, float w, float h, float size,
                   bool bold, const Color& color) {
    DrawText(g, text, x, y, w, h, size, ToastFaceFor(text, bold), color, 0, true);
}

// Draws one compact card in its own local 318x60 coordinate space. Geometry
// follows spindle-multi-toast-demo.html: accent bar, icon tile, title + count
// badge, message + keycap, and a bottom lifetime decay track.
void DrawRightToastGraphics(Graphics& g, const RightToastState& toast, float progress, float alpha) {
    const float W = kRightToastW;
    const float H = kRightToastH;
    const ToastPalette palette = ToastPaletteFor(toast.severity);

    // Card surface: #0E0C0E with a diagonal white sheen. Keep the surface
    // opaque even though the HTML demo used rgba(.94): our sRGB backbuffer
    // blends in linear space, so partial alpha over bright scenes would let
    // game HUD icons glow through the dark card.
    FillRounded(g, 0.5f, 0.5f, W - 1.0f, H - 1.0f, 11.5f, Rgb(kColPanel, ToastAlpha(alpha)));
    {
        GraphicsPath clip_path;
        RoundRectPath(clip_path, 0.5f, 0.5f, W - 1.0f, H - 1.0f, 11.5f);
        const GraphicsState clip_state = g.Save();
        g.SetClip(&clip_path);
        LinearGradientBrush sheen(PointF(0.0f, 0.0f), PointF(W, H),
                                  Color(ToastAlpha(alpha, 10), 255, 255, 255),
                                  Color(0, 255, 255, 255));
        g.FillRectangle(&sheen, 0.0f, 0.0f, W, H);
        g.Restore(clip_state);
    }
    StrokeRounded(g, 0.5f, 0.5f, W - 1.0f, H - 1.0f, 11.5f, Rgb(0xFFFFFF, ToastAlpha(alpha, 20)), 1.0f);

    // Left status accent pill + icon tile.
    FillRounded(g, 10.0f, 14.0f, 3.0f, 32.0f, 1.5f, Rgb(palette.accent, ToastAlpha(alpha)));
    FillRounded(g, 23.0f, 13.0f, 34.0f, 34.0f, 9.0f, Rgb(0x19161A, ToastAlpha(alpha)));
    StrokeRounded(g, 23.0f, 13.0f, 34.0f, 34.0f, 9.0f, Rgb(0xFFFFFF, ToastAlpha(alpha, 15)), 1.0f);
    DrawBrandGlyph(g, 27.0f, 17.0f, 26.0f, alpha);

    const float body_x = 67.0f;
    const float body_right = W - 12.0f;
    const float body_w = body_right - body_x;

    // Title + duplicate count badge (e.g. x2).
    float badge_w = 0.0f;
    std::wstring badge_text;
    if (toast.count > 1) {
        badge_text = L"\u00D7" + std::to_wstring(toast.count);
        badge_w = std::max(24.0f, TrackedTextWidth(g, badge_text, 10.0f, UiFont::PoppinsSemiBold, 0.2f) + 12.0f);
    }
    const float title_max_w = std::max(0.0f, body_w - (badge_w > 0.0f ? badge_w + 6.0f : 0.0f));
    float title_w = 0.0f;
    if (!toast.title.empty()) {
        const float measured = MeasureTextWidth(g, toast.title, 13.0f, ToastFaceFor(toast.title, true));
        title_w = std::min(measured, title_max_w);
        DrawToastText(g, toast.title, body_x, 7.5f, std::max(title_w + 1.0f, 1.0f), 19.0f, 13.0f, true,
                      Rgb(kColText, ToastAlpha(alpha)));
    }
    if (!badge_text.empty()) {
        const float bx = std::max(body_x, std::min(body_x + title_w + 6.0f, body_right - badge_w));
        const float by = 9.5f;
        FillRounded(g, bx, by, badge_w, 15.0f, 7.5f, Rgb(palette.accent, ToastAlpha(alpha, 46)));
        DrawTrackedText(g, badge_text, bx, by, badge_w, 15.0f, 10.0f, UiFont::PoppinsSemiBold,
                        Rgb(palette.accent, ToastAlpha(alpha)), 0.2f, 1);
    }

    // Message row: description followed by an optional keycap.
    const float msg_font = 11.8f;
    float key_w = 0.0f;
    if (!toast.keycap.empty()) {
        key_w = std::max(24.0f, TrackedTextWidth(g, toast.keycap, 10.0f, UiFont::PoppinsSemiBold, 0.45f) + 12.0f);
    }
    const float max_msg_w = std::max(0.0f, body_w - (key_w > 0.0f ? key_w + 5.0f : 0.0f));
    float msg_w = 0.0f;
    if (!toast.message.empty() && max_msg_w > 0.0f) {
        const float measured = MeasureTextWidth(g, toast.message, msg_font, ToastFaceFor(toast.message, false));
        msg_w = std::min(measured, max_msg_w);
        DrawToastText(g, toast.message, body_x, 25.5f, std::max(msg_w + 1.0f, 1.0f), 19.0f, msg_font, false,
                      Rgb(kColSecondary, ToastAlpha(alpha)));
    }
    if (!toast.keycap.empty()) {
        float kx = body_x + (toast.message.empty() ? 0.0f : msg_w + 5.0f);
        if (kx + key_w > body_right) kx = body_right - key_w;
        if (kx < body_x) kx = body_x;
        const float ky = 27.0f;
        FillRounded(g, kx, ky, key_w, 16.0f, 4.0f, Rgb(palette.dark, ToastAlpha(alpha)));
        DrawTrackedText(g, toast.keycap, kx, ky, key_w, 16.0f, 10.0f, UiFont::PoppinsSemiBold,
                        Rgb(kColText, ToastAlpha(alpha)), 0.45f, 1);
    }

    // Bottom lifetime decay track.
    const float track_x = 16.0f;
    const float track_y = H - 5.0f - 2.5f;
    const float track_w = W - 16.0f - 14.0f;
    FillRounded(g, track_x, track_y, track_w, 2.5f, 1.25f, Rgb(0x19161A, ToastAlpha(alpha)));
    const float remaining = ToastClamp01(progress);
    const float progress_w = track_w * remaining;
    if (progress_w > 0.5f) {
        const float radius = std::min(1.25f, progress_w * 0.5f);
        GraphicsPath progress_path;
        RoundRectPath(progress_path, track_x, track_y, progress_w, 2.5f, radius);
        LinearGradientBrush progress_brush(PointF(track_x, 0.0f), PointF(track_x + progress_w, 0.0f),
                                           Rgb(palette.dark, ToastAlpha(alpha)),
                                           Rgb(palette.accent, ToastAlpha(alpha)));
        g.FillPath(&progress_brush, &progress_path);
    }
}

void DrawToastCardAt(Graphics& g, const RightToastState& toast, float x, float y, float scale, float alpha,
                     float progress) {
    if (alpha <= 0.002f) return;
    const GraphicsState state = g.Save();
    g.TranslateTransform(x + kRightToastW * 0.5f, y + kRightToastH * 0.5f);
    g.ScaleTransform(scale, scale);
    g.TranslateTransform(-kRightToastW * 0.5f, -kRightToastH * 0.5f);
    DrawRightToastGraphics(g, toast, progress, alpha);
    g.Restore(state);
}

bool RenderRightToastBitmap(UINT fb_w, UINT fb_h, uint64_t now_ms, RECT* out_quad) {
    if (!g_gdiplus_ready || out_quad == nullptr) return false;
    PruneToastQueueLocked(now_ms);
    if (g_ui.toasts.empty() && g_ui.exiting_toasts.empty()) {
        g_right_toast_until_ms.store(0, std::memory_order_release);
        return false;
    }

    float scale = static_cast<float>(fb_h) / 1080.0f;
    scale = std::max(0.5f, std::min(scale, 3.0f));
    const UINT pw = static_cast<UINT>(std::lround((kRightToastW + kRightToastSlideOut) * scale));
    const UINT ph = static_cast<UINT>(std::lround(kRightToastStackH * scale));
    if (pw == 0 || ph == 0 || pw > 8192 || ph > 8192) return false;
    if (!EnsureToastTexture(pw, ph)) return false;

    const size_t stride = static_cast<size_t>(pw) * 4u;
    g_gfx.pixels.resize(stride * ph);
    std::memset(g_gfx.pixels.data(), 0, g_gfx.pixels.size());
    {
        Bitmap bitmap(static_cast<INT>(pw), static_cast<INT>(ph), static_cast<INT>(stride),
                      PixelFormat32bppPARGB, g_gfx.pixels.data());
        if (bitmap.GetLastStatus() != Ok) return false;
        Graphics graphics(&bitmap);
        if (graphics.GetLastStatus() != Ok) return false;
        graphics.SetSmoothingMode(SmoothingModeAntiAlias);
        graphics.SetTextRenderingHint(TextRenderingHintAntiAliasGridFit);
        graphics.SetPixelOffsetMode(PixelOffsetModeHighQuality);
        graphics.SetCompositingMode(CompositingModeSourceOver);
        graphics.SetInterpolationMode(InterpolationModeHighQualityBilinear);
        graphics.ScaleTransform(scale, scale);

        // Active cards: oldest/top -> newest/bottom. Enter slides in from the
        // right (36px, 0.96 scale, 220ms); duplicates keep their old position
        // and reflow to the bottom slot.
        for (const RightToastState& toast : g_ui.toasts) {
            if (toast.title.empty()) continue;
            const float enter = ToastEaseOutBezier(ToastProgressAt(now_ms, toast.born_ms, kRightToastEnterMs));
            const float x = kRightToastSlideIn * (1.0f - enter);
            const float y = ToastYAt(toast, now_ms);
            const float card_scale = 0.96f + 0.04f * enter;
            DrawToastCardAt(graphics, toast, x, y, card_scale, ToastClamp01(enter), ToastRemainingRatio(toast, now_ms));
        }

        // Exiting cards freeze their old slot and slide out to the right
        // (40px, 0.95 scale, 180ms ease-in) while the rest reflow.
        for (const ExitingToastState& exiting : g_ui.exiting_toasts) {
            const float exit = ToastEaseIn(ToastProgressAt(now_ms, exiting.exit_start_ms, kRightToastExitMs));
            DrawToastCardAt(graphics, exiting.toast, kRightToastSlideOut * exit, exiting.y, 1.0f - 0.05f * exit,
                            1.0f - exit, exiting.progress);
        }
    }

    D3D11_MAPPED_SUBRESOURCE mapped{};
    HRESULT hr = g_gfx.context->Map(g_gfx.toast_tex.Get(), 0, D3D11_MAP_WRITE_DISCARD, 0, &mapped);
    if (FAILED(hr)) return false;
    for (UINT y = 0; y < ph; ++y) {
        std::memcpy(static_cast<uint8_t*>(mapped.pData) + static_cast<size_t>(y) * mapped.RowPitch,
                    g_gfx.pixels.data() + static_cast<size_t>(y) * stride, stride);
    }
    g_gfx.context->Unmap(g_gfx.toast_tex.Get(), 0);

    LONG left = static_cast<LONG>(fb_w) -
                static_cast<LONG>(std::lround((kRightToastRightMargin + kRightToastW) * scale));
    if (left < 0) left = 0;
    LONG top = static_cast<LONG>(fb_h) -
               static_cast<LONG>(std::lround((kRightToastBottomMargin + kRightToastStackH) * scale));
    if (top < 0) top = 0;
    out_quad->left = left;
    out_quad->top = top;
    out_quad->right = left + static_cast<LONG>(pw);
    out_quad->bottom = top + static_cast<LONG>(ph);
    return true;
}



bool DrawTexturedQuadD3D(ID3D11RenderTargetView* frame_rtv, UINT frame_w, UINT frame_h, const RECT& quad,
                         ID3D11ShaderResourceView* srv) {
    ID3D11DeviceContext* ctx = g_gfx.context.Get();
    if (ctx == nullptr || frame_rtv == nullptr || srv == nullptr || frame_w == 0 || frame_h == 0) return false;

    Vertex vertices[kVertexCount]{};
    BuildQuad(vertices, static_cast<float>(quad.left), static_cast<float>(quad.top),
              static_cast<float>(quad.right), static_cast<float>(quad.bottom),
              static_cast<float>(frame_w), static_cast<float>(frame_h), 1.0f, 1.0f, 1.0f, 1.0f);

    SavedD3DState saved;
    SaveD3DState(ctx, saved);
    D3D11_MAPPED_SUBRESOURCE mapped{};
    if (SUCCEEDED(ctx->Map(g_gfx.vb.Get(), 0, D3D11_MAP_WRITE_DISCARD, 0, &mapped))) {
        std::memcpy(mapped.pData, vertices, sizeof(vertices));
        ctx->Unmap(g_gfx.vb.Get(), 0);
    }

    D3D11_VIEWPORT viewport{};
    viewport.Width = static_cast<float>(frame_w);
    viewport.Height = static_cast<float>(frame_h);
    viewport.MinDepth = 0.0f;
    viewport.MaxDepth = 1.0f;
    ctx->RSSetViewports(1, &viewport);
    ID3D11RenderTargetView* rtv = frame_rtv;
    ctx->OMSetRenderTargets(1, &rtv, nullptr);
    ctx->OMSetBlendState(g_gfx.blend.Get(), nullptr, 0xFFFFFFFFu);
    ctx->OMSetDepthStencilState(g_gfx.depth.Get(), 0);
    ctx->RSSetState(g_gfx.raster.Get());
    ctx->IASetInputLayout(g_gfx.input_layout.Get());
    UINT stride = sizeof(Vertex);
    UINT offset = 0;
    ID3D11Buffer* vb = g_gfx.vb.Get();
    ctx->IASetVertexBuffers(0, 1, &vb, &stride, &offset);
    ctx->IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
    ctx->VSSetShader(g_gfx.vs.Get(), nullptr, 0);
    ctx->PSSetShader(g_gfx.ps.Get(), nullptr, 0);
    ctx->GSSetShader(nullptr, nullptr, 0);
    ctx->HSSetShader(nullptr, nullptr, 0);
    ctx->DSSetShader(nullptr, nullptr, 0);
    ID3D11SamplerState* sampler = g_gfx.sampler.Get();
    ctx->PSSetSamplers(0, 1, &sampler);
    ctx->PSSetShaderResources(0, 1, &srv);
    ctx->Draw(6, 0);

    RestoreD3DState(ctx, saved);
    return true;
}

bool DrawIndicatorD3D(ID3D11RenderTargetView* frame_rtv, UINT frame_w, UINT frame_h, const RECT& quad) {
    return DrawTexturedQuadD3D(frame_rtv, frame_w, frame_h, quad, g_gfx.panel_srv.Get());
}

bool DrawToastD3D(ID3D11RenderTargetView* frame_rtv, UINT frame_w, UINT frame_h, const RECT& quad) {
    return DrawTexturedQuadD3D(frame_rtv, frame_w, frame_h, quad, g_gfx.toast_srv.Get());
}

// ---------------------------------------------------------------------------
// UI visibility / present handling
// ---------------------------------------------------------------------------

void ResetGraphicsCacheLocked() {
    // Tear down every cached D3D object while hidden so the game (and
    // NvPresent Smooth Motion) never sees our references during window-mode
    // switches, swapchain recreation, or device resets. The next open lazily
    // rebuilds the pipeline from the current swapchain.
    g_gfx = GfxState{};
    g_gfx_error_logged = false;
    gg_present_logged = false;
    g_cursor_texture_attempted = false;
    g_last_rendered_fps = -1;
    g_hidden_gfx_in_use.store(false, std::memory_order_release);
}

void SetUiVisibleLocked(bool visible) {
    if (g_visible_flag.load(std::memory_order_relaxed) == visible) return;
    if (visible) {
        RefreshPagesLocked();
        g_visible_flag.store(true, std::memory_order_release);
        g_ui.events.clear();
        g_ui.mouse_down = false;
        g_ui.drag_page = -1;
        g_ui.drag_field = -1;
        g_ui.capture_page = -1;
        g_ui.capture_field = -1;
        g_ui.edit_page = -1;
        g_ui.edit_field = -1;
        g_ui.edit_text.clear();
        g_ui.edit_replace = false;
        g_dirty = true;
        POINT cursor{};
        const HWND hwnd = g_hwnd.load(std::memory_order_acquire);
        if (hwnd != nullptr && GetCursorPos(&cursor) && ScreenToClient(hwnd, &cursor)) {
            g_ui.mouse_x = static_cast<float>(cursor.x);
            g_ui.mouse_y = static_cast<float>(cursor.y);
        }
        if (!g_clip_saved && GetClipCursor(&g_saved_clip)) g_clip_saved = true;
        EnsureCursorFree();
        Log(SPINDLE_LOG_INFO, "overlay: opened (toggle=%s, pages=%zu)", KeyNameFromVk(g_toggle_vk).c_str(),
            g_ui.pages.size());
    } else {
        g_visible_flag.store(false, std::memory_order_release);
        g_ui.events.clear();
        g_ui.mouse_down = false;
        g_ui.drag_page = -1;
        g_ui.drag_field = -1;
        g_ui.capture_page = -1;
        g_ui.capture_field = -1;
        g_ui.edit_page = -1;
        g_ui.edit_field = -1;
        g_ui.edit_text.clear();
        g_ui.edit_replace = false;
        if (g_clip_saved) {
            ClipCursor(&g_saved_clip);
            g_clip_saved = false;
        }
        ReleaseCapture();
        g_dirty = true;
        ResetGraphicsCacheLocked();
        Log(SPINDLE_LOG_INFO, "overlay: closed");
    }
    SpindleOverlayVisibilityEvent event{};
    event.struct_size = sizeof(event);
    event.abi_version = SPINDLE_EVENT_ABI_VERSION;
    event.visible = visible ? 1 : 0;
    if (g_host.event_emit != nullptr) {
        g_host.event_emit(SPINDLE_EVENT_OVERLAY_VISIBILITY, &event, sizeof(event));
    }
}

void PollToggleFromPresent() {
    bool modal_active = false;
    {
        std::lock_guard<std::mutex> lock(g_mutex);
        modal_active = g_ui.capture_page >= 0 || g_ui.edit_page >= 0;
    }
    const bool foreground = IsForegroundGameWindow();
    const bool down = foreground && IsKeyDown(g_toggle_vk);
    if (down && !g_toggle_down && !modal_active) {
        std::lock_guard<std::mutex> lock(g_mutex);
        SetUiVisibleLocked(!g_visible_flag.load(std::memory_order_relaxed));
    }
    g_toggle_down = down;

    // Hard-coded emergency chord. It is intentionally not configurable so the
    // overlay can always be summoned even if the primary key is rebound to a
    // conflicting key or forgotten.
    const bool fallback_down = foreground && IsKeyDown(kFallbackModifierVk) && IsKeyDown(kFallbackKeyVk);
    if (fallback_down && !g_fallback_down && !modal_active) {
        {
            std::lock_guard<std::mutex> lock(g_mutex);
            if (!g_visible_flag.load(std::memory_order_relaxed)) {
                SetUiVisibleLocked(true);
            }
            SetToastLocked(i18n::Tr(g_active_lang, i18n::StrId::ToastFallbackActive));
        }
        Log(SPINDLE_LOG_INFO, "overlay: fallback hotkey CTRL+HOME activated");
    }
    g_fallback_down = fallback_down;
}

uint64_t g_fps_window_start_ms = 0;
int g_fps_window_frames = 0;
bool g_fps_changed = false;
uint64_t g_last_present_qpc = 0;
uint64_t g_qpc_frequency = 0;

void UpdateFpsCounter() {
    if (g_qpc_frequency == 0) {
        LARGE_INTEGER frequency{};
        QueryPerformanceFrequency(&frequency);
        g_qpc_frequency = frequency.QuadPart > 0 ? static_cast<uint64_t>(frequency.QuadPart) : 1;
    }
    LARGE_INTEGER counter{};
    QueryPerformanceCounter(&counter);
    const uint64_t now_qpc = static_cast<uint64_t>(counter.QuadPart);
    // Genshin presents twice per rendered frame; the second Present follows the
    // first within ~0.5-1.0 ms. Deduplicate that pair inside a 1.5 ms window
    // (the ceiling of ~666 fps stays above the 360 fps configurable maximum).
    const uint64_t dedupe_ticks = (g_qpc_frequency * 1500u) / 1000000u;
    if (g_last_present_qpc != 0 && now_qpc > g_last_present_qpc &&
        now_qpc - g_last_present_qpc < dedupe_ticks) {
        return;
    }
    g_last_present_qpc = now_qpc;

    const uint64_t now = NowMs();
    if (g_fps_window_start_ms == 0) {
        g_fps_window_start_ms = now;
        g_fps_window_frames = 0;
    }
    ++g_fps_window_frames;
    const uint64_t elapsed = now - g_fps_window_start_ms;
    if (elapsed >= 500) {
        const int fps = static_cast<int>(std::lround(static_cast<double>(g_fps_window_frames) * 1000.0 / static_cast<double>(elapsed)));
        if (fps != g_present_fps) {
            g_present_fps = fps;
            g_fps_changed = true;
        }
        g_fps_window_start_ms = now;
        g_fps_window_frames = 0;
    }
}

void OnBeforePresent(IDXGISwapChain* swapchain) {
    if (!g_initialized || swapchain == nullptr) return;
    try {
        UpdateFpsCounter();

        if (!g_wndproc_installed) {
            DXGI_SWAP_CHAIN_DESC desc{};
            if (SUCCEEDED(swapchain->GetDesc(&desc)) && desc.OutputWindow != nullptr) {
                InstallWindowProc(desc.OutputWindow);
            }
        }

        PollToggleFromPresent();
        const uint64_t now_ms = NowMs();
        const bool overlay_visible = g_visible_flag.load(std::memory_order_acquire);
        const bool indicator_active = now_ms < g_bind_indicator_until_ms.load(std::memory_order_acquire);
        const bool right_toast_active = now_ms < g_right_toast_until_ms.load(std::memory_order_acquire);
        if (!overlay_visible) {
            if (!indicator_active && !right_toast_active) {
                std::lock_guard<std::mutex> lock(g_mutex);
                if (!g_visible_flag.load(std::memory_order_relaxed)) {
                    // Sweep any cards whose deadline elapsed during a frame
                    // stall, then release the transient D3D cache.
                    PruneToastQueueLocked(now_ms);
                    if (g_hidden_gfx_in_use.load(std::memory_order_acquire)) ResetGraphicsCacheLocked();
                }
                return;
            }
            std::lock_guard<std::mutex> lock(g_mutex);
            if (g_visible_flag.load(std::memory_order_relaxed)) return;
            g_hidden_gfx_in_use.store(true, std::memory_order_release);
            ComPtr<ID3D11RenderTargetView> indicator_rtv;
            UINT indicator_w = 0;
            UINT indicator_h = 0;
            DXGI_FORMAT indicator_format = DXGI_FORMAT_UNKNOWN;
            if (!AcquireFrameBackbuffer(swapchain, indicator_rtv.GetAddressOf(), &indicator_w, &indicator_h, &indicator_format)) {
                return;
            }
            if (indicator_active) {
                RECT indicator_quad{};
                if (RenderBindIndicatorBitmap(indicator_w, indicator_h, &indicator_quad)) {
                    DrawIndicatorD3D(indicator_rtv.Get(), indicator_w, indicator_h, indicator_quad);
                }
            }
            if (right_toast_active) {
                RECT toast_quad{};
                if (RenderRightToastBitmap(indicator_w, indicator_h, now_ms, &toast_quad)) {
                    DrawToastD3D(indicator_rtv.Get(), indicator_w, indicator_h, toast_quad);
                }
            }
            indicator_rtv.Reset();
            return;
        }

        // Keep g_gfx access under the same lock used by shutdown/close teardown.
        std::lock_guard<std::mutex> lock(g_mutex);
        if (!g_visible_flag.load(std::memory_order_relaxed)) return;
        EnsureCursorFree();

        ComPtr<ID3D11RenderTargetView> frame_rtv;
        UINT frame_w = 0;
        UINT frame_h = 0;
        DXGI_FORMAT frame_format = DXGI_FORMAT_UNKNOWN;
        if (!AcquireFrameBackbuffer(swapchain, frame_rtv.GetAddressOf(), &frame_w, &frame_h, &frame_format)) {
            if (!g_gfx_error_logged) {
                g_gfx_error_logged = true;
                Log(SPINDLE_LOG_WARN, "overlay: D3D11 backbuffer unavailable; overlay rendering skipped");
            }
            return;
        }
        if (!gg_present_logged) {
            gg_present_logged = true;
            Log(SPINDLE_LOG_INFO, "overlay: rendering overlay %ux%u (format=%u)", frame_w, frame_h,
                static_cast<unsigned>(frame_format));
        }

        if (!g_cursor_texture_attempted) {
            g_cursor_texture_attempted = true;
            if (!EnsureCursorTexture()) {
                Log(SPINDLE_LOG_WARN, "overlay: software cursor texture creation failed");
            }
        }

        RECT client{};
        int client_w = static_cast<int>(frame_w);
        int client_h = static_cast<int>(frame_h);
        const HWND hwnd = g_hwnd.load(std::memory_order_acquire);
        if (hwnd != nullptr && GetClientRect(hwnd, &client)) {
            client_w = client.right - client.left;
            client_h = client.bottom - client.top;
        }

        if (g_game_target_poll_ms == 0 || now_ms >= g_game_target_poll_ms) {
            g_game_target_poll_ms = now_ms + 500;
            int32_t value = -1;
            const int32_t new_value = (g_host.get_game_target_fps != nullptr && g_host.get_game_target_fps(&value))
                                          ? value
                                          : -1;
            if (new_value != g_game_target_fps) {
                g_game_target_fps = new_value;
                g_dirty = true;
            }
        }

        const FrameLayout layout = MakeLayout(static_cast<int>(frame_w), static_cast<int>(frame_h), client_w, client_h);
        ProcessEventsLocked(layout, now_ms);
        if (!g_visible_flag.load(std::memory_order_relaxed)) return;

        if (g_fps_changed) {
            g_fps_changed = false;
            g_dirty = true;
        }
        const bool toast_active = g_ui.toast_until_ms > now_ms;
        if (toast_active != g_ui.toast_was_active) {
            g_ui.toast_was_active = toast_active;
            g_dirty = true;
        }
        const bool capture_active = g_ui.capture_page >= 0;

        const bool needs_bitmap = g_dirty || g_gfx.panel_srv == nullptr ||
                                  g_gfx.panel_tex_w != static_cast<UINT>(layout.panel_pw) ||
                                  g_gfx.panel_tex_h != static_cast<UINT>(layout.panel_ph) ||
                                  g_last_rendered_fps != g_present_fps;
        if (needs_bitmap) {
            if (RenderPanelBitmap(layout, now_ms, toast_active, capture_active)) {
                g_dirty = false;
                g_last_rendered_fps = g_present_fps;
            }
        }
        DrawOverlayD3D(layout, frame_rtv.Get(), frame_w, frame_h);
        const uint64_t render_now = NowMs();
        if (render_now < g_right_toast_until_ms.load(std::memory_order_acquire)) {
            RECT toast_quad{};
            if (RenderRightToastBitmap(frame_w, frame_h, render_now, &toast_quad)) {
                DrawToastD3D(frame_rtv.Get(), frame_w, frame_h, toast_quad);
            }
        }
        // Drop our back-buffer reference before the original Present runs.
        frame_rtv.Reset();
    } catch (...) {
        if (!g_gfx_error_logged) {
            g_gfx_error_logged = true;
            Log(SPINDLE_LOG_WARN, "overlay: unhandled exception while rendering; overlay disabled for this frame");
        }
    }
}

using PresentFn = HRESULT (STDMETHODCALLTYPE*)(IDXGISwapChain*, UINT, UINT);
using Present1Fn = HRESULT (STDMETHODCALLTYPE*)(IDXGISwapChain1*, UINT, UINT, const DXGI_PRESENT_PARAMETERS*);

std::atomic<PresentFn> g_original_present{nullptr};
std::atomic<Present1Fn> g_original_present1{nullptr};
LPVOID g_present_target = nullptr;
LPVOID g_present1_target = nullptr;
bool g_present_hooked = false;
bool g_present1_hooked = false;

// NVIDIA Smooth Motion's NvPresent64 can issue extra Present calls from a
// driver pacer thread. Keep the whole overlay+Present section single-entry:
// extra concurrent/re-entrant Present calls simply pass through untouched
// instead of racing on the game's immediate context and back buffer.
struct PresentBusyReset {
    ~PresentBusyReset() { g_present_busy.store(false, std::memory_order_release); }
};

HRESULT STDMETHODCALLTYPE HookedPresent(IDXGISwapChain* swapchain, UINT sync_interval, UINT flags) {
    const PresentFn original = g_original_present.load(std::memory_order_acquire);
    if (original == nullptr) return E_FAIL;
    bool expected = false;
    if (!g_present_busy.compare_exchange_strong(expected, true, std::memory_order_acq_rel)) {
        return original(swapchain, sync_interval, flags);
    }
    PresentBusyReset busy_reset;
    OnBeforePresent(swapchain);
    return original(swapchain, sync_interval, flags);
}

HRESULT STDMETHODCALLTYPE HookedPresent1(IDXGISwapChain1* swapchain, UINT sync_interval, UINT flags,
                                         const DXGI_PRESENT_PARAMETERS* params) {
    const Present1Fn original = g_original_present1.load(std::memory_order_acquire);
    if (original == nullptr) return E_FAIL;
    bool expected = false;
    if (!g_present_busy.compare_exchange_strong(expected, true, std::memory_order_acq_rel)) {
        return original(swapchain, sync_interval, flags, params);
    }
    PresentBusyReset busy_reset;
    OnBeforePresent(swapchain);
    return original(swapchain, sync_interval, flags, params);
}

bool InstallPresentHook() {
    if (g_host.ensure_minhook != nullptr && !g_host.ensure_minhook()) {
        Log(SPINDLE_LOG_WARN, "overlay: MinHook initialization failed");
        return false;
    }

    HWND dummy_window = CreateWindowExW(0, L"STATIC", L"SpindleOverlayDummy", WS_OVERLAPPEDWINDOW,
                                        0, 0, 64, 64, nullptr, nullptr, GetModuleHandleW(nullptr), nullptr);
    if (dummy_window == nullptr) {
        Log(SPINDLE_LOG_WARN, "overlay: dummy window creation failed error=%lu", GetLastError());
        return false;
    }

    DXGI_SWAP_CHAIN_DESC swap_desc{};
    swap_desc.BufferCount = 1;
    swap_desc.BufferDesc.Width = 64;
    swap_desc.BufferDesc.Height = 64;
    swap_desc.BufferDesc.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    swap_desc.BufferUsage = DXGI_USAGE_RENDER_TARGET_OUTPUT;
    swap_desc.OutputWindow = dummy_window;
    swap_desc.SampleDesc.Count = 1;
    swap_desc.Windowed = TRUE;
    swap_desc.SwapEffect = DXGI_SWAP_EFFECT_DISCARD;

    D3D_FEATURE_LEVEL levels[] = {D3D_FEATURE_LEVEL_11_0, D3D_FEATURE_LEVEL_10_1, D3D_FEATURE_LEVEL_10_0};
    ComPtr<ID3D11Device> device;
    ComPtr<ID3D11DeviceContext> context;
    ComPtr<IDXGISwapChain> swapchain;
    HRESULT hr = D3D11CreateDeviceAndSwapChain(nullptr, D3D_DRIVER_TYPE_HARDWARE, nullptr, 0, levels,
                                               ARRAYSIZE(levels), D3D11_SDK_VERSION, &swap_desc, &swapchain,
                                               &device, nullptr, &context);
    if (FAILED(hr) || swapchain == nullptr) {
        Log(SPINDLE_LOG_WARN, "overlay: D3D11CreateDeviceAndSwapChain failed hr=0x%08lx", hr);
        DestroyWindow(dummy_window);
        return false;
    }

    void** vtable = *reinterpret_cast<void***>(swapchain.Get());
    LPVOID present_address = vtable[8];
    PresentFn original_present = nullptr;
    MH_STATUS status = MH_CreateHook(present_address, reinterpret_cast<LPVOID>(&HookedPresent),
                                     reinterpret_cast<LPVOID*>(&original_present));
    if (status == MH_OK) {
        status = MH_EnableHook(present_address);
        if (status == MH_OK) {
            g_original_present.store(original_present, std::memory_order_release);
            g_present_target = present_address;
            g_present_hooked = true;
        } else {
            MH_RemoveHook(present_address);
            Log(SPINDLE_LOG_WARN, "overlay: MH_EnableHook(Present) failed status=%d", static_cast<int>(status));
        }
    } else {
        Log(SPINDLE_LOG_WARN, "overlay: MH_CreateHook(Present) failed status=%d", static_cast<int>(status));
    }

    ComPtr<IDXGISwapChain1> swapchain1;
    if (SUCCEEDED(swapchain.As(&swapchain1))) {
        void** vtable1 = *reinterpret_cast<void***>(swapchain1.Get());
        LPVOID present1_address = vtable1[22];
        Present1Fn original_present1 = nullptr;
        MH_STATUS status1 = MH_CreateHook(present1_address, reinterpret_cast<LPVOID>(&HookedPresent1),
                                          reinterpret_cast<LPVOID*>(&original_present1));
        if (status1 == MH_OK) {
            status1 = MH_EnableHook(present1_address);
            if (status1 == MH_OK) {
                g_original_present1.store(original_present1, std::memory_order_release);
                g_present1_target = present1_address;
                g_present1_hooked = true;
            } else {
                MH_RemoveHook(present1_address);
                Log(SPINDLE_LOG_WARN, "overlay: MH_EnableHook(Present1) failed status=%d", static_cast<int>(status1));
            }
        } else {
            Log(SPINDLE_LOG_WARN, "overlay: MH_CreateHook(Present1) failed status=%d", static_cast<int>(status1));
        }
    }

    swapchain.Reset();
    context.Reset();
    device.Reset();
    DestroyWindow(dummy_window);

    if (!g_present_hooked && !g_present1_hooked) return false;
    Log(SPINDLE_LOG_INFO, "overlay: present hooks installed (Present=%s Present1=%s)",
        g_present_hooked ? "yes" : "no", g_present1_hooked ? "yes" : "no");
    return true;
}

void RemovePresentHooks() {
    if (g_present1_hooked && g_present1_target != nullptr) {
        MH_DisableHook(g_present1_target);
        MH_RemoveHook(g_present1_target);
        g_present1_hooked = false;
        g_present1_target = nullptr;
        g_original_present1.store(nullptr, std::memory_order_release);
    }
    if (g_present_hooked && g_present_target != nullptr) {
        MH_DisableHook(g_present_target);
        MH_RemoveHook(g_present_target);
        g_present_hooked = false;
        g_present_target = nullptr;
        g_original_present.store(nullptr, std::memory_order_release);
    }
}

}  // namespace

// ---------------------------------------------------------------------------
// Public lifecycle
// ---------------------------------------------------------------------------

bool Initialize(const Host& host) {
    if (g_initialized) return true;
    g_host = host;

    GdiplusStartupInput gdi_input;
    if (GdiplusStartup(&g_gdiplus_token, &gdi_input, nullptr) != Ok) {
        Log(SPINDLE_LOG_WARN, "overlay: GDI+ startup failed");
        return false;
    }
    g_gdiplus_ready = true;
    InitializeUiFonts();

    LoadLoaderConfig();

    const HWND game_window = FindGameWindow();
    if (game_window != nullptr) InstallWindowProc(game_window);

    if (!InstallPresentHook()) {
        Log(SPINDLE_LOG_WARN, "overlay: unable to hook D3D11 Present; loader UI disabled");
        if (g_wndproc_installed) {
            const HWND hwnd = g_hwnd.load(std::memory_order_acquire);
            if (hwnd != nullptr && IsWindow(hwnd)) {
                const LONG_PTR current = GetWindowLongPtrW(hwnd, GWLP_WNDPROC);
                if (current == reinterpret_cast<LONG_PTR>(&OverlayWndProc)) {
                    SetWindowLongPtrW(hwnd, GWLP_WNDPROC, reinterpret_cast<LONG_PTR>(g_prev_wndproc.load(std::memory_order_acquire)));
                }
            }
            g_wndproc_installed = false;
        }
        g_gfx = GfxState{};
        ReleaseUiFonts();
        GdiplusShutdown(g_gdiplus_token);
        g_gdiplus_ready = false;
        return false;
    }

    uid_hide::Host uid_host;
    uid_host.ensure_minhook = host.ensure_minhook;
    uid_host.resolve_symbol = host.resolve_symbol;
    uid_host.log = host.log;
    uid_hide::SetEnabled(g_hide_uid);
    uid_hide::Initialize(uid_host);


    g_initialized = true;
    Log(SPINDLE_LOG_INFO, "overlay: initialized (toggle=%s, scale=%d%%, hide_uid=%d, renderer=D3D11 Present + GDI+, config=%ls)",
        KeyNameFromVk(g_toggle_vk).c_str(), g_ui_scale_percent, g_hide_uid ? 1 : 0, g_host.config_dir.c_str());
    return true;
}

void Shutdown() {
    if (!g_initialized && !g_gdiplus_ready) return;
    if (g_visible_flag.load(std::memory_order_acquire)) {
        std::lock_guard<std::mutex> lock(g_mutex);
        SetUiVisibleLocked(false);
    }
    g_visible_flag.store(false, std::memory_order_release);

    uid_hide::Shutdown();
    RemovePresentHooks();

    if (g_wndproc_installed) {
        const HWND hwnd = g_hwnd.load(std::memory_order_acquire);
        if (hwnd != nullptr && IsWindow(hwnd)) {
            const LONG_PTR current = GetWindowLongPtrW(hwnd, GWLP_WNDPROC);
            if (current == reinterpret_cast<LONG_PTR>(&OverlayWndProc)) {
                SetWindowLongPtrW(hwnd, GWLP_WNDPROC, reinterpret_cast<LONG_PTR>(g_prev_wndproc.load(std::memory_order_acquire)));
            } else {
                Log(SPINDLE_LOG_WARN, "overlay: window proc was re-subclassed; leaving chain intact");
            }
        }
        g_wndproc_installed = false;
        g_hwnd.store(nullptr, std::memory_order_release);
        g_prev_wndproc.store(nullptr, std::memory_order_release);
    }

    {
        std::lock_guard<std::mutex> lock(g_mutex);
        g_ui = UiState{};
        g_gfx = GfxState{};
        g_right_toast_until_ms.store(0, std::memory_order_release);
    }
    if (g_gdiplus_ready) {
        ReleaseUiFonts();
        GdiplusShutdown(g_gdiplus_token);
        g_gdiplus_ready = false;
        g_gdiplus_token = 0;
    }
    g_initialized = false;
    g_fps_window_start_ms = 0;
    g_fps_window_frames = 0;
    g_last_present_qpc = 0;
    g_present_fps = 0;
    g_game_target_fps = -1;
    g_last_rendered_fps = -1;
    g_fps_changed = false;
    g_toggle_down = false;
    g_fallback_down = false;
    g_bind_indicator_until_ms.store(0, std::memory_order_release);
    g_hidden_gfx_in_use.store(false, std::memory_order_release);
    g_bind_indicator_logged = false;
    g_cursor_texture_attempted = false;
    gg_present_logged = false;
    g_gfx_error_logged = false;
    g_present_busy.store(false, std::memory_order_release);
    Log(SPINDLE_LOG_INFO, "overlay: shutdown complete");
}

bool IsInitialized() {
    return g_initialized;
}

void OnGameFrame() {
    uid_hide::OnGameFrame();
}

void OnGameReady() {
    if (!g_initialized) return;
    const uint64_t until = NowMs() + kBindIndicatorMs;
    g_bind_indicator_until_ms.store(until, std::memory_order_release);
    if (!g_bind_indicator_logged) {
        g_bind_indicator_logged = true;
        Log(SPINDLE_LOG_INFO, "overlay: bind indicator armed (toggle=%s, fallback=CTRL+HOME)",
            KeyNameFromVk(g_toggle_vk).c_str());
    }
}

void ShowToast(const char* title, const char* message, const char* keycap,
               int32_t severity, int32_t duration_ms) {
    if (!g_initialized) return;
    const std::string title_utf8 = title != nullptr ? title : "";
    const std::string message_utf8 = message != nullptr ? message : "";
    const std::string keycap_utf8 = keycap != nullptr ? keycap : "";
    const std::wstring wtitle = Utf8W(title_utf8);
    const std::wstring wmessage = Utf8W(message_utf8);
    const std::wstring wkeycap = Utf8W(keycap_utf8);
    ToastSeverity sev = ToastSeverity::Info;
    if (severity == 1) sev = ToastSeverity::Warn;
    else if (severity == 2) sev = ToastSeverity::Error;
    uint64_t duration = kRightToastMs;
    if (duration_ms > 0) {
        duration = static_cast<uint64_t>(std::clamp<int32_t>(duration_ms, 500, 10000));
    }
    size_t visible = 0;
    uint32_t count = 1;
    {
        std::lock_guard<std::mutex> lock(g_mutex);
        if (!g_initialized) return;
        SetRightToastLocked(wtitle, wmessage, wkeycap, sev, duration);
        visible = g_ui.toasts.size();
        if (!g_ui.toasts.empty()) count = g_ui.toasts.back().count;
    }
    Log(SPINDLE_LOG_INFO,
        "overlay: toast title='%s' message='%s' keycap='%s' severity=%d duration=%llu ms visible=%zu count=%u",
        title_utf8.c_str(), message_utf8.c_str(), keycap_utf8.c_str(), severity,
        static_cast<unsigned long long>(duration), visible, count);
}

}  // namespace spindle::overlay
