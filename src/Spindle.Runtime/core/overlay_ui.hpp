#ifndef SPINDLE_OVERLAY_UI_HPP
#define SPINDLE_OVERLAY_UI_HPP

#include <cstddef>
#include <cstdint>
#include <string>
#include <vector>

namespace spindle::overlay {

/* Snapshot of one loaded mod, passed from Runtime Core to the overlay so it can
   discover per-mod UI schemas (spindle.ui.json) and config files. */
struct ModSource {
    std::string id;
    std::wstring mod_dir;
    std::wstring config_dir;
};

/* Runtime-owned callbacks. All function pointers are optional; the overlay
   degrades gracefully when one is missing. The Host is copied on Initialize. */
struct Host {
    std::wstring config_dir;
    std::string runtime_version;
    bool (*ensure_minhook)() = nullptr;
    bool (*resolve_symbol)(const char* symbol, uintptr_t* out_address) = nullptr;
    int32_t (*event_emit)(const char* event_id, const void* payload, size_t payload_size) = nullptr;
    void (*collect_mods)(std::vector<ModSource>& out) = nullptr;
    bool (*get_game_target_fps)(int32_t* out) = nullptr;
    void (*log)(int32_t level, const char* message) = nullptr;
};

/* Installs the IDXGISwapChain::Present hooks and the game-window subclass. Must
   be called from the game thread after the adapter initialized MinHook (first
   GameManager.Update is the current call site). Returns false and leaves the
   runtime untouched when the D3D11 path is unavailable. */
bool Initialize(const Host& host);

/* Removes the hooks/subclass and releases all GDI+/D3D resources. Safe to call
   when Initialize failed or was never called. */
void Shutdown();

bool IsInitialized();

/* Called once per game frame on the main thread (from genshin:frame_end).
   Applies pending loader-owned game-side toggles such as UID hiding. */
void OnGameFrame();

/* Called on the main thread when the game reports first-frame readiness
   (genshin:game_ready). Shows the transient Bind Indicator so the player knows
   which key opens the overlay and which fallback chord always works. */
void OnGameReady();

/* Shows a transient toast in the bottom-right stack used by Loader switches.
   Thread-safe; works whether the loader panel is open or closed. Multiple
   calls expand into up to four stacked cards (oldest on top, newest fixed at
   the bottom); the same title + severity refreshes its card, increments the
   xN count badge, and moves it to the bottom. Every card keeps its own timer
   and slides out independently. Strings are UTF-8 and may be null. severity
   follows SpindleToastSeverity (0 info, 1 warn, 2 error). duration_ms <= 0
   uses the default 2600 ms; values clamp to 500..10000. */
void ShowToast(const char* title, const char* message, const char* keycap,
               int32_t severity, int32_t duration_ms);

}  // namespace spindle::overlay

#endif  // SPINDLE_OVERLAY_UI_HPP
