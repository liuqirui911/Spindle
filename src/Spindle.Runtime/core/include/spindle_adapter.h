#ifndef SPINDLE_ADAPTER_H
#define SPINDLE_ADAPTER_H

#include <spindle/spindle.h>

#if defined(_WIN32)
#  if defined(SPINDLE_ADAPTER_EXPORTS)
#    define SPINDLE_ADAPTER_API __declspec(dllexport)
#  else
#    define SPINDLE_ADAPTER_API __declspec(dllimport)
#  endif
#else
#  define SPINDLE_ADAPTER_API
#endif

#define SPINDLE_ADAPTER_ABI_VERSION 1u
#define SPINDLE_ADAPTER_INFO_EXPORT "SpindleAdapterGetInfo"
#define SPINDLE_ADAPTER_INIT_EXPORT "SpindleAdapterInitialize"
#define SPINDLE_ADAPTER_SHUTDOWN_EXPORT "SpindleAdapterShutdown"
#define SPINDLE_ADAPTER_MOD_API_EXPORT "SpindleAdapterGetModApi"

#ifdef __cplusplus
extern "C" {
#endif

typedef struct SpindleAdapterInfo {
    uint32_t struct_size;
    uint32_t abi_version;
    const char* id;
    const char* version;
    const char* game_version;
} SpindleAdapterInfo;

typedef struct SpindleAdapterHost {
    uint32_t struct_size;
    uint32_t abi_version;
    const void* runtime_services;
} SpindleAdapterHost;

SPINDLE_ADAPTER_API int32_t SPINDLE_CALL SpindleAdapterGetInfo(
    SpindleAdapterInfo* out_info);

SPINDLE_ADAPTER_API int32_t SPINDLE_CALL SpindleAdapterInitialize(
    const SpindleAdapterHost* host);

SPINDLE_ADAPTER_API void SPINDLE_CALL SpindleAdapterShutdown(void);

/* Optional. Returns a game-specific API table to be exposed as
   SpindleModContext::adapter_api. The returned pointer must remain valid until
   SpindleAdapterShutdown returns. */
SPINDLE_ADAPTER_API const void* SPINDLE_CALL SpindleAdapterGetModApi(void);

#ifdef __cplusplus
}
#endif

#endif
