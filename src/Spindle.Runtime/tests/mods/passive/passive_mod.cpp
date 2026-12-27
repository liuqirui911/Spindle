#include <spindle/spindle.h>

#include <cstdio>

namespace {
const SpindleModContext* g_context = nullptr;
}

SPINDLE_MOD_EXPORT void SPINDLE_CALL spindle_main(const SpindleModContext* context) {
    g_context = context;
    if (context == nullptr || context->api == nullptr || context->api->log == nullptr) return;
    context->api->log(context, SPINDLE_LOG_INFO, "test.mods.passive: spindle_main");
}

SPINDLE_MOD_EXPORT void SPINDLE_CALL spindle_client(const SpindleModContext* context) {
    (void)g_context;
    if (context == nullptr || context->api == nullptr || context->api->log == nullptr) return;
    context->api->log(context, SPINDLE_LOG_INFO, "test.mods.passive: spindle_client");
}
