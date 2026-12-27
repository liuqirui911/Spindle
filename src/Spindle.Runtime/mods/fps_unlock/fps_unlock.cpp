#include <spindle/genshin.h>
#include <spindle/spindle.h>

#include <windows.h>

#include "default_config.hpp"

#include <atomic>
#include <cctype>
#include <cmath>
#include <cstdarg>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>

namespace {
const SpindleModContext* g_context = nullptr;

using SetIntFn = void (SPINDLE_CALL*)(int32_t);
using GetIntFn = int32_t (SPINDLE_CALL*)(void);
using FlushStateDataFn = void (SPINDLE_CALL*)(void* self, void* data);
using EventCameraFn = bool (SPINDLE_CALL*)(void* self, void* event_data);

constexpr int32_t kDefaultTargetFps = 120;
constexpr int32_t kMinTargetFps = 30;
constexpr int32_t kMaxTargetFps = 1000;
constexpr double kDefaultFovDegrees = 45.0;
constexpr double kMinFovDegrees = 20.0;
constexpr double kMaxFovDegrees = 120.0;
constexpr bool kDefaultDisableBurstAnim = false;
constexpr bool kDefaultFovLimitCheck = true;
constexpr uint64_t kSamplePeriodMs = 2000;

struct ModConfig {
    int32_t target_fps = kDefaultTargetFps;
    double fov_degrees = kDefaultFovDegrees;
    bool disable_burst_anim = kDefaultDisableBurstAnim;
    bool fov_limit_check = kDefaultFovLimitCheck;
};

SetIntFn g_original_app_setter = nullptr;
SetIntFn g_original_game_setter = nullptr;
SetIntFn g_original_vsync_setter = nullptr;
GetIntFn g_get_app_target = nullptr;
GetIntFn g_get_vsync = nullptr;
const int32_t* g_game_fps_global = nullptr;
FlushStateDataFn g_original_flush_state_data = nullptr;
EventCameraFn g_original_event_camera = nullptr;

SpindleHookHandle g_app_setter_hook = 0;
SpindleHookHandle g_game_setter_hook = 0;
SpindleHookHandle g_vsync_setter_hook = 0;
SpindleHookHandle g_flush_state_data_hook = 0;
SpindleHookHandle g_event_camera_hook = 0;

std::atomic<int32_t> g_target_fps{kDefaultTargetFps};
std::atomic<double> g_fov_degrees{kDefaultFovDegrees};
std::atomic<bool> g_disable_burst_anim{kDefaultDisableBurstAnim};
std::atomic<bool> g_fov_limit_check{kDefaultFovLimitCheck};
std::atomic<bool> g_reload_pending{false};
std::atomic<bool> g_fov_log_pending{true};
std::atomic<bool> g_fov_limit_logged{false};
std::atomic<uint32_t> g_app_setter_calls{0};
std::atomic<uint32_t> g_game_setter_calls{0};
std::atomic<uint32_t> g_vsync_setter_calls{0};
std::atomic<uint32_t> g_vsync_forced_calls{0};
std::atomic<uint64_t> g_fov_frames{0};
std::atomic<uint32_t> g_event_camera_calls{0};
std::atomic<uint32_t> g_event_camera_forwarded{0};
std::atomic<uint32_t> g_event_camera_skipped{0};

uint64_t g_qpc_frequency = 1;
uint64_t g_sample_start_qpc = 0;
uint64_t g_sample_frames = 0;
uint64_t g_total_frames = 0;
bool g_first_frame_logged = false;

void Log(int32_t level, const char* format, ...) {
    if (g_context == nullptr || g_context->api == nullptr || g_context->api->log == nullptr) return;
    char message[384];
    va_list args;
    va_start(args, format);
    vsnprintf(message, sizeof(message), format, args);
    va_end(args);
    g_context->api->log(g_context, level, message);
}

void EnsureDefaultConfig(const SpindleModContext* context) {
    DWORD error = 0;
    const auto result = spindle::defaults::EnsureConfigFileFromResource(
        reinterpret_cast<const void*>(&EnsureDefaultConfig), context->config_dir,
        L"fps_unlock.txt", spindle::defaults::kDefaultConfigResourceId, &error);
    if (result == spindle::defaults::DefaultConfigResult::Created) {
        Log(SPINDLE_LOG_INFO, "fps_unlock: created default config fps_unlock.txt (embedded)");
    } else if (result == spindle::defaults::DefaultConfigResult::Failed) {
        Log(SPINDLE_LOG_WARN, "fps_unlock: failed to initialize default config fps_unlock.txt (win32=%lu)",
            static_cast<unsigned long>(error));
    }
}

uint64_t QpcNow() {
    LARGE_INTEGER counter{};
    QueryPerformanceCounter(&counter);
    return static_cast<uint64_t>(counter.QuadPart);
}

int32_t ClampTarget(int32_t value) {
    if (value < kMinTargetFps) return kMinTargetFps;
    if (value > kMaxTargetFps) return kMaxTargetFps;
    return value;
}

double ClampFov(double value) {
    if (value < kMinFovDegrees) return kMinFovDegrees;
    if (value > kMaxFovDegrees) return kMaxFovDegrees;
    return value;
}

bool ParseBoolSetting(const char* value, bool* out) {
    if (value == nullptr || out == nullptr || *value == '\0') return false;
    char* end = nullptr;
    const long number = strtol(value, &end, 10);
    if (end != value) {
        while (*end == ' ' || *end == '\t' || *end == '\r' || *end == '\n') ++end;
        if (*end != '\0') return false;
        *out = number != 0;
        return true;
    }
    char token[16];
    size_t length = 0;
    while (value[length] != '\0' && !std::isspace(static_cast<unsigned char>(value[length]))) {
        if (length + 1 >= sizeof(token)) return false;
        token[length] = value[length];
        ++length;
    }
    token[length] = '\0';
    if (_stricmp(token, "true") == 0 || _stricmp(token, "on") == 0 || _stricmp(token, "yes") == 0) {
        *out = true;
        return true;
    }
    if (_stricmp(token, "false") == 0 || _stricmp(token, "off") == 0 || _stricmp(token, "no") == 0) {
        *out = false;
        return true;
    }
    return false;
}

ModConfig ReadConfigFromFile(const SpindleModContext* context) {
    ModConfig config;
    if (context == nullptr || context->config_dir == nullptr) return config;
    wchar_t path[1024];
    swprintf_s(path, L"%ls\\fps_unlock.txt", context->config_dir);
    FILE* file = nullptr;
    if (_wfopen_s(&file, path, L"rb") != 0 || file == nullptr) return config;

    bool found = false;
    bool target_found = false;
    bool fov_found = false;
    bool burst_found = false;
    bool fov_limit_found = false;
    char line[256];
    while (fgets(line, sizeof(line), file) != nullptr) {
        char* p = line;
        while (*p == ' ' || *p == '\t') ++p;
        if (*p == '#' || *p == ';' || *p == '\0' || *p == '\r' || *p == '\n') continue;
        char* eq = strchr(p, '=');
        if (eq == nullptr) continue;
        *eq = '\0';
        char* key = p;
        char* key_end = eq;
        while (key_end > key && (key_end[-1] == ' ' || key_end[-1] == '\t')) --key_end;
        *key_end = '\0';
        char* value = eq + 1;
        while (*value == ' ' || *value == '\t') ++value;
        if (_stricmp(key, "target") == 0) {
            char* end = nullptr;
            long number = strtol(value, &end, 10);
            if (end != value) {
                config.target_fps = ClampTarget(static_cast<int32_t>(number));
                found = true;
                target_found = true;
            }
        } else if (_stricmp(key, "fov") == 0) {
            char* end = nullptr;
            double number = strtod(value, &end);
            if (end != value && std::isfinite(number)) {
                config.fov_degrees = ClampFov(number);
                found = true;
                fov_found = true;
            }
        } else if (_stricmp(key, "disable_burst_anim") == 0) {
            bool enabled = false;
            if (ParseBoolSetting(value, &enabled)) {
                config.disable_burst_anim = enabled;
                found = true;
                burst_found = true;
            }
        } else if (_stricmp(key, "fov_limit_check") == 0) {
            bool enabled = true;
            if (ParseBoolSetting(value, &enabled)) {
                config.fov_limit_check = enabled;
                found = true;
                fov_limit_found = true;
            }
        }
    }
    fclose(file);
    if (found) {
        Log(SPINDLE_LOG_INFO, "fps_unlock: config file target=%d (%s) fov=%.2f (%s) disable_burst_anim=%d (%s) fov_limit_check=%d (%s)",
            config.target_fps, target_found ? "file" : "default", config.fov_degrees,
            fov_found ? "file" : "default", config.disable_burst_anim ? 1 : 0,
            burst_found ? "file" : "default", config.fov_limit_check ? 1 : 0,
            fov_limit_found ? "file" : "default");
    }
    return config;
}

int32_t ReadAppTarget() {
    if (g_get_app_target == nullptr) return -9999;
    return g_get_app_target();
}

int32_t ReadVsync() {
    if (g_get_vsync == nullptr) return -9999;
    return g_get_vsync();
}

int32_t ReadGameTarget() {
    if (g_game_fps_global == nullptr) return -9999;
    return *reinterpret_cast<const volatile int32_t*>(g_game_fps_global);
}

void LogState(const char* prefix) {
    Log(SPINDLE_LOG_INFO,
        "fps_unlock: %s target=%d fov=%.2f disable_burst_anim=%d fov_limit_check=%d fov_frames=%llu event_calls=%u burst_forwards=%u burst_skips=%u app_target=%d game_target=%d vsync=%d calls(app=%u game=%u vsync=%u forced=%u)",
        prefix, g_target_fps.load(std::memory_order_relaxed), g_fov_degrees.load(std::memory_order_relaxed),
        g_disable_burst_anim.load(std::memory_order_relaxed) ? 1 : 0,
        g_fov_limit_check.load(std::memory_order_relaxed) ? 1 : 0,
        static_cast<unsigned long long>(g_fov_frames.load(std::memory_order_relaxed)),
        g_event_camera_calls.load(std::memory_order_relaxed),
        g_event_camera_forwarded.load(std::memory_order_relaxed),
        g_event_camera_skipped.load(std::memory_order_relaxed),
        ReadAppTarget(), ReadGameTarget(), ReadVsync(),
        g_app_setter_calls.load(std::memory_order_relaxed),
        g_game_setter_calls.load(std::memory_order_relaxed),
        g_vsync_setter_calls.load(std::memory_order_relaxed),
        g_vsync_forced_calls.load(std::memory_order_relaxed));
}

void SPINDLE_CALL HookedAppSetTargetFrameRate(int32_t requested) {
    uint32_t count = g_app_setter_calls.fetch_add(1, std::memory_order_relaxed) + 1;
    int32_t target = g_target_fps.load(std::memory_order_relaxed);
    if (g_original_app_setter != nullptr) {
        g_original_app_setter(target);
    }
    if (count <= 5) {
        Log(SPINDLE_LOG_INFO, "fps_unlock: Application.set_targetFrameRate(%d) -> %d (#%u)",
            requested, target, count);
    }
}

void SPINDLE_CALL HookedGameSetTargetFrameRate(int32_t requested) {
    uint32_t count = g_game_setter_calls.fetch_add(1, std::memory_order_relaxed) + 1;
    int32_t target = g_target_fps.load(std::memory_order_relaxed);
    if (g_original_game_setter != nullptr) {
        g_original_game_setter(target);
    }
    if (count <= 5) {
        Log(SPINDLE_LOG_INFO, "fps_unlock: Genshin.SetTargetFrameRate(%d) -> %d (#%u)",
            requested, target, count);
    }
}

void SPINDLE_CALL HookedSetVSyncCount(int32_t requested) {
    uint32_t count = g_vsync_setter_calls.fetch_add(1, std::memory_order_relaxed) + 1;
    if (requested != 0) {
        g_vsync_forced_calls.fetch_add(1, std::memory_order_relaxed);
    }
    if (g_original_vsync_setter != nullptr) {
        g_original_vsync_setter(0);
    }
    if (count <= 10) {
        Log(SPINDLE_LOG_INFO, "fps_unlock: QualitySettings.set_vSyncCount(%d) -> 0 (#%u)",
            requested, count);
    }
}

void SPINDLE_CALL HookedFlushStateData(void* self, void* data_ptr) {
    if (data_ptr != nullptr) {
        // 7.3.0 miHoYoCamera.CameraStateData starts with double fov (vertical degrees).
        auto* fov = static_cast<double*>(data_ptr);
        const double target_fov = g_fov_degrees.load(std::memory_order_relaxed);
        if (std::isfinite(target_fov) && target_fov > 0.0) {
            const double native_fov = *fov;
            const bool limit_check = g_fov_limit_check.load(std::memory_order_relaxed);
            if (limit_check && native_fov <= 30.0) {
                if (!g_fov_limit_logged.exchange(true, std::memory_order_relaxed)) {
                    Log(SPINDLE_LOG_INFO, "fps_unlock: fov override skipped by fov_limit_check (native=%.2f <= 30.0)", native_fov);
                }
            } else {
                *fov = target_fov;
                const uint64_t count = g_fov_frames.fetch_add(1, std::memory_order_relaxed) + 1;
                if (g_fov_log_pending.exchange(false, std::memory_order_relaxed)) {
                    Log(SPINDLE_LOG_INFO, "fps_unlock: fov override applied target=%.2f native=%.2f (frame #%llu)",
                        target_fov, native_fov, static_cast<unsigned long long>(count));
                }
            }
        }
    }
    if (g_original_flush_state_data != nullptr) {
        g_original_flush_state_data(self, data_ptr);
    }
}

bool SPINDLE_CALL HookedEventCamera(void* self, void* event_data) {
    g_event_camera_calls.fetch_add(1, std::memory_order_relaxed);
    if (g_disable_burst_anim.load(std::memory_order_relaxed)) {
        const uint32_t count = g_event_camera_skipped.fetch_add(1, std::memory_order_relaxed) + 1;
        if (count <= 5) {
            Log(SPINDLE_LOG_INFO, "fps_unlock: EventCamera event skipped (disable_burst_anim=1, #%u)", count);
        }
        return true;
    }
    const uint32_t count = g_event_camera_forwarded.fetch_add(1, std::memory_order_relaxed) + 1;
    if (count <= 5) {
        Log(SPINDLE_LOG_INFO, "fps_unlock: EventCamera event forwarded (disable_burst_anim=0, #%u)", count);
    }
    if (g_original_event_camera != nullptr) {
        return g_original_event_camera(self, event_data);
    }
    return true;
}

void ApplyTargetFromClient() {
    int32_t target = g_target_fps.load(std::memory_order_relaxed);
    if (g_original_game_setter != nullptr) {
        g_original_game_setter(target);
    } else if (g_original_app_setter != nullptr) {
        g_original_app_setter(target);
    }
    if (g_original_vsync_setter != nullptr) {
        g_original_vsync_setter(0);
    }
    LogState("client applied");
}

void SPINDLE_CALL OnGameReady(const SpindleModContext* context, const char* event_id,
                              const void* payload, size_t payload_size, void* user) {
    (void)context;
    (void)event_id;
    (void)payload;
    (void)payload_size;
    (void)user;
    LogState("game_ready");
}

void SPINDLE_CALL OnConfigChanged(const SpindleModContext* context, const char* event_id,
                                  const void* payload, size_t payload_size, void* user) {
    (void)context;
    (void)event_id;
    (void)user;
    if (payload == nullptr || payload_size < sizeof(SpindleConfigChangedEvent)) return;
    const auto* event = static_cast<const SpindleConfigChangedEvent*>(payload);
    if (event->struct_size < sizeof(SpindleConfigChangedEvent)) return;
    if (g_context == nullptr || event->mod_id == nullptr || strcmp(event->mod_id, g_context->id) != 0) return;
    g_reload_pending.store(true, std::memory_order_relaxed);
}

void SPINDLE_CALL OnFrameEnd(const SpindleModContext* context, const char* event_id,
                             const void* payload, size_t payload_size, void* user) {
    (void)context;
    (void)event_id;
    (void)user;
    uint64_t frame_index = 0;
    if (payload != nullptr && payload_size >= sizeof(SpindleGenshinFrameEvent)) {
        frame_index = static_cast<const SpindleGenshinFrameEvent*>(payload)->frame_index;
    }

    if (g_reload_pending.exchange(false, std::memory_order_relaxed)) {
        const ModConfig updated = ReadConfigFromFile(g_context);
        const int32_t previous_target = g_target_fps.exchange(updated.target_fps, std::memory_order_relaxed);
        const double previous_fov = g_fov_degrees.exchange(updated.fov_degrees, std::memory_order_relaxed);
        const bool previous_disable_burst_anim =
            g_disable_burst_anim.exchange(updated.disable_burst_anim, std::memory_order_relaxed);
        const bool previous_fov_limit_check =
            g_fov_limit_check.exchange(updated.fov_limit_check, std::memory_order_relaxed);
        const bool target_changed = updated.target_fps != previous_target;
        const bool fov_changed = std::fabs(updated.fov_degrees - previous_fov) > 1e-9;
        const bool burst_anim_changed = updated.disable_burst_anim != previous_disable_burst_anim;
        const bool fov_limit_changed = updated.fov_limit_check != previous_fov_limit_check;
        if (target_changed || fov_changed || burst_anim_changed || fov_limit_changed) {
            if (fov_changed || fov_limit_changed) {
                g_fov_log_pending.store(true, std::memory_order_relaxed);
                g_fov_limit_logged.store(false, std::memory_order_relaxed);
            }
            Log(SPINDLE_LOG_INFO,
                "fps_unlock: config hot-reloaded target=%d -> %d, fov=%.2f -> %.2f, disable_burst_anim=%d -> %d, fov_limit_check=%d -> %d; applying to game",
                previous_target, updated.target_fps, previous_fov, updated.fov_degrees,
                previous_disable_burst_anim ? 1 : 0, updated.disable_burst_anim ? 1 : 0,
                previous_fov_limit_check ? 1 : 0, updated.fov_limit_check ? 1 : 0);
            if (target_changed) ApplyTargetFromClient();
        } else {
            Log(SPINDLE_LOG_INFO,
                "fps_unlock: config hot-reloaded (target=%d fov=%.2f disable_burst_anim=%d fov_limit_check=%d unchanged)",
                updated.target_fps, updated.fov_degrees, updated.disable_burst_anim ? 1 : 0,
                updated.fov_limit_check ? 1 : 0);
        }
    }

    uint64_t now = QpcNow();
    ++g_total_frames;
    if (!g_first_frame_logged) {
        g_first_frame_logged = true;
        g_sample_start_qpc = now;
        g_sample_frames = 0;
        Log(SPINDLE_LOG_INFO, "fps_unlock: first frame index=%llu",
            static_cast<unsigned long long>(frame_index));
        LogState("first_frame");
        return;
    }
    ++g_sample_frames;
    uint64_t elapsed = now - g_sample_start_qpc;
    uint64_t period = (g_qpc_frequency * kSamplePeriodMs) / 1000;
    if (period == 0) period = 1;
    if (elapsed >= period) {
        double seconds = static_cast<double>(elapsed) / static_cast<double>(g_qpc_frequency);
        double fps = static_cast<double>(g_sample_frames) / seconds;
        Log(SPINDLE_LOG_INFO,
            "fps_unlock: sample frames=%llu elapsed_ms=%.1f actual_fps=%.2f target=%d fov=%.2f disable_burst_anim=%d burst_forwards=%u burst_skips=%u app_target=%d game_target=%d vsync=%d",
            static_cast<unsigned long long>(g_sample_frames),
            seconds * 1000.0, fps,
            g_target_fps.load(std::memory_order_relaxed), g_fov_degrees.load(std::memory_order_relaxed),
            g_disable_burst_anim.load(std::memory_order_relaxed) ? 1 : 0,
            g_event_camera_forwarded.load(std::memory_order_relaxed),
            g_event_camera_skipped.load(std::memory_order_relaxed),
            ReadAppTarget(), ReadGameTarget(), ReadVsync());
        g_sample_start_qpc = now;
        g_sample_frames = 0;
    }
}

bool ResolveAddress(const char* symbol, uintptr_t* out_address, const char* what) {
    *out_address = 0;
    if (g_context == nullptr || g_context->api == nullptr || g_context->api->resolve_symbol == nullptr) return false;
    const char* signature = nullptr;
    int32_t status = g_context->api->resolve_symbol(g_context, symbol, out_address, &signature);
    if (status != SPINDLE_OK) {
        Log(SPINDLE_LOG_WARN, "fps_unlock: resolve %s (%s) failed status=%d", what, symbol, status);
        return false;
    }
    return true;
}

bool AttachHook(const char* symbol, const char* signature, int32_t priority, void* detour,
                void** out_original, SpindleHookHandle* out_handle, const char* what) {
    if (g_context == nullptr || g_context->api == nullptr || g_context->api->hook_attach == nullptr) return false;
    SpindleHookOptions options{};
    options.struct_size = sizeof(SpindleHookOptions);
    options.signature = signature;
    options.priority = priority;
    options.flags = SPINDLE_HOOK_FLAG_ENABLE_NOW;
    int32_t status = g_context->api->hook_attach(
        g_context, symbol, detour, out_original, &options, out_handle);
    if (status != SPINDLE_OK) {
        Log(SPINDLE_LOG_ERROR, "fps_unlock: hook %s (%s) failed status=%d", what, symbol, status);
        return false;
    }
    Log(SPINDLE_LOG_INFO, "fps_unlock: hook %s installed handle=%llu",
        what, static_cast<unsigned long long>(*out_handle));
    return true;
}
}  // namespace

SPINDLE_MOD_EXPORT void SPINDLE_CALL spindle_main(const SpindleModContext* context) {
    g_context = context;
    if (context == nullptr || context->api == nullptr) return;

    EnsureDefaultConfig(context);
    const ModConfig config = ReadConfigFromFile(context);
    g_target_fps.store(config.target_fps, std::memory_order_relaxed);
    g_fov_degrees.store(config.fov_degrees, std::memory_order_relaxed);
    g_disable_burst_anim.store(config.disable_burst_anim, std::memory_order_relaxed);
    g_fov_limit_check.store(config.fov_limit_check, std::memory_order_relaxed);
    LARGE_INTEGER frequency{};
    QueryPerformanceFrequency(&frequency);
    g_qpc_frequency = frequency.QuadPart > 0 ? static_cast<uint64_t>(frequency.QuadPart) : 1;

    Log(SPINDLE_LOG_INFO, "fps_unlock: spindle_main target=%d fov=%.2f disable_burst_anim=%d fov_limit_check=%d",
        g_target_fps.load(std::memory_order_relaxed), g_fov_degrees.load(std::memory_order_relaxed),
        g_disable_burst_anim.load(std::memory_order_relaxed) ? 1 : 0,
        g_fov_limit_check.load(std::memory_order_relaxed) ? 1 : 0);

    uintptr_t address = 0;
    if (ResolveAddress("Application.get_targetFrameRate", &address, "Application.get_targetFrameRate")) {
        g_get_app_target = reinterpret_cast<GetIntFn>(address);
    }

    if (ResolveAddress("Genshin.FPS.GameTargetFrameRate", &address, "genshin fps global")) {
        g_game_fps_global = reinterpret_cast<const int32_t*>(address);
    }

    if (ResolveAddress("QualitySettings.get_vSyncCount", &address, "QualitySettings.get_vSyncCount")) {
        g_get_vsync = reinterpret_cast<GetIntFn>(address);
    }

    if (AttachHook("Application.set_targetFrameRate", "void(int32_t)", 100,
                   reinterpret_cast<void*>(&HookedAppSetTargetFrameRate),
                   reinterpret_cast<void**>(&g_original_app_setter), &g_app_setter_hook,
                   "Application.set_targetFrameRate")) {
        // installed
    }
    if (AttachHook("Genshin.FPS.SetTargetFrameRate", "void(int32_t)", 100,
                   reinterpret_cast<void*>(&HookedGameSetTargetFrameRate),
                   reinterpret_cast<void**>(&g_original_game_setter), &g_game_setter_hook,
                   "Genshin.SetTargetFrameRate")) {
        // installed
    }
    if (AttachHook("QualitySettings.set_vSyncCount", "void(int32_t)", 100,
                   reinterpret_cast<void*>(&HookedSetVSyncCount),
                   reinterpret_cast<void**>(&g_original_vsync_setter), &g_vsync_setter_hook,
                   "QualitySettings.set_vSyncCount")) {
        // installed
    }
    if (AttachHook("miHoYoCamera.CameraStateMgr::FlushStateData(miHoYoCamera.CameraStateData)",
                   "void(void*, void*)", 100,
                   reinterpret_cast<void*>(&HookedFlushStateData),
                   reinterpret_cast<void**>(&g_original_flush_state_data), &g_flush_state_data_hook,
                   "CameraStateMgr.FlushStateData")) {
        // installed
    }
    if (AttachHook("EventCamera.HandleEvent", "bool(void*, void*)", 100,
                   reinterpret_cast<void*>(&HookedEventCamera),
                   reinterpret_cast<void**>(&g_original_event_camera), &g_event_camera_hook,
                   "EventCamera.HandleEvent")) {
        // installed
    }

    if (context->api->event_subscribe != nullptr) {
        SpindleSubscription sub = 0;
        context->api->event_subscribe(context, SPINDLE_GENSHIN_EVENT_GAME_READY, &OnGameReady,
                                      nullptr, 0, &sub);
        context->api->event_subscribe(context, SPINDLE_GENSHIN_EVENT_FRAME_END, &OnFrameEnd,
                                      nullptr, 0, &sub);
        context->api->event_subscribe(context, SPINDLE_EVENT_CONFIG_CHANGED, &OnConfigChanged,
                                      nullptr, 0, &sub);
    }
}

SPINDLE_MOD_EXPORT void SPINDLE_CALL spindle_client(const SpindleModContext* context) {
    (void)context;
    ApplyTargetFromClient();
}
