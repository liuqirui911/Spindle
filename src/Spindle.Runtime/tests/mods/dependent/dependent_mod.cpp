#include <spindle/spindle.h>

#include <atomic>
#include <cstdint>
#include <cstdio>

namespace {
const SpindleModContext* g_context = nullptr;
using TickFn = void (SPINDLE_CALL*)(void* self);
TickFn g_original_tick = nullptr;
SpindleHookHandle g_tick_hook = 0;
std::atomic<bool> g_hook_logged{false};

void SPINDLE_CALL DepTickHook(void* self) {
    if (!g_hook_logged.exchange(true) && g_context != nullptr && g_context->api != nullptr &&
        g_context->api->log != nullptr) {
        g_context->api->log(g_context, SPINDLE_LOG_INFO, "test.mods.dep: dep tick hook hit");
    }
    if (g_original_tick != nullptr) g_original_tick(self);
}
}  // namespace

SPINDLE_MOD_EXPORT void SPINDLE_CALL spindle_main(const SpindleModContext* context) {
    g_context = context;
    if (context == nullptr || context->api == nullptr) return;
    if (context->api->log != nullptr) {
        context->api->log(context, SPINDLE_LOG_INFO, "test.mods.dep: spindle_main");
    }
    if (context->api->hook_attach != nullptr) {
        SpindleHookOptions options{};
        options.struct_size = sizeof(SpindleHookOptions);
        options.signature = "void(void*)";
        options.priority = 200;
        options.flags = SPINDLE_HOOK_FLAG_ENABLE_NOW;
        int32_t status = context->api->hook_attach(context, "Mock.Tick", reinterpret_cast<void*>(&DepTickHook),
                                                   reinterpret_cast<void**>(&g_original_tick), &options, &g_tick_hook);
        if (context->api->log != nullptr) {
            char message[128];
            snprintf(message, sizeof(message), "test.mods.dep: hook_attach status=%d", status);
            context->api->log(context, status == SPINDLE_OK ? SPINDLE_LOG_INFO : SPINDLE_LOG_ERROR, message);
        }
    }
}

SPINDLE_MOD_EXPORT void SPINDLE_CALL spindle_client(const SpindleModContext* context) {
    if (context != nullptr && context->api != nullptr && context->api->log != nullptr) {
        context->api->log(context, SPINDLE_LOG_INFO, "test.mods.dep: spindle_client");
    }
}
