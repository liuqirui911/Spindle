#ifndef SPINDLE_ADAPTER_SERVICES_H
#define SPINDLE_ADAPTER_SERVICES_H

#include <spindle/spindle.h>

#ifdef __cplusplus
extern "C" {
#endif

#define SPINDLE_RUNTIME_SERVICES_ABI_VERSION 1u

/* Runtime-owned service table passed to the adapter through
   SpindleAdapterHost::runtime_services. This is an internal ABI shared only
   between SpindleRuntime.dll and the version-matched adapter DLL. */
typedef struct SpindleRuntimeServices {
    uint32_t struct_size;
    uint32_t abi_version;

    void (SPINDLE_CALL *log)(int32_t level, const char* message);

    int32_t (SPINDLE_CALL *resolve_symbol)(
        const char* symbol_id,
        uintptr_t* out_address,
        const char** out_signature);

    int32_t (SPINDLE_CALL *validate_target)(const char* target_id);

    int32_t (SPINDLE_CALL *hook_attach)(
        const char* target_id,
        void* detour,
        void** out_original,
        const SpindleHookOptions* options,
        SpindleHookHandle* out_handle);

    int32_t (SPINDLE_CALL *hook_enable)(SpindleHookHandle handle);
    int32_t (SPINDLE_CALL *hook_disable)(SpindleHookHandle handle);
    int32_t (SPINDLE_CALL *hook_remove)(SpindleHookHandle handle);

    int32_t (SPINDLE_CALL *event_emit)(
        const char* event_id,
        const void* payload,
        size_t payload_size);

    void (SPINDLE_CALL *dispatch_client)(void);
    uint64_t (SPINDLE_CALL *steady_time_nanos)(void);
} SpindleRuntimeServices;

#ifdef __cplusplus
}
#endif

#endif  // SPINDLE_ADAPTER_SERVICES_H
