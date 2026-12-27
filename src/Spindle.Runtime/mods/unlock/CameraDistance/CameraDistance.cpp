#include "CameraDistance.h"
#include "../Config/Config.h"
#include "../unlock_bridge.h"
#include "../Patterns/Patterns.h"
#include "../Patterns/Game73.h"
#include "../Visual/Visual.h"
#include "../Scanner/Scanner.h"
#include <algorithm>
#include <cmath>
#include <cstdint>
#include <iostream>

namespace CameraDistance
{
    namespace
    {
        using namespace Offsets::CameraDistance;
        using Collect = void(__fastcall*)(void*, double, void*, void*, void*, void*);
        using InitializeRadius = void(__fastcall*)(void*, double, void*, void*, void*);
        using IsRadiusMode = bool(__fastcall*)(const void*, int, void*);
        Collect g_Collect = nullptr;
        InitializeRadius g_InitializeRadius = nullptr;
        IsRadiusMode g_IsRadiusMode = nullptr;
        uint32_t g_GlobalConfig = 0;
        uint32_t g_MinimumDistance = 0;

        // PipelineCameraGlobalConfig: ordinary follow limits and the native
        // settings interpolation endpoints. Vehicle/special limits are untouched.
        constexpr size_t kLimitCount = sizeof(MaximumFields) / sizeof(MaximumFields[0]);

        struct SavedLimits
        {
            uint8_t* config = nullptr;
            float values[kLimitCount] = {};
            size_t written = 0;
        };

        void RestoreLimits(SavedLimits& saved)
        {
            // Each address belongs to the current synchronous native call.
            // Never retain a managed config pointer across frames/map changes.
            for (size_t i = 0; i < saved.written; ++i)
            {
                *reinterpret_cast<float*>(saved.config + MaximumFields[i]) = saved.values[i];
            }
            saved.written = 0;
        }

        bool ApplyLimits(void* self, void* state, SavedLimits& saved)
        {
            const auto& cfg = Config::Get();
            if (!cfg.enable_camera_distance || !std::isfinite(cfg.camera_max_distance) ||
                IsCameraPageActiveFromEvents() ||
                !self || !state || !g_IsRadiusMode || !g_GlobalConfig || !g_MinimumDistance)
                return false;

            __try
            {
                auto* input = static_cast<uint8_t*>(state);
                // PHHOPIKPLKB is passed unboxed (dump offsets minus 0x10).
                // Normal=0; preserve Parallel/Cinema and scripted radius blends.
                if (*reinterpret_cast<int*>(input + StateMode) != 0 ||
                    *reinterpret_cast<int*>(input + StateBlend) != 0 ||
                    !g_IsRadiusMode(input + StateRadiusMode, 0, nullptr))
                    return false;

                auto* global = *reinterpret_cast<uint8_t**>(static_cast<uint8_t*>(self) +
                    g_GlobalConfig);
                if (!global) return false;
                const float minimum = *reinterpret_cast<float*>(global + g_MinimumDistance);
                if (!std::isfinite(minimum) || minimum <= 0.0f || minimum >= 6.0f) return false;

                // Read and validate the complete snapshot before the first write.
                for (size_t i = 0; i < kLimitCount; ++i)
                {
                    saved.values[i] = *reinterpret_cast<float*>(global + MaximumFields[i]);
                    if (!std::isfinite(saved.values[i]) || saved.values[i] < minimum ||
                        saved.values[i] > 100.0f)
                        return false;
                }
                saved.config = global;
                const float maximum = (std::max)(6.0f, cfg.camera_max_distance);
                for (size_t i = 0; i < kLimitCount; ++i)
                {
                    *reinterpret_cast<float*>(global + MaximumFields[i]) = maximum;
                    saved.written = i + 1;
                }
                return true;
            }
            __except (EXCEPTION_EXECUTE_HANDLER)
            {
                RestoreLimits(saved);
                return false;
            }
        }

        void __fastcall HookCollect(void* self, double dt, void* state, void* extra,
                                    void* context, void* method)
        {
            SavedLimits saved;
            ApplyLimits(self, state, saved);
            __try
            {
                // Let the game's saved distance ratio choose the ideal radius.
                g_Collect(self, dt, state, extra, context, method);
            }
            __finally
            {
                RestoreLimits(saved);
            }
        }

        void __fastcall HookInitializeRadius(void* self, double dt, void* state,
                                             void* extra, void* method)
        {
            SavedLimits saved;
            ApplyLimits(self, state, saved);
            __try
            {
                // Native Zoom/collision/damping still resolve the final radius.
                g_InitializeRadius(self, dt, state, extra, method);
            }
            __finally
            {
                RestoreLimits(saved);
            }
        }
    }

    void Init()
    {
        auto* collect = Game73::DistanceCollect.Resolve();
        auto* radius = Game73::InitializeRadius.Resolve();
        auto* mode = Game73::IsRadiusMode.Resolve();
        auto* config = Game73::DistanceConfig.Resolve();
        // GlobalConfig and MinimumDistance are embedded in the mapped
        // DistanceConfig instruction pair. The remaining limit array is
        // selected below only when those two structural fields are valid.
        const uint32_t globalConfig = config ? Scanner::ReadU8(config, 3) : 0;
        const uint32_t minimumDistance = config ? Scanner::ReadU8(config, 0x14) : 0;
        if (!collect || !radius || !mode || !Game73::DistanceWrite.Resolve() ||
            !config || !Game73::RadiusWrite.Resolve() ||
            globalConfig < 0x8 || globalConfig > 0xFF ||
            minimumDistance < 0x8 || minimumDistance > 0xFF)
        {
            std::cout << "[WARN] Camera distance layout unsupported; native distance unchanged.\n";
            return;
        }
        g_GlobalConfig = globalConfig;
        g_MinimumDistance = minimumDistance;
        g_IsRadiusMode = reinterpret_cast<IsRadiusMode>(mode);
        SpindleHookHandle collect_handle = 0;
        if (!unlock_bridge::AttachHook(Game73::DistanceCollect.id,
                reinterpret_cast<void*>(HookCollect), reinterpret_cast<void**>(&g_Collect),
                "DistanceCollect", &collect_handle))
        {
            std::cout << "[WARN] Camera distance Collect hook failed.\n";
            return;
        }
        if (!unlock_bridge::AttachHook(Game73::InitializeRadius.id,
                reinterpret_cast<void*>(HookInitializeRadius),
                reinterpret_cast<void**>(&g_InitializeRadius), "InitializeRadius"))
        {
            unlock_bridge::RemoveHook(collect_handle);
            g_Collect = nullptr;
            std::cout << "[WARN] Camera distance radius hook failed; Collect hook removed.\n";
            return;
        }
        // Install while disabled too, so config reload can enable the feature.
        std::cout << "[SCAN] Third-person camera distance hooks ready (experimental, Spindle API).\n";
    }
}
