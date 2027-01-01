#ifndef SPINDLE_FSR_BRIDGE_H
#define SPINDLE_FSR_BRIDGE_H

#include <stdint.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Capability bits returned by the fsr_bridge host mod.
   The Runtime/unlock module can query the export through mod_symbol and
   skip its own UpdateInnerTarget hook when render scale is owned by Bridge. */
#define SPINDLE_FSR_BRIDGE_CAPS_UPSCALE      0x00000001u
#define SPINDLE_FSR_BRIDGE_CAPS_RENDER_SCALE 0x00000002u

#define SPINDLE_FSR_BRIDGE_MOD_ID            "fsr_bridge"
#define SPINDLE_FSR_BRIDGE_CAPS_EXPORT       "spindle_fsr_bridge_caps"

#ifdef __cplusplus
}
#endif

#endif
