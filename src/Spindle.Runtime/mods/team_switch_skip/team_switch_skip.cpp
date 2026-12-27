#include <spindle/genshin.h>
#include <spindle/spindle.h>

#include <windows.h>

#include <atomic>
#include <cstdarg>
#include <cstdint>
#include <cstdio>

namespace {
const SpindleModContext* g_context = nullptr;

using MoveNextFn = bool (SPINDLE_CALL*)(void*);
MoveNextFn g_original_move_next = nullptr;
SpindleHookHandle g_hook_move_next = 0;
std::atomic<uint32_t> g_skip_logs{0};
std::atomic<uint32_t> g_skip_count{0};

void Log(int32_t level, const char* format, ...) {
    if (g_context == nullptr || g_context->api == nullptr || g_context->api->log == nullptr) return;
    char message[512];
    va_list args;
    va_start(args, format);
    vsnprintf(message, sizeof(message), format, args);
    va_end(args);
    g_context->api->log(g_context, level, message);
}

// Nested coroutine state machine DBAMOOKHKNE.NNGLJMEGOKN.MoveNext().
// Layout: +0x10 = outer DBAMOOKHKNE*, +0x18 = current object, +0x20 = state.
// Outer fields: +0x670 = total duration, +0x768 = elapsed, +0x4a0 = MonoInLevelProgressBar.
// State 0 builds the read-team progress bar; state 1 advances elapsed/duration and
// calls the finish routine once elapsed >= duration. Setting elapsed = duration in
// state 1 finishes on the very next frame, skipping the whole read bar.
bool SPINDLE_CALL HookedMoveNext(void* state_machine) {
    if (state_machine != nullptr && g_original_move_next != nullptr) {
        auto* sm = static_cast<uint8_t*>(state_machine);
        void* outer = *reinterpret_cast<void**>(sm + 0x10);
        const int32_t state = *reinterpret_cast<const int32_t*>(sm + 0x20);
        if (outer != nullptr && state == 1) {
            auto* ctx = static_cast<uint8_t*>(outer);
            const float total = *reinterpret_cast<const float*>(ctx + 0x670);
            const float elapsed = *reinterpret_cast<const float*>(ctx + 0x768);
            if (total > 0.0f && elapsed < total) {
                *reinterpret_cast<float*>(ctx + 0x768) = total;
                const uint32_t n = g_skip_count.fetch_add(1, std::memory_order_relaxed) + 1;
                const uint32_t log_n = g_skip_logs.fetch_add(1, std::memory_order_relaxed) + 1;
                if (log_n <= 5) {
                    Log(SPINDLE_LOG_INFO,
                        "team_switch: skipped team reading bar (elapsed %.3f -> %.3f, #%u)",
                        elapsed, total, n);
                }
            }
        }
    }
    return g_original_move_next(state_machine);
}

bool Resolve(const char* symbol, uintptr_t* out_address, const char* what) {
    *out_address = 0;
    if (g_context == nullptr || g_context->api == nullptr || g_context->api->resolve_symbol == nullptr) return false;
    const char* signature = nullptr;
    const int32_t status = g_context->api->resolve_symbol(g_context, symbol, out_address, &signature);
    if (status != SPINDLE_OK || *out_address == 0) {
        Log(SPINDLE_LOG_WARN, "team_switch: resolve %s failed status=%d", what, status);
        return false;
    }
    return true;
}

bool Attach(const char* symbol, const char* signature, int32_t priority, void* detour,
            void** out_original, SpindleHookHandle* out_handle, const char* what) {
    if (g_context == nullptr || g_context->api == nullptr || g_context->api->hook_attach == nullptr) return false;
    SpindleHookOptions options{};
    options.struct_size = sizeof(SpindleHookOptions);
    options.signature = signature;
    options.priority = priority;
    options.flags = SPINDLE_HOOK_FLAG_ENABLE_NOW;
    const int32_t status = g_context->api->hook_attach(g_context, symbol, detour, out_original, &options, out_handle);
    if (status != SPINDLE_OK) {
        Log(SPINDLE_LOG_ERROR, "team_switch: hook %s (%s) failed status=%d", what, symbol, status);
        return false;
    }
    Log(SPINDLE_LOG_INFO, "team_switch: hook %s installed handle=%llu",
        what, static_cast<unsigned long long>(*out_handle));
    return true;
}
}  // namespace

SPINDLE_MOD_EXPORT void SPINDLE_CALL spindle_main(const SpindleModContext* context) {
    g_context = context;
    if (context == nullptr || context->api == nullptr) return;
    Log(SPINDLE_LOG_INFO, "team_switch: spindle_main (skip team-info reading bar)");

    uintptr_t address = 0;
    if (Resolve("DBAMOOKHKNE.MoveNext()", &address, "DBAMOOKHKNE.MoveNext")) {
        g_original_move_next = reinterpret_cast<MoveNextFn>(address);
    }
    const bool ok = Attach("DBAMOOKHKNE.MoveNext()", "bool(void*)", 100,
                           reinterpret_cast<void*>(&HookedMoveNext),
                           reinterpret_cast<void**>(&g_original_move_next),
                           &g_hook_move_next, "DBAMOOKHKNE.MoveNext");
    Log(SPINDLE_LOG_INFO, "team_switch: %s", ok ? "team reading bar skip active" : "hook not installed");
}

SPINDLE_MOD_EXPORT void SPINDLE_CALL spindle_client(const SpindleModContext* context) {
    (void)context;
    Log(SPINDLE_LOG_INFO, "team_switch: client ready (team reading bar skip)");
}
