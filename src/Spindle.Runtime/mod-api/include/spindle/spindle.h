#ifndef SPINDLE_SPINDLE_H
#define SPINDLE_SPINDLE_H

#include <stddef.h>
#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

#define SPINDLE_MOD_ABI_VERSION 1u
#define SPINDLE_HOOK_FLAG_ENABLE_NOW 0x00000001u

#if defined(_WIN32)
#  define SPINDLE_CALL __cdecl
#  if defined(__cplusplus)
#    define SPINDLE_MOD_EXPORT extern "C" __declspec(dllexport)
#  else
#    define SPINDLE_MOD_EXPORT __declspec(dllexport)
#  endif
#else
#  define SPINDLE_CALL
#  define SPINDLE_MOD_EXPORT
#endif

typedef enum SpindleStatus {
    SPINDLE_OK = 0,
    SPINDLE_ERR_INVALID_ARGUMENT = 1,
    SPINDLE_ERR_INVALID_STATE = 2,
    SPINDLE_ERR_NOT_FOUND = 3,
    SPINDLE_ERR_CONFLICT = 4,
    SPINDLE_ERR_UNSUPPORTED = 5,
    SPINDLE_ERR_NOT_IMPLEMENTED = 6,
    SPINDLE_ERR_IO = 7,
    SPINDLE_ERR_PARSE = 8,
    SPINDLE_ERR_ABI = 9,
    SPINDLE_ERR_GAME_VERSION = 10,
    SPINDLE_ERR_MAPPING = 11,
    SPINDLE_ERR_PROLOGUE = 12,
    SPINDLE_ERR_HOOK = 13,
    SPINDLE_ERR_INJECTION = 14,
    SPINDLE_ERR_TIMEOUT = 15,
    SPINDLE_ERR_MANIFEST = 16,
    SPINDLE_ERR_DEPENDENCY = 17
} SpindleStatus;

typedef enum SpindleLogLevel {
    SPINDLE_LOG_TRACE = 0,
    SPINDLE_LOG_DEBUG = 1,
    SPINDLE_LOG_INFO = 2,
    SPINDLE_LOG_WARN = 3,
    SPINDLE_LOG_ERROR = 4
} SpindleLogLevel;

typedef uint64_t SpindleHookHandle;
typedef uint64_t SpindleSubscription;
typedef struct SpindleModContext SpindleModContext;

#define SPINDLE_EVENT_ABI_VERSION 1u

/* Loader overlay events. Payload structs are defined below. Emitted by the
   Spindle Runtime built-in overlay on the thread that presents frames (usually
   the game's render thread) for config changes and overlay visibility. */
#define SPINDLE_EVENT_CONFIG_CHANGED "spindle:config_changed"
#define SPINDLE_EVENT_OVERLAY_VISIBILITY "spindle:overlay_visibility"
/* Mods may emit this event to show a transient right-side toast in the Loader
   overlay, including while the loader panel is closed (for example when an
   in-game hotkey toggles a feature). Payload: SpindleToastEvent. */
#define SPINDLE_EVENT_TOAST "spindle:toast"

typedef enum SpindleToastSeverity {
    SPINDLE_TOAST_INFO = 0,
    SPINDLE_TOAST_WARN = 1,
    SPINDLE_TOAST_ERROR = 2
} SpindleToastSeverity;

typedef struct SpindleConfigChangedEvent {
    uint32_t struct_size;
    uint32_t abi_version;
    const char* mod_id;       /* target mod id, e.g. "spindle.sample.fps_unlock" */
    const char* config_file;  /* config file name inside the mod's config dir */
    const char* key;          /* changed key, or "" when the whole file is reloaded */
} SpindleConfigChangedEvent;

typedef struct SpindleOverlayVisibilityEvent {
    uint32_t struct_size;
    uint32_t abi_version;
    int32_t visible;          /* 1 when the loader overlay opened, 0 when closed */
} SpindleOverlayVisibilityEvent;

typedef struct SpindleToastEvent {
    uint32_t struct_size;
    uint32_t abi_version;
    const char* title;        /* UTF-8, shown as the bold title */
    const char* message;      /* UTF-8, shown below the title */
    const char* keycap;       /* UTF-8, e.g. "ON", "OFF", "HOLD" */
    int32_t severity;         /* SpindleToastSeverity */
    int32_t duration_ms;      /* 0 uses the default 2600 ms; clamped 500..10000 */
} SpindleToastEvent;

typedef void (SPINDLE_CALL *SpindleEventCallback)(
    const SpindleModContext* context,
    const char* event_id,
    const void* payload,
    size_t payload_size,
    void* user);

typedef struct SpindleHookOptions {
    uint32_t struct_size;
    const char* signature;
    int32_t priority;
    uint32_t flags;
} SpindleHookOptions;

/* Raw register context for instruction-level hooks. The callback runs with
   the code page's registers captured in this structure. Return the address to
   continue at: ctx->original executes the original instruction(s) through the
   Runtime hook chain, ctx->resume_address skips the hooked instruction(s), or
   any custom target (for example an in-function branch) can be returned.
   Modifications to general-purpose register fields (except rsp) and rflags are
   applied before jumping. rsp and rip are read-only metadata; the thunk always
   restores the original stack pointer. The callback must not throw C++ exceptions
   and must return a non-zero executable address. The thunk preserves GPRs, RFLAGS,
   XMM0-XMM5 (low 128 bits) and MXCSR; it does not preserve YMM/AVX upper halves,
   so instruction hooks should only target code that does not keep live AVX state. */
#define SPINDLE_HOOK_CONTEXT_ABI_VERSION 1u
typedef struct SpindleCpuContext {
    uint32_t struct_size;
    uint32_t abi_version;
    uint64_t rax;
    uint64_t rbx;
    uint64_t rcx;
    uint64_t rdx;
    uint64_t rsi;
    uint64_t rdi;
    uint64_t rbp;
    uint64_t rsp;             /* stack pointer at the hook point */
    uint64_t r8;
    uint64_t r9;
    uint64_t r10;
    uint64_t r11;
    uint64_t r12;
    uint64_t r13;
    uint64_t r14;
    uint64_t r15;
    uint64_t rflags;
    uint64_t rip;             /* hooked instruction address */
    uint64_t resume_address;  /* address after all relocated instructions */
    uint64_t original;        /* next hook / native trampoline */
} SpindleCpuContext;

typedef uintptr_t (SPINDLE_CALL *SpindleInstructionHookCallback)(SpindleCpuContext* context);

typedef struct SpindleApi {
    uint32_t struct_size;
    uint32_t abi_version;

    void (SPINDLE_CALL *log)(
        const SpindleModContext* context,
        int32_t level,
        const char* message);

    int32_t (SPINDLE_CALL *resolve_symbol)(
        const SpindleModContext* context,
        const char* symbol_id,
        uintptr_t* out_address,
        const char** out_signature);

    int32_t (SPINDLE_CALL *hook_attach)(
        const SpindleModContext* context,
        const char* target_id,
        void* detour,
        void** out_original,
        const SpindleHookOptions* options,
        SpindleHookHandle* out_handle);

    int32_t (SPINDLE_CALL *hook_enable)(SpindleHookHandle handle);
    int32_t (SPINDLE_CALL *hook_disable)(SpindleHookHandle handle);
    int32_t (SPINDLE_CALL *hook_remove)(SpindleHookHandle handle);

    int32_t (SPINDLE_CALL *event_subscribe)(
        const SpindleModContext* context,
        const char* event_id,
        SpindleEventCallback callback,
        void* user,
        int32_t priority,
        SpindleSubscription* out_subscription);

    int32_t (SPINDLE_CALL *event_unsubscribe)(SpindleSubscription subscription);

    int32_t (SPINDLE_CALL *event_emit)(
        const SpindleModContext* context,
        const char* event_id,
        const void* payload,
        size_t payload_size);

    void* (SPINDLE_CALL *mod_symbol)(
        const SpindleModContext* context,
        const char* mod_id,
        const char* export_name);

    /* Attach a callback to a mapped instruction target (function entry or a
       mid-function instruction). The target must carry prologue metadata and
       is installed through the same Runtime hook chain as hook_attach. */
    int32_t (SPINDLE_CALL *hook_attach_instruction)(
        const SpindleModContext* context,
        const char* target_id,
        SpindleInstructionHookCallback callback,
        const SpindleHookOptions* options,
        SpindleHookHandle* out_handle);

    /* Attach a detour to an imported API exported by a loaded module (for
       example user32.dll!SetCursor). Managed by the Runtime hook chain. */
    int32_t (SPINDLE_CALL *hook_attach_api)(
        const SpindleModContext* context,
        const char* module_name,
        const char* function_name,
        void* detour,
        void** out_original,
        const SpindleHookOptions* options,
        SpindleHookHandle* out_handle);
} SpindleApi;

/* Capability probe for fields appended to the tail of SpindleApi. Mods must
   use this before reading newer members, so a newer Mod DLL can still run
   against an older Runtime with a shorter SpindleApi struct. */
#define SPINDLE_API_HAS(api, member) \
    ((api) != NULL && (api)->struct_size >= \
        offsetof(SpindleApi, member) + sizeof(((const SpindleApi*)0)->member))

struct SpindleModContext {
    uint32_t struct_size;
    uint32_t abi_version;
    const char* id;
    const char* version;
    const wchar_t* mod_dir;
    const wchar_t* config_dir;
    const SpindleApi* api;
    const void* adapter_api;
};

typedef void (SPINDLE_CALL *SpindleModEntrypointFn)(const SpindleModContext* context);

#ifdef __cplusplus
}
#endif

#endif
