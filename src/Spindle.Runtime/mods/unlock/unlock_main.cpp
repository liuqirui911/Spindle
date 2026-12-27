#include <spindle/genshin.h>
#include <spindle/spindle.h>

#include <windows.h>

#include "default_config.hpp"

#include <algorithm>
#include <atomic>
#include <cstdarg>
#include <cstdio>
#include <cstring>
#include <iostream>
#include <mutex>
#include <streambuf>
#include <string>
#include <unordered_map>
#include <vector>

#include "unlock_bridge.h"
#include "Config/Config.h"
#include "Core/Hooks.h"
#include "Core/SharedState.h"
#include "Visual/Visual.h"

namespace {
const SpindleModContext* g_context = nullptr;

void EnsureDefaultConfig(const SpindleModContext* context) {
    DWORD error = 0;
    const auto result = spindle::defaults::EnsureConfigFileFromResource(
        reinterpret_cast<const void*>(&EnsureDefaultConfig), context->config_dir,
        L"unlock.txt", spindle::defaults::kDefaultConfigResourceId, &error);
    if (result == spindle::defaults::DefaultConfigResult::Created) {
        unlock_bridge::Log(SPINDLE_LOG_INFO, "unlock: created default config unlock.txt (embedded)");
    } else if (result == spindle::defaults::DefaultConfigResult::Failed) {
        unlock_bridge::Log(SPINDLE_LOG_WARN,
            "unlock: failed to initialize default config unlock.txt (win32=%lu)",
            static_cast<unsigned long>(error));
    }
}
wchar_t g_config_dir[1024] = {};
std::mutex g_resolve_mutex;
std::unordered_map<std::string, uintptr_t> g_resolved;
std::atomic<bool> g_reload_pending{false};
std::atomic<uint32_t> g_frame_reloads{0};
std::mutex g_hook_registry_mutex;
std::vector<SpindleHookHandle> g_hook_handles;

class SpindleLogBuf final : public std::streambuf {
protected:
    int_type overflow(int_type ch) override {
        if (ch == traits_type::eof()) return FlushLine(), traits_type::not_eof(ch);
        const char c = static_cast<char>(ch);
        if (c == '\n') FlushLine();
        else if (m_line.size() < 900) m_line.push_back(c);
        return ch;
    }
    std::streamsize xsputn(const char* s, std::streamsize count) override {
        for (std::streamsize i = 0; i < count; ++i) overflow(traits_type::to_int_type(s[i]));
        return count;
    }
private:
    void FlushLine() {
        if (!m_line.empty()) {
            unlock_bridge::Log(SPINDLE_LOG_INFO, "unlock: %s", m_line.c_str());
            m_line.clear();
        }
    }
    std::string m_line;
};

SpindleLogBuf g_log_buf;
}  // namespace

namespace unlock_bridge {
bool Resolve(const char* target_id, uintptr_t* out_address) {
    if (target_id == nullptr || out_address == nullptr) return false;
    *out_address = 0;
    {
        std::lock_guard<std::mutex> lock(g_resolve_mutex);
        auto it = g_resolved.find(target_id);
        if (it != g_resolved.end()) {
            *out_address = it->second;
            return it->second != 0;
        }
    }
    if (g_context == nullptr || g_context->api == nullptr || g_context->api->resolve_symbol == nullptr) return false;
    uintptr_t address = 0;
    const char* signature = nullptr;
    const int32_t status = g_context->api->resolve_symbol(g_context, target_id, &address, &signature);
    if (status != SPINDLE_OK || address == 0) {
        Log(SPINDLE_LOG_WARN, "unlock: resolve %s failed status=%d", target_id, status);
        return false;  // do not cache failures; a later resolve can retry
    }
    {
        std::lock_guard<std::mutex> lock(g_resolve_mutex);
        g_resolved[target_id] = address;
    }
    *out_address = address;
    return true;
}

void* ResolveTarget(const char* target_id) {
    uintptr_t address = 0;
    return Resolve(target_id, &address) ? reinterpret_cast<void*>(address) : nullptr;
}

void SetConfigDir(const wchar_t* dir) {
    if (dir == nullptr) { g_config_dir[0] = L'\0'; return; }
    wcsncpy_s(g_config_dir, dir, _TRUNCATE);
}

const wchar_t* ConfigDir() { return g_config_dir; }

void Log(int32_t level, const char* fmt, ...) {
    if (g_context == nullptr || g_context->api == nullptr || g_context->api->log == nullptr) return;
    char message[1024];
    va_list args;
    va_start(args, fmt);
    _vsnprintf_s(message, sizeof(message), _TRUNCATE, fmt, args);
    va_end(args);
    g_context->api->log(g_context, level, message);
}

void ShowToggleToast(const char* title, const char* message, bool enabled) {
    if (g_context == nullptr || g_context->api == nullptr || g_context->api->event_emit == nullptr) return;
    SpindleToastEvent event{};
    event.struct_size = sizeof(event);
    event.abi_version = SPINDLE_EVENT_ABI_VERSION;
    event.title = title;
    event.message = message;
    event.keycap = enabled ? "ON" : "OFF";
    event.severity = enabled ? SPINDLE_TOAST_INFO : SPINDLE_TOAST_WARN;
    event.duration_ms = 0;
    g_context->api->event_emit(g_context, SPINDLE_EVENT_TOAST, &event, sizeof(event));
}

namespace {
SpindleHookOptions DefaultHookOptions() {
    // Install disabled; Hooks::Init enables the complete set after every
    // original trampoline has been stored, matching the old all-at-once enable.
    SpindleHookOptions options{};
    options.struct_size = sizeof(options);
    options.flags = 0;
    return options;
}

bool RememberHook(SpindleHookHandle handle, SpindleHookHandle* out_handle) {
    {
        std::lock_guard<std::mutex> lock(g_hook_registry_mutex);
        g_hook_handles.push_back(handle);
    }
    if (out_handle != nullptr) *out_handle = handle;
    return true;
}

bool NeedApi(const char* operation, const char* target) {
    if (g_context == nullptr || g_context->api == nullptr) {
        Log(SPINDLE_LOG_ERROR, "unlock: %s %s skipped: Mod API unavailable", operation,
            target != nullptr ? target : "(null)");
        return false;
    }
    return true;
}

}  // namespace

bool AttachHook(const char* target_id, void* detour, void** out_original,
                const char* label, SpindleHookHandle* out_handle) {
    if (!NeedApi("hook", target_id)) return false;
    if (g_context->api->hook_attach == nullptr) {
        Log(SPINDLE_LOG_ERROR, "unlock: hook_attach API missing for %s", label != nullptr ? label : target_id);
        return false;
    }
    SpindleHookOptions options = DefaultHookOptions();
    SpindleHookHandle handle = 0;
    const int32_t status = g_context->api->hook_attach(g_context, target_id, detour, out_original,
                                                       &options, &handle);
    if (status != SPINDLE_OK || handle == 0) {
        Log(SPINDLE_LOG_WARN, "unlock: hook_attach %s (%s) failed status=%d",
            label != nullptr ? label : target_id, target_id, status);
        return false;
    }
    Log(SPINDLE_LOG_INFO, "unlock: hook_attach %s (%s) handle=%llu",
        label != nullptr ? label : target_id, target_id, static_cast<unsigned long long>(handle));
    return RememberHook(handle, out_handle);
}

bool AttachInstruction(const char* target_id, SpindleInstructionHookCallback callback,
                       const char* label, SpindleHookHandle* out_handle) {
    if (!NeedApi("instruction hook", target_id)) return false;
    if (!SPINDLE_API_HAS(g_context->api, hook_attach_instruction) ||
        g_context->api->hook_attach_instruction == nullptr) {
        Log(SPINDLE_LOG_ERROR, "unlock: hook_attach_instruction API missing for %s",
            label != nullptr ? label : target_id);
        return false;
    }
    SpindleHookOptions options = DefaultHookOptions();
    SpindleHookHandle handle = 0;
    const int32_t status = g_context->api->hook_attach_instruction(g_context, target_id, callback,
                                                                  &options, &handle);
    if (status != SPINDLE_OK || handle == 0) {
        Log(SPINDLE_LOG_WARN, "unlock: hook_attach_instruction %s (%s) failed status=%d",
            label != nullptr ? label : target_id, target_id, status);
        return false;
    }
    Log(SPINDLE_LOG_INFO, "unlock: hook_attach_instruction %s (%s) handle=%llu",
        label != nullptr ? label : target_id, target_id, static_cast<unsigned long long>(handle));
    return RememberHook(handle, out_handle);
}

bool AttachApi(const char* module_name, const char* function_name, void* detour,
               void** out_original, const char* label, SpindleHookHandle* out_handle) {
    if (!NeedApi("api hook", function_name)) return false;
    if (!SPINDLE_API_HAS(g_context->api, hook_attach_api) ||
        g_context->api->hook_attach_api == nullptr) {
        Log(SPINDLE_LOG_ERROR, "unlock: hook_attach_api API missing for %s",
            label != nullptr ? label : function_name);
        return false;
    }
    SpindleHookOptions options = DefaultHookOptions();
    SpindleHookHandle handle = 0;
    const int32_t status = g_context->api->hook_attach_api(g_context, module_name, function_name, detour,
                                                          out_original, &options, &handle);
    if (status != SPINDLE_OK || handle == 0) {
        Log(SPINDLE_LOG_WARN, "unlock: hook_attach_api %s (%s!%s) failed status=%d",
            label != nullptr ? label : function_name, module_name, function_name, status);
        return false;
    }
    Log(SPINDLE_LOG_INFO, "unlock: hook_attach_api %s (%s!%s) handle=%llu",
        label != nullptr ? label : function_name, module_name, function_name,
        static_cast<unsigned long long>(handle));
    return RememberHook(handle, out_handle);
}

bool RemoveHook(SpindleHookHandle handle) {
    if (handle == 0 || g_context == nullptr || g_context->api == nullptr ||
        g_context->api->hook_remove == nullptr) {
        return false;
    }
    const int32_t status = g_context->api->hook_remove(handle);
    {
        std::lock_guard<std::mutex> lock(g_hook_registry_mutex);
        g_hook_handles.erase(std::remove(g_hook_handles.begin(), g_hook_handles.end(), handle),
                             g_hook_handles.end());
    }
    return status == SPINDLE_OK;
}

bool EnableAllHooks() {
    std::vector<SpindleHookHandle> handles;
    {
        std::lock_guard<std::mutex> lock(g_hook_registry_mutex);
        handles = g_hook_handles;
    }
    if (g_context == nullptr || g_context->api == nullptr || g_context->api->hook_enable == nullptr) return false;
    bool ok = true;
    for (const SpindleHookHandle handle : handles) {
        const int32_t status = g_context->api->hook_enable(handle);
        if (status != SPINDLE_OK) {
            Log(SPINDLE_LOG_ERROR, "unlock: hook_enable handle=%llu failed status=%d",
                static_cast<unsigned long long>(handle), status);
            ok = false;
        }
    }
    Log(SPINDLE_LOG_INFO, "unlock: enabled %zu hooks through Spindle API", handles.size());
    return ok;
}

void RemoveAllHooks() {
    std::vector<SpindleHookHandle> handles;
    {
        std::lock_guard<std::mutex> lock(g_hook_registry_mutex);
        handles.swap(g_hook_handles);
    }
    if (g_context == nullptr || g_context->api == nullptr || g_context->api->hook_remove == nullptr) return;
    for (auto it = handles.rbegin(); it != handles.rend(); ++it) {
        g_context->api->hook_remove(*it);
    }
}
}  // namespace unlock_bridge

namespace {
void SPINDLE_CALL OnEvent(const SpindleModContext* context, const char* event_id, const void* payload,
                          size_t payload_size, void* user) {
    (void)user;
    if (event_id == nullptr) return;
    if (std::strcmp(event_id, SPINDLE_EVENT_CONFIG_CHANGED) == 0) {
        if (payload != nullptr && payload_size >= sizeof(SpindleConfigChangedEvent)) {
            const auto* ev = static_cast<const SpindleConfigChangedEvent*>(payload);
            if (ev->mod_id != nullptr && context != nullptr && context->id != nullptr &&
                std::strcmp(ev->mod_id, context->id) != 0) {
                return;
            }
        }
        g_reload_pending.store(true, std::memory_order_release);
    } else if (std::strcmp(event_id, SPINDLE_GENSHIN_EVENT_FRAME_END) == 0) {
        if (g_reload_pending.exchange(false, std::memory_order_acq_rel)) {
            Config::Load();
            ApplyGrassVisibility();
            const auto& cfg = Config::Get();
            g_frame_reloads.fetch_add(1, std::memory_order_relaxed);
            unlock_bridge::Log(SPINDLE_LOG_INFO,
                "unlock: config reloaded frame=%u touch=%d smooth=%d blend=%d collision=%d dist=%.1f offset=%d fog=%d grass=%d lowres=%.2f rainbow=%d underwater=%d paimon=%d domain=%d",
                g_frame_reloads.load(std::memory_order_relaxed), cfg.use_touch_screen ? 1 : 0,
                cfg.disable_camera_smooth ? 1 : 0, cfg.disable_camera_blend ? 1 : 0,
                cfg.disable_camera_collision ? 1 : 0, cfg.camera_max_distance,
                cfg.enable_camera_offset ? 1 : 0, cfg.disable_fog ? 1 : 0, cfg.hide_grass ? 1 : 0,
                cfg.render_scale_value, cfg.enable_rainbow_damage ? 1 : 0,
                cfg.disable_underwater_mask ? 1 : 0, cfg.enable_paimon_follow ? 1 : 0,
                cfg.enable_domain_map ? 1 : 0);
        }
    }
}
}  // namespace

SPINDLE_MOD_EXPORT void SPINDLE_CALL spindle_main(const SpindleModContext* context) {
    g_context = context;
    if (context == nullptr || context->api == nullptr) return;
    std::cout.rdbuf(&g_log_buf);
    std::cerr.rdbuf(&g_log_buf);
    unlock_bridge::SetConfigDir(context->config_dir);
    EnsureDefaultConfig(context);
    Config::Load();
    unlock_bridge::Log(SPINDLE_LOG_INFO, "unlock: spindle_main (7.3 features: visual/camera/HUD/gameplay)");
    const bool hooks_ok = Hooks::Init();
    unlock_bridge::Log(SPINDLE_LOG_INFO, "unlock: Hooks::Init=%s", hooks_ok ? "ok" : "failed");
    if (context->api->event_subscribe != nullptr) {
        SpindleSubscription sub = 0;
        context->api->event_subscribe(context, SPINDLE_EVENT_CONFIG_CHANGED, &OnEvent, nullptr, 100, &sub);
        context->api->event_subscribe(context, SPINDLE_GENSHIN_EVENT_FRAME_END, &OnEvent, nullptr, 100, &sub);
    }
}

SPINDLE_MOD_EXPORT void SPINDLE_CALL spindle_client(const SpindleModContext* context) {
    (void)context;
    unlock_bridge::Log(SPINDLE_LOG_INFO, "unlock: client ready");
}
