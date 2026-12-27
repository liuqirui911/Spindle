#include "spindle_adapter.h"
#include "spindle_adapter_services.h"

#include <atomic>
#include <cstdint>
#include <cstdio>

namespace {
const SpindleRuntimeServices* g_services = nullptr;
using TickFn = void (SPINDLE_CALL*)(void* self);
TickFn g_original_tick = nullptr;
SpindleHookHandle g_tick_hook = 0;
std::atomic<uint64_t> g_tick_count{0};

void SPINDLE_CALL HookedTick(void* self) {
    if (g_original_tick != nullptr) g_original_tick(self);
    uint64_t tick = g_tick_count.fetch_add(1, std::memory_order_relaxed) + 1;
    if (g_services != nullptr && g_services->event_emit != nullptr) {
        g_services->event_emit("mock:tick", &tick, sizeof(tick));
    }
}

void Reset() {
    g_original_tick = nullptr;
    g_tick_hook = 0;
    g_services = nullptr;
    g_tick_count.store(0);
}
}  // namespace

extern "C" {

SPINDLE_ADAPTER_API int32_t SPINDLE_CALL SpindleAdapterGetInfo(SpindleAdapterInfo* out_info) {
    if (out_info == nullptr || out_info->struct_size < sizeof(SpindleAdapterInfo)) {
        return SPINDLE_ERR_INVALID_ARGUMENT;
    }
    out_info->abi_version = SPINDLE_ADAPTER_ABI_VERSION;
    out_info->id = "mock";
    out_info->version = "0.1.0";
    out_info->game_version = "test";
    return SPINDLE_OK;
}

SPINDLE_ADAPTER_API int32_t SPINDLE_CALL SpindleAdapterInitialize(const SpindleAdapterHost* host) {
    if (host == nullptr || host->struct_size < sizeof(SpindleAdapterHost) ||
        host->abi_version != SPINDLE_ADAPTER_ABI_VERSION || host->runtime_services == nullptr) {
        return SPINDLE_ERR_INVALID_ARGUMENT;
    }
    const auto* services = static_cast<const SpindleRuntimeServices*>(host->runtime_services);
    if (services->abi_version != SPINDLE_RUNTIME_SERVICES_ABI_VERSION) return SPINDLE_ERR_ABI;
    Reset();
    g_services = services;

    uintptr_t address = 0;
    int32_t status = services->resolve_symbol("Mock.Tick", &address, nullptr);
    if (status == SPINDLE_ERR_NOT_FOUND) {
        // Mapping is optional for the minimal M1 injector smoke fixture.
        return SPINDLE_OK;
    }
    if (status != SPINDLE_OK) {
        Reset();
        return status;
    }
    if (services->validate_target != nullptr) {
        status = services->validate_target("Mock.Tick");
        if (status != SPINDLE_OK) {
            Reset();
            return status;
        }
    }
    SpindleHookOptions options{};
    options.struct_size = sizeof(SpindleHookOptions);
    options.signature = "void(void*)";
    options.priority = 1000;
    options.flags = SPINDLE_HOOK_FLAG_ENABLE_NOW;
    status = services->hook_attach("Mock.Tick", reinterpret_cast<void*>(&HookedTick),
                                   reinterpret_cast<void**>(&g_original_tick), &options, &g_tick_hook);
    if (status != SPINDLE_OK) {
        Reset();
        return status;
    }
    // Optional full-map probe: only present when the test supplies spindle.map.
    uintptr_t map_address = 0;
    const char* map_signature = nullptr;
    const int32_t map_status = services->resolve_symbol("Mock::MapProbe()", &map_address, &map_signature);
    if (map_status == SPINDLE_OK) {
        uintptr_t int32_address = 0;
        const char* int32_signature = nullptr;
        const int32_t int32_status = services->resolve_symbol("Mock::MapProbe(int32_t)", &int32_address, &int32_signature);
        uintptr_t ambiguous_address = 0;
        const int32_t ambiguous_status = services->resolve_symbol("Mock::MapProbe", &ambiguous_address, nullptr);
        if (services->log != nullptr) {
            char message[384];
            snprintf(message, sizeof(message),
                     "mock adapter: map probe resolved address=0x%llX core=0x%llX signature='%s' int32=0x%llX int32Status=%d int32Signature='%s' ambiguousStatus=%d",
                     static_cast<unsigned long long>(map_address),
                     static_cast<unsigned long long>(address),
                     map_signature != nullptr ? map_signature : "",
                     static_cast<unsigned long long>(int32_address), int32_status,
                     int32_signature != nullptr ? int32_signature : "", ambiguous_status);
            services->log(SPINDLE_LOG_INFO, message);
        }
    } else if (map_status != SPINDLE_ERR_NOT_FOUND) {
        Reset();
        return map_status;
    }
    return SPINDLE_OK;
}

SPINDLE_ADAPTER_API void SPINDLE_CALL SpindleAdapterShutdown(void) {
    if (g_services != nullptr && g_tick_hook != 0) g_services->hook_remove(g_tick_hook);
    Reset();
}

SPINDLE_ADAPTER_API const void* SPINDLE_CALL SpindleAdapterGetModApi(void) {
    return nullptr;
}

}  // extern "C"
