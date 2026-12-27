#ifndef SPINDLE_RUNTIME_H
#define SPINDLE_RUNTIME_H

#include <spindle/spindle.h>

#if defined(_WIN32)
#  if defined(SPINDLE_RUNTIME_EXPORTS)
#    define SPINDLE_RUNTIME_API __declspec(dllexport)
#  else
#    define SPINDLE_RUNTIME_API __declspec(dllimport)
#  endif
#else
#  define SPINDLE_RUNTIME_API
#endif

#define SPINDLE_RUNTIME_ABI_VERSION 1u
#define SPINDLE_RUNTIME_INIT_EXPORT "SpindleRuntimeInitialize"
#define SPINDLE_RUNTIME_SHUTDOWN_EXPORT "SpindleRuntimeShutdown"
#define SPINDLE_RUNTIME_VERSION_EXPORT "SpindleRuntimeGetAbiVersion"

#ifdef __cplusplus
extern "C" {
#endif

typedef struct SpindleRuntimeInitParams {
    uint32_t struct_size;
    uint32_t abi_version;

    const wchar_t* request_path;
    const wchar_t* runtime_dir;
    const wchar_t* adapter_dir;
    const wchar_t* mods_dir;
    const wchar_t* config_dir;
    const wchar_t* log_dir;

    const char* game_id;
    const char* game_version;

    /* Appended in ABI v1 during M1. Older callers may keep struct_size at the
       M0 boundary; newer callers provide these fields as well. */
    const wchar_t* mapping_dir;
    const wchar_t* result_path;
    const wchar_t* adapter_module;
} SpindleRuntimeInitParams;

SPINDLE_RUNTIME_API int32_t SPINDLE_CALL SpindleRuntimeInitialize(
    const SpindleRuntimeInitParams* params);

SPINDLE_RUNTIME_API void SPINDLE_CALL SpindleRuntimeShutdown(void);

SPINDLE_RUNTIME_API uint32_t SPINDLE_CALL SpindleRuntimeGetAbiVersion(void);

#ifdef __cplusplus
}
#endif

#endif
