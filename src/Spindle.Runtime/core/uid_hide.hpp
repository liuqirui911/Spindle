#ifndef SPINDLE_UID_HIDE_HPP
#define SPINDLE_UID_HIDE_HPP

#include <cstdint>

namespace spindle::uid_hide {

/* Runtime-owned callbacks used by the built-in Genshin UID hider. */
struct Host {
    bool (*ensure_minhook)() = nullptr;
    bool (*resolve_symbol)(const char* symbol, uintptr_t* out_address) = nullptr;
    void (*log)(int32_t level, const char* message) = nullptr;
};

/* Resolves UnityEngine.UI.Text targets and installs MinHook detours. The
   OnPopulateMesh hook suppresses the UID text mesh, OnDisable untracks it,
   and OnGameFrame applies pending show/hide toggles on the game thread.
   Returns false (leaving no hooks) when the target set is unavailable. */
bool Initialize(const Host& host);

/* Disables/removes the hooks and clears tracked Text objects. */
void Shutdown();

/* Thread-safe request from the overlay UI. Applied on the next main-thread
   OnGameFrame or immediately when a matching UID Text rebuilds. */
void SetEnabled(bool enabled);
bool IsEnabled();
bool IsAvailable();

/* Must be called on the game's main thread once per frame (genshin:frame_end). */
void OnGameFrame();

}  // namespace spindle::uid_hide

#endif  // SPINDLE_UID_HIDE_HPP
