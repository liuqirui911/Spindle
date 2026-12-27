#include "spindle_adapter.h"
#include "spindle_adapter_services.h"

#include <spindle/genshin.h>

#include <atomic>
#include <cstdint>
#include <cstring>

namespace {

constexpr char kAdapterId[] = "genshin";
constexpr char kAdapterVersion[] = "0.1.0";
constexpr char kGameVersion[] = "7.3.0";

using UpdateFn = void (SPINDLE_CALL*)(void* self);
using SetterFn = void (SPINDLE_CALL*)(int32_t value);
using GetterFn = int32_t (SPINDLE_CALL*)(void);

const SpindleRuntimeServices* g_services = nullptr;
UpdateFn g_original_update = nullptr;
SpindleHookHandle g_update_hook = 0;
SetterFn g_set_target_frame_rate = nullptr;
GetterFn g_get_target_frame_rate = nullptr;
std::atomic<uint64_t> g_frame_index{0};
std::atomic<bool> g_ready_emitted{false};
thread_local bool t_in_update = false;

SpindleGenshinFrameEvent MakeFrameEvent(uint64_t frame_index) {
    SpindleGenshinFrameEvent event{};
    event.struct_size = sizeof(SpindleGenshinFrameEvent);
    event.abi_version = SPINDLE_GENSHIN_API_VERSION;
    event.frame_index = frame_index;
    event.timestamp_ns = g_services != nullptr && g_services->steady_time_nanos != nullptr
                             ? g_services->steady_time_nanos()
                             : 0;
    return event;
}

void EmitGenshinEvent(const char* event_id, uint64_t frame_index) {
    if (g_services == nullptr || g_services->event_emit == nullptr) return;
    SpindleGenshinFrameEvent event = MakeFrameEvent(frame_index);
    g_services->event_emit(event_id, &event, sizeof(event));
}

void SPINDLE_CALL HookedUpdate(void* self) {
    if (t_in_update) {
        if (g_original_update != nullptr) g_original_update(self);
        return;
    }
    t_in_update = true;
    if (!g_ready_emitted.exchange(true)) {
        if (g_services != nullptr && g_services->log != nullptr) {
            g_services->log(SPINDLE_LOG_INFO, "GameManager.Update hook first frame: dispatching clients");
        }
        if (g_services != nullptr && g_services->dispatch_client != nullptr) {
            g_services->dispatch_client();
        }
        EmitGenshinEvent(SPINDLE_GENSHIN_EVENT_GAME_READY, 0);
    }
    if (g_original_update != nullptr) {
        g_original_update(self);
    }
    const uint64_t frame = g_frame_index.fetch_add(1, std::memory_order_relaxed) + 1;
    EmitGenshinEvent(SPINDLE_GENSHIN_EVENT_FRAME_END, frame);
    t_in_update = false;
}

int32_t SPINDLE_CALL GenshinSetTargetFrameRate(int32_t value) {
    if (g_set_target_frame_rate == nullptr) return SPINDLE_ERR_INVALID_STATE;
    g_set_target_frame_rate(value);
    return SPINDLE_OK;
}

int32_t SPINDLE_CALL GenshinGetTargetFrameRate(int32_t* out_value) {
    if (out_value == nullptr) return SPINDLE_ERR_INVALID_ARGUMENT;
    if (g_get_target_frame_rate == nullptr) return SPINDLE_ERR_INVALID_STATE;
    *out_value = g_get_target_frame_rate();
    return SPINDLE_OK;
}

SpindleGenshinApi g_genshin_mod_api{
    sizeof(SpindleGenshinApi),
    SPINDLE_GENSHIN_API_VERSION,
    &GenshinSetTargetFrameRate,
    &GenshinGetTargetFrameRate
};

void ResetState() {
    g_original_update = nullptr;
    g_update_hook = 0;
    g_set_target_frame_rate = nullptr;
    g_get_target_frame_rate = nullptr;
    g_frame_index.store(0);
    g_ready_emitted.store(false);
    g_services = nullptr;
}

}  // namespace

extern "C" {

SPINDLE_ADAPTER_API int32_t SPINDLE_CALL SpindleAdapterGetInfo(
    SpindleAdapterInfo* out_info) {
    if (out_info == nullptr ||
        out_info->struct_size < sizeof(SpindleAdapterInfo)) {
        return SPINDLE_ERR_INVALID_ARGUMENT;
    }

    out_info->abi_version = SPINDLE_ADAPTER_ABI_VERSION;
    out_info->id = kAdapterId;
    out_info->version = kAdapterVersion;
    out_info->game_version = kGameVersion;
    return SPINDLE_OK;
}

SPINDLE_ADAPTER_API int32_t SPINDLE_CALL SpindleAdapterInitialize(
    const SpindleAdapterHost* host) {
    if (host == nullptr ||
        host->struct_size < sizeof(SpindleAdapterHost) ||
        host->abi_version != SPINDLE_ADAPTER_ABI_VERSION) {
        return SPINDLE_ERR_INVALID_ARGUMENT;
    }
    if (host->runtime_services == nullptr) return SPINDLE_ERR_INVALID_ARGUMENT;
    const auto* services = static_cast<const SpindleRuntimeServices*>(host->runtime_services);
    if (services->struct_size < sizeof(SpindleRuntimeServices) ||
        services->abi_version != SPINDLE_RUNTIME_SERVICES_ABI_VERSION ||
        services->resolve_symbol == nullptr ||
        services->hook_attach == nullptr ||
        services->hook_remove == nullptr ||
        services->event_emit == nullptr ||
        services->dispatch_client == nullptr) {
        return SPINDLE_ERR_ABI;
    }

    ResetState();
    g_services = services;

    uintptr_t update_address = 0;
    const char* update_signature = nullptr;
    int32_t status = services->resolve_symbol("GameManager.Update", &update_address, &update_signature);
    if (status != SPINDLE_OK) {
        if (services->log != nullptr) {
            services->log(SPINDLE_LOG_ERROR, "genshin adapter: failed to resolve GameManager.Update");
        }
        ResetState();
        return status;
    }
    services->log(SPINDLE_LOG_INFO, "genshin adapter: resolved GameManager.Update");

    uintptr_t setter_address = 0;
    status = services->resolve_symbol("Application.set_targetFrameRate", &setter_address, nullptr);
    if (status != SPINDLE_OK) {
        if (services->log != nullptr) {
            services->log(SPINDLE_LOG_ERROR, "genshin adapter: failed to resolve Application.set_targetFrameRate");
        }
        ResetState();
        return status;
    }
    uintptr_t getter_address = 0;
    status = services->resolve_symbol("Application.get_targetFrameRate", &getter_address, nullptr);
    if (status != SPINDLE_OK) {
        if (services->log != nullptr) {
            services->log(SPINDLE_LOG_ERROR, "genshin adapter: failed to resolve Application.get_targetFrameRate");
        }
        ResetState();
        return status;
    }
    if (services->validate_target != nullptr) {
        status = services->validate_target("GameManager.Update");
        if (status != SPINDLE_OK) {
            ResetState();
            return status;
        }
        status = services->validate_target("Application.set_targetFrameRate");
        if (status != SPINDLE_OK) {
            ResetState();
            return status;
        }
        status = services->validate_target("Application.get_targetFrameRate");
        if (status != SPINDLE_OK) {
            ResetState();
            return status;
        }
    }

    g_set_target_frame_rate = reinterpret_cast<SetterFn>(setter_address);
    g_get_target_frame_rate = reinterpret_cast<GetterFn>(getter_address);

    SpindleHookOptions options{};
    options.struct_size = sizeof(SpindleHookOptions);
    options.signature = update_signature;
    options.priority = 1000;
    options.flags = SPINDLE_HOOK_FLAG_ENABLE_NOW;
    status = services->hook_attach("GameManager.Update", reinterpret_cast<void*>(&HookedUpdate),
                                   reinterpret_cast<void**>(&g_original_update), &options, &g_update_hook);
    if (status != SPINDLE_OK) {
        if (services->log != nullptr) {
            services->log(SPINDLE_LOG_ERROR, "genshin adapter: failed to hook GameManager.Update");
        }
        ResetState();
        return status;
    }
    if (services->log != nullptr) {
        services->log(SPINDLE_LOG_INFO, "genshin adapter initialized (GameManager.Update hook installed)");
    }
    return SPINDLE_OK;
}

SPINDLE_ADAPTER_API void SPINDLE_CALL SpindleAdapterShutdown(void) {
    if (g_services != nullptr && g_update_hook != 0 && g_services->hook_remove != nullptr) {
        g_services->hook_remove(g_update_hook);
    }
    if (g_services != nullptr && g_services->log != nullptr) {
        g_services->log(SPINDLE_LOG_INFO, "genshin adapter shutdown");
    }
    ResetState();
}

SPINDLE_ADAPTER_API const void* SPINDLE_CALL SpindleAdapterGetModApi(void) {
    return &g_genshin_mod_api;
}

}  // extern "C"
