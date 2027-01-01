#include <spindle/genshin.h>
#include <spindle/spindle.h>

#include <atomic>
#include <cstdint>
#include <cstdio>

namespace {
const SpindleModContext* g_context = nullptr;
std::atomic<uint64_t> g_frame_count{0};
uint32_t g_ready_count = 0;

void SPINDLE_CALL OnGameReady(const SpindleModContext* context, const char* event_id,
                              const void* payload, size_t payload_size, void* user) {
    (void)user;
    ++g_ready_count;
    uint64_t frame_index = 0;
    if (payload != nullptr && payload_size >= sizeof(SpindleGenshinFrameEvent)) {
        frame_index = static_cast<const SpindleGenshinFrameEvent*>(payload)->frame_index;
    }
    if (context != nullptr && context->api != nullptr && context->api->log != nullptr) {
        context->api->log(context, SPINDLE_LOG_INFO,
                          "hello_mod: genshin:game_ready received on game thread");
    }
    (void)event_id;
    (void)frame_index;
}

void SPINDLE_CALL OnFrameEnd(const SpindleModContext* context, const char* event_id,
                             const void* payload, size_t payload_size, void* user) {
    (void)event_id;
    (void)user;
    uint64_t frame_index = 0;
    if (payload != nullptr && payload_size >= sizeof(SpindleGenshinFrameEvent)) {
        frame_index = static_cast<const SpindleGenshinFrameEvent*>(payload)->frame_index;
    }
    uint64_t count = g_frame_count.fetch_add(1, std::memory_order_relaxed) + 1;
    if (frame_index <= 3 || (frame_index % 300) == 0) {
        char message[160];
        snprintf(message, sizeof(message), "hello_mod: frame_end #%llu (payload frame=%llu)",
                 static_cast<unsigned long long>(count), static_cast<unsigned long long>(frame_index));
        if (context != nullptr && context->api != nullptr && context->api->log != nullptr) {
            context->api->log(context, SPINDLE_LOG_INFO, message);
        }
    }
}
}  // namespace

SPINDLE_MOD_EXPORT void SPINDLE_CALL spindle_main(const SpindleModContext* context) {
    g_context = context;
    if (context == nullptr || context->api == nullptr) return;
    if (context->api->log != nullptr) {
        context->api->log(context, SPINDLE_LOG_INFO, "hello_mod: spindle_main");
    }
    if (context->api->event_subscribe != nullptr) {
        SpindleSubscription sub = 0;
        context->api->event_subscribe(context, SPINDLE_GENSHIN_EVENT_GAME_READY, &OnGameReady,
                                      nullptr, 0, &sub);
        context->api->event_subscribe(context, SPINDLE_GENSHIN_EVENT_FRAME_END, &OnFrameEnd,
                                      nullptr, 0, &sub);
    }
}

SPINDLE_MOD_EXPORT void SPINDLE_CALL spindle_client(const SpindleModContext* context) {
    if (context == nullptr || context->api == nullptr) return;
    if (context->api->log != nullptr) {
        context->api->log(context, SPINDLE_LOG_INFO, "hello_mod: spindle_client invoked once");
    }
    uintptr_t update_address = 0;
    const char* signature = nullptr;
    if (context->api->resolve_symbol != nullptr) {
        int32_t status = context->api->resolve_symbol(context, "GameManager.Update",
                                                     &update_address, &signature);
        char message[200];
        snprintf(message, sizeof(message), "hello_mod: resolve GameManager.Update status=%d address=0x%llX sig=%s",
                 status, static_cast<unsigned long long>(update_address),
                 signature != nullptr ? signature : "?");
        context->api->log(context, status == SPINDLE_OK ? SPINDLE_LOG_INFO : SPINDLE_LOG_WARN, message);
    }
}
