#ifndef SPINDLE_GENSHIN_H
#define SPINDLE_GENSHIN_H

#include <spindle/spindle.h>

#ifdef __cplusplus
extern "C" {
#endif

#define SPINDLE_GENSHIN_API_VERSION 1u
#define SPINDLE_GENSHIN_EVENT_GAME_READY "genshin:game_ready"
#define SPINDLE_GENSHIN_EVENT_FRAME_END "genshin:frame_end"

typedef struct SpindleGenshinFrameEvent {
    uint32_t struct_size;
    uint32_t abi_version;
    uint64_t frame_index;
    uint64_t timestamp_ns;
} SpindleGenshinFrameEvent;

typedef struct SpindleGenshinApi {
    uint32_t struct_size;
    uint32_t abi_version;

    /* Call the native UnityEngine.Application target-frame-rate setter. */
    int32_t (SPINDLE_CALL *set_target_frame_rate)(int32_t value);

    /* Call the native UnityEngine.Application target-frame-rate getter. */
    int32_t (SPINDLE_CALL *get_target_frame_rate)(int32_t* out_value);
} SpindleGenshinApi;

static inline const SpindleGenshinApi* spindle_genshin_api(const SpindleModContext* context) {
    if (context == NULL || context->adapter_api == NULL) return NULL;
    const SpindleGenshinApi* api = (const SpindleGenshinApi*)context->adapter_api;
    if (api->struct_size < sizeof(SpindleGenshinApi) ||
        api->abi_version != SPINDLE_GENSHIN_API_VERSION) {
        return NULL;
    }
    return api;
}

#ifdef __cplusplus
}
#endif

#endif  // SPINDLE_GENSHIN_H
