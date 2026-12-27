#include "uid_hide.hpp"

#include <spindle/spindle.h>

#include <MinHook.h>

#ifndef NOMINMAX
#define NOMINMAX
#endif
#include <windows.h>

#include <atomic>
#include <cstdarg>
#include <cstdint>
#include <cstdio>
#include <cstring>
#include <string>

namespace spindle::uid_hide {
namespace {

// 7.3.0 layout: UnityEngine.UI.Text::m_Text lives at +0xE0 (confirmed from
// Text::get_text / set_text disassembly). Il2CppString stores its int32 length
// at +0x10 and UTF-16 code units at +0x14.
constexpr size_t kTextStringOffset = 0xE0;
constexpr size_t kStringLengthOffset = 0x10;
constexpr size_t kStringCharsOffset = 0x14;
constexpr int kMaxTrackedTexts = 32;
constexpr int kMaxMatchLogs = 16;

struct Host g_host;
std::atomic<bool> g_installed{false};
std::atomic<bool> g_wanted{false};
bool g_applied = false;
DWORD g_main_thread_id = 0;
int g_match_logs = 0;

using PopulateMeshFn = void (*)(void* self, void* vh);
using DisableFn = void (*)(void* self);
using ClearVertexHelperFn = void (*)(void* vh);
using SetVerticesDirtyFn = void (*)(void* self);
using GetObjectNameFn = void* (*)(void* self);

PopulateMeshFn g_original_populate = nullptr;
DisableFn g_original_disable = nullptr;
ClearVertexHelperFn g_clear_vertex_helper = nullptr;
SetVerticesDirtyFn g_set_vertices_dirty = nullptr;
GetObjectNameFn g_get_object_name = nullptr;
void* g_populate_target = nullptr;
void* g_disable_target = nullptr;
bool g_populate_hooked = false;
bool g_disable_hooked = false;

void* g_tracked[kMaxTrackedTexts]{};
int g_tracked_count = 0;

void Log(int32_t level, const char* format, ...) {
    if (g_host.log == nullptr) return;
    char message[512];
    va_list args;
    va_start(args, format);
    _vsnprintf_s(message, sizeof(message), _TRUNCATE, format, args);
    va_end(args);
    g_host.log(level, message);
}

std::string AsciiFromWide(const std::wstring& text) {
    std::string out;
    out.reserve(text.size());
    for (wchar_t c : text) {
        if (c == L'\t' || c == L'\r' || c == L'\n') {
            out.push_back(' ');
        } else if (c >= 0x20 && c < 0x7F) {
            out.push_back(static_cast<char>(c));
        } else {
            out.push_back('?');
        }
    }
    return out;
}

bool ReadString(const void* string_object, std::wstring* out) {
    if (string_object == nullptr || out == nullptr) return false;
    const auto* bytes = static_cast<const uint8_t*>(string_object);
    int32_t length = 0;
    std::memcpy(&length, bytes + kStringLengthOffset, sizeof(length));
    if (length <= 0 || length > 160) return false;
    std::wstring text;
    text.resize(static_cast<size_t>(length));
    std::memcpy(text.data(), bytes + kStringCharsOffset, static_cast<size_t>(length) * sizeof(uint16_t));
    *out = std::move(text);
    return true;
}

bool StartsWithUidPrefix(const std::wstring& text) {
    if (text.size() < 3) return false;
    const wchar_t c0 = text[0] >= L'a' && text[0] <= L'z' ? static_cast<wchar_t>(text[0] - L'a' + L'A') : text[0];
    const wchar_t c1 = text[1] >= L'a' && text[1] <= L'z' ? static_cast<wchar_t>(text[1] - L'a' + L'A') : text[1];
    const wchar_t c2 = text[2] >= L'a' && text[2] <= L'z' ? static_cast<wchar_t>(text[2] - L'a' + L'A') : text[2];
    return c0 == L'U' && c1 == L'I' && c2 == L'D';
}

// The overworld HUD renders the local player id as exactly "UID: 123456789"
// (localized builds keep the Latin UID prefix). Match only that compact shape
// so unrelated labels or chat messages are left alone.
bool IsUidDisplayText(const std::wstring& raw) {
    size_t begin = 0;
    size_t end = raw.size();
    auto is_space = [](wchar_t c) { return c == L' ' || c == L'\t' || c == L'\r' || c == L'\n' || c == 0x00A0; };
    while (begin < end && is_space(raw[begin])) ++begin;
    while (end > begin && is_space(raw[end - 1])) --end;
    if (end - begin < 8) return false;
    std::wstring text = raw.substr(begin, end - begin);
    if (!StartsWithUidPrefix(text)) return false;
    size_t pos = 3;
    while (pos < text.size() && is_space(text[pos])) ++pos;
    if (pos < text.size() && (text[pos] == L':' || text[pos] == 0xFF1A)) {
        ++pos;
        while (pos < text.size() && is_space(text[pos])) ++pos;
    }
    int digits = 0;
    for (; pos < text.size(); ++pos) {
        const wchar_t c = text[pos];
        if (c >= L'0' && c <= L'9') {
            ++digits;
            continue;
        }
        if (is_space(c)) continue;
        return false;
    }
    return digits >= 6 && digits <= 12;
}

void Untrack(void* self) {
    if (self == nullptr) return;
    for (int i = 0; i < g_tracked_count; ++i) {
        if (g_tracked[i] != self) continue;
        for (int j = i + 1; j < g_tracked_count; ++j) g_tracked[j - 1] = g_tracked[j];
        --g_tracked_count;
        g_tracked[g_tracked_count] = nullptr;
        return;
    }
}

bool Track(void* self) {
    if (self == nullptr) return false;
    for (int i = 0; i < g_tracked_count; ++i) {
        if (g_tracked[i] == self) return false;
    }
    if (g_tracked_count < kMaxTrackedTexts) {
        g_tracked[g_tracked_count++] = self;
    } else {
        // Keep the table bounded; the oldest entry is dropped. Its hidden mesh
        // stays suppressed until the Text object disables or rebuilds.
        for (int i = 1; i < kMaxTrackedTexts; ++i) g_tracked[i - 1] = g_tracked[i];
        g_tracked[kMaxTrackedTexts - 1] = self;
    }
    return true;
}

std::wstring RedactDigits(const std::wstring& text) {
    std::wstring masked = text;
    for (wchar_t& c : masked) {
        if (c >= L'0' && c <= L'9') c = L'*';
    }
    return masked;
}

void LogMatch(void* self, const std::wstring& text, bool hidden) {
    if (g_match_logs >= kMaxMatchLogs) return;
    ++g_match_logs;
    std::wstring object_name;
    if (g_get_object_name != nullptr) {
        void* name_string = g_get_object_name(self);
        ReadString(name_string, &object_name);
    }
    // Never write the player's real UID into the loader log.
    const std::string masked_ascii = AsciiFromWide(RedactDigits(text));
    const std::string name_ascii = AsciiFromWide(object_name);
    Log(SPINDLE_LOG_INFO, "uid_hide: matched UID text object=%p name='%s' text='%s' hidden=%d",
        self, name_ascii.c_str(), masked_ascii.c_str(), hidden ? 1 : 0);
}

void HookPopulateMesh(void* self, void* vertex_helper) {
    PopulateMeshFn original = g_original_populate;
    if (self == nullptr) {
        if (original != nullptr) original(self, vertex_helper);
        return;
    }
    void* string_object = nullptr;
    std::memcpy(&string_object, static_cast<const uint8_t*>(self) + kTextStringOffset, sizeof(string_object));
    std::wstring text;
    const bool is_uid = ReadString(string_object, &text) && IsUidDisplayText(text);
    if (!is_uid) {
        Untrack(self);
        if (original != nullptr) original(self, vertex_helper);
        return;
    }
    const bool hidden = g_wanted.load(std::memory_order_acquire);
    if (Track(self)) LogMatch(self, text, hidden);
    if (original != nullptr) original(self, vertex_helper);
    // Graphic.UpdateGeometry calls canvasRenderer.SetMesh(vh.GetMesh()) after
    // OnPopulateMesh returns, so clearing the vertex helper removes the UID
    // glyph mesh without touching layout or any other HUD element.
    if (hidden && g_clear_vertex_helper != nullptr && vertex_helper != nullptr) {
        g_clear_vertex_helper(vertex_helper);
    }
}

void HookTextOnDisable(void* self) {
    Untrack(self);
    if (g_original_disable != nullptr) g_original_disable(self);
}

bool InstallHook(void* target, void* detour, void** original, const char* name) {
    if (target == nullptr) return false;
    MH_STATUS status = MH_CreateHook(target, detour, original);
    if (status != MH_OK) {
        Log(SPINDLE_LOG_WARN, "uid_hide: MH_CreateHook(%s) failed status=%d", name, static_cast<int>(status));
        return false;
    }
    status = MH_EnableHook(target);
    if (status != MH_OK) {
        MH_RemoveHook(target);
        Log(SPINDLE_LOG_WARN, "uid_hide: MH_EnableHook(%s) failed status=%d", name, static_cast<int>(status));
        return false;
    }
    return true;
}

void RemoveHook(void* target, bool* hooked, void** original) {
    if (*hooked && target != nullptr) {
        MH_DisableHook(target);
        MH_RemoveHook(target);
        *hooked = false;
    }
    if (original != nullptr) *original = nullptr;
}

}  // namespace

bool Initialize(const Host& host) {
    if (g_installed.load(std::memory_order_acquire)) return true;
    g_host = host;
    if (g_host.resolve_symbol == nullptr || g_host.ensure_minhook == nullptr) {
        Log(SPINDLE_LOG_WARN, "uid_hide: unavailable (missing host callbacks)");
        return false;
    }

    uintptr_t populate_address = 0;
    uintptr_t disable_address = 0;
    uintptr_t clear_address = 0;
    uintptr_t dirty_address = 0;
    if (!g_host.resolve_symbol("UnityEngine.UI.Text::OnPopulateMesh(UnityEngine.UI.VertexHelper)", &populate_address) ||
        !g_host.resolve_symbol("UnityEngine.UI.Text::OnDisable()", &disable_address)) {
        Log(SPINDLE_LOG_WARN, "uid_hide: UnityEngine.UI.Text targets unavailable; built-in UID hide disabled");
        return false;
    }
    if (!g_host.resolve_symbol("UnityEngine.UI.VertexHelper::Clear()", &clear_address) ||
        !g_host.resolve_symbol("UnityEngine.UI.Graphic::SetVerticesDirty()", &dirty_address)) {
        Log(SPINDLE_LOG_WARN, "uid_hide: helper methods unavailable; built-in UID hide disabled");
        return false;
    }
    uintptr_t name_address = 0;
    if (g_host.resolve_symbol("UnityEngine.Object::get_name()", &name_address)) {
        g_get_object_name = reinterpret_cast<GetObjectNameFn>(name_address);
    }
    g_clear_vertex_helper = reinterpret_cast<ClearVertexHelperFn>(clear_address);
    g_set_vertices_dirty = reinterpret_cast<SetVerticesDirtyFn>(dirty_address);

    if (!g_host.ensure_minhook()) {
        Log(SPINDLE_LOG_WARN, "uid_hide: MinHook initialization failed");
        return false;
    }

    g_populate_target = reinterpret_cast<void*>(populate_address);
    if (!InstallHook(g_populate_target, reinterpret_cast<void*>(&HookPopulateMesh),
                     reinterpret_cast<void**>(&g_original_populate), "Text.OnPopulateMesh")) {
        return false;
    }
    g_populate_hooked = true;

    g_disable_target = reinterpret_cast<void*>(disable_address);
    if (!InstallHook(g_disable_target, reinterpret_cast<void*>(&HookTextOnDisable),
                     reinterpret_cast<void**>(&g_original_disable), "Text.OnDisable")) {
        RemoveHook(g_populate_target, &g_populate_hooked, reinterpret_cast<void**>(&g_original_populate));
        return false;
    }
    g_disable_hooked = true;

    g_main_thread_id = GetCurrentThreadId();
    g_applied = g_wanted.load(std::memory_order_acquire);
    g_tracked_count = 0;
    g_match_logs = 0;
    g_installed.store(true, std::memory_order_release);
    Log(SPINDLE_LOG_INFO, "uid_hide: hooks installed (Text.OnPopulateMesh + Text.OnDisable, enabled=%d)",
        g_wanted.load(std::memory_order_relaxed) ? 1 : 0);
    return true;
}

void Shutdown() {
    if (!g_installed.exchange(false, std::memory_order_acq_rel)) return;
    RemoveHook(g_disable_target, &g_disable_hooked, reinterpret_cast<void**>(&g_original_disable));
    RemoveHook(g_populate_target, &g_populate_hooked, reinterpret_cast<void**>(&g_original_populate));
    g_disable_target = nullptr;
    g_populate_target = nullptr;
    g_clear_vertex_helper = nullptr;
    g_set_vertices_dirty = nullptr;
    g_get_object_name = nullptr;
    g_tracked_count = 0;
    std::memset(g_tracked, 0, sizeof(g_tracked));
    Log(SPINDLE_LOG_INFO, "uid_hide: hooks removed");
}

void SetEnabled(bool enabled) {
    g_wanted.store(enabled, std::memory_order_release);
}

bool IsEnabled() {
    return g_wanted.load(std::memory_order_acquire);
}

bool IsAvailable() {
    return g_installed.load(std::memory_order_acquire);
}

void OnGameFrame() {
    if (!g_installed.load(std::memory_order_acquire)) return;
    if (GetCurrentThreadId() != g_main_thread_id) return;
    const bool target = g_wanted.load(std::memory_order_acquire);
    if (target == g_applied) return;
    g_applied = target;
    SetVerticesDirtyFn mark_dirty = g_set_vertices_dirty;
    if (mark_dirty != nullptr) {
        for (int i = 0; i < g_tracked_count; ++i) {
            if (g_tracked[i] != nullptr) mark_dirty(g_tracked[i]);
        }
    }
    Log(SPINDLE_LOG_INFO, "uid_hide: %s (%d tracked text object(s))",
        target ? "hidden" : "shown", g_tracked_count);
}

}  // namespace spindle::uid_hide
