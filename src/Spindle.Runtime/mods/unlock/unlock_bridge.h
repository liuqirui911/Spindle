#pragma once
#include <spindle/spindle.h>
#include <cstdint>
#include <string>

namespace unlock_bridge {
bool Resolve(const char* target_id, uintptr_t* out_address);
void* ResolveTarget(const char* target_id);
void SetConfigDir(const wchar_t* dir);
const wchar_t* ConfigDir();
void Log(int32_t level, const char* fmt, ...);
void ShowToggleToast(const char* title, const char* message, bool enabled);

/* Hook installation goes through Spindle Mod API so every handle participates
   in the Runtime hook chain and can be rolled back on shutdown. */
bool AttachHook(const char* target_id, void* detour, void** out_original,
                const char* label = nullptr, SpindleHookHandle* out_handle = nullptr);
bool AttachInstruction(const char* target_id, SpindleInstructionHookCallback callback,
                       const char* label = nullptr, SpindleHookHandle* out_handle = nullptr);
bool AttachApi(const char* module_name, const char* function_name, void* detour,
               void** out_original, const char* label = nullptr,
               SpindleHookHandle* out_handle = nullptr);
bool RemoveHook(SpindleHookHandle handle);
bool EnableAllHooks();
void RemoveAllHooks();
}
