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

void SPINDLE_CALL BaseTickHook(void* self) {
    if (!g_hook_logged.exchange(true) && g_context != nullptr && g_context->api != nullptr &&
        g_context->api->log != nullptr) {
        g_context->api->log(g_context, SPINDLE_LOG_INFO, "test.mods.base: base tick hook hit");
    }
    if (g_original_tick != nullptr) g_original_tick(self);
}

void SPINDLE_CALL OnTick(const SpindleModContext* context, const char* event_id,
                         const void* payload, size_t payload_size, void* user) {
    (void)user;
    uint64_t tick = 0;
    if (payload != nullptr && payload_size >= sizeof(uint64_t)) {
        tick = *static_cast<const uint64_t*>(payload);
    }
    if ((tick <= 3 || tick == 100) && context != nullptr && context->api != nullptr &&
        context->api->log != nullptr) {
        char message[128];
        snprintf(message, sizeof(message), "test.mods.base: event=%s tick=%llu", event_id,
                 static_cast<unsigned long long>(tick));
        context->api->log(context, SPINDLE_LOG_INFO, message);
    }
}
}  // namespace

SPINDLE_MOD_EXPORT void SPINDLE_CALL spindle_main(const SpindleModContext* context) {
    g_context = context;
    if (context == nullptr || context->api == nullptr) return;
    if (context->api->log != nullptr) context->api->log(context, SPINDLE_LOG_INFO, "test.mods.base: spindle_main");
    SpindleSubscription subscription = 0;
    if (context->api->event_subscribe != nullptr) {
        context->api->event_subscribe(context, "mock:tick", &OnTick, nullptr, 0, &subscription);
    }
    if (context->api->hook_attach != nullptr) {
        SpindleHookOptions options{};
        options.struct_size = sizeof(SpindleHookOptions);
        options.signature = "void(void*)";
        options.priority = 100;
        options.flags = SPINDLE_HOOK_FLAG_ENABLE_NOW;
        int32_t status = context->api->hook_attach(context, "Mock.Tick", reinterpret_cast<void*>(&BaseTickHook),
                                                   reinterpret_cast<void**>(&g_original_tick), &options, &g_tick_hook);
        if (context->api->log != nullptr) {
            char message[128];
            snprintf(message, sizeof(message), "test.mods.base: hook_attach status=%d", status);
            context->api->log(context, status == SPINDLE_OK ? SPINDLE_LOG_INFO : SPINDLE_LOG_ERROR, message);
        }
    }
}

SPINDLE_MOD_EXPORT void SPINDLE_CALL spindle_client(const SpindleModContext* context) {
    if (context != nullptr && context->api != nullptr && context->api->log != nullptr) {
        context->api->log(context, SPINDLE_LOG_INFO, "test.mods.base: spindle_client");
    }
}
