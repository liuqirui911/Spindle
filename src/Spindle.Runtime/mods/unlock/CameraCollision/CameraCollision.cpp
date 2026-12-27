#include "CameraCollision.h"
#include "../CameraOffset/CameraOffset.h"
#include "../Config/Config.h"
#include "../Core/Hooks.h"
#include "../unlock_bridge.h"
#include "../Patterns/Patterns.h"
#include "../Patterns/Game73.h"
#include "../Visual/Visual.h"
#include "../Scanner/Scanner.h"
#include <cmath>
#include <cstdint>
#include <cstring>
#include <iostream>

namespace CameraCollision
{
    namespace
    {
        // The common native camera protector; input/output pose fields are shared.
        using Tick = void(__fastcall*)(void*, double, void*, void*, void*, void*, void*);
        Tick g_Tick = nullptr;
        uint32_t g_SkipProtection = 0;
        uint32_t g_LookAt = 0;
        using Vector = CameraOffset::Offset;
        using namespace Offsets::CameraCollision;

        struct CallState
        {
            uint8_t* input = nullptr;
            uint8_t originalSkip = 0;
            bool skipWritten = false;
        };

        bool Finite(const Vector& v)
        {
            return std::isfinite(v.x) && std::isfinite(v.y) && std::isfinite(v.z);
        }

        Vector Shift(const Vector& v, const Vector& offset)
        {
            return {v.x + offset.x, v.y + offset.y, v.z + offset.z};
        }

        void PrepareCall(void* input, void* output, double dt, CallState& call)
        {
            if (!Config::Get().disable_camera_collision && !CameraOffset::HasPendingOffset()) return;
            if (!input || !output || IsCameraPageActiveFromEvents())
            {
                CameraOffset::SuspendImmediately();
                return;
            }
            __try
            {
                auto* state = static_cast<uint8_t*>(input);
                auto* pose = static_cast<uint8_t*>(output);
                // Normal follow cameras share this protector, including combat,
                // climb and flight. Parallel/Cinema are separate native modes.
                if (*reinterpret_cast<int*>(state + CameraMode) != 0)
                {
                    CameraOffset::SuspendImmediately();
                    return;
                }
                const auto skip = state[g_SkipProtection];
                if (skip > 1 || state[EventTarget] > 1) return;

                if (CameraOffset::HasPendingOffset())
                {
                    const double fov = *reinterpret_cast<double*>(pose);
                    if (std::isfinite(fov) && fov > 30.0 && state[EventTarget] == 0)
                    {
                        // Check cached UI eligibility on the actual frame callback,
                        // so leaving aim/dialogue does not require another FOV event.
                        CameraOffset::Tick(Hooks::CanApplyCameraOffset(), false);
                        CameraOffset::Rotation rotation;
                        std::memcpy(&rotation, pose + Orientation, sizeof(rotation));
                        Vector offset;
                        if (CameraOffset::GetWorldOffset(dt, rotation, offset))
                        {
                            Vector desired, position, lookAt, cameraUp;
                            std::memcpy(&desired, state + DesiredPosition, sizeof(desired));
                            std::memcpy(&position, pose + Position, sizeof(position));
                            std::memcpy(&lookAt, pose + g_LookAt, sizeof(lookAt));
                            std::memcpy(&cameraUp, pose + CameraUp, sizeof(cameraUp));
                            // Translate every pose anchor together. The native tick copies
                            // pose+0x18 into the output look-at; shifting only pose+0xA8 made
                            // the camera chase its old target, which turned horizontal X
                            // offsets into a feedback orbit. Keep position, current look-at
                            // and CameraStateData.Up on the same translated basis.
                            desired = Shift(desired, offset);
                            position = Shift(position, offset);
                            lookAt = Shift(lookAt, offset);
                            cameraUp = Shift(cameraUp, offset);
                            if (Finite(desired) && Finite(position) && Finite(lookAt) &&
                                Finite(cameraUp))
                            {
                                std::memcpy(state + DesiredPosition, &desired, sizeof(desired));
                                std::memcpy(pose + CameraUp, &cameraUp, sizeof(cameraUp));
                                std::memcpy(pose + Position, &position, sizeof(position));
                                std::memcpy(pose + g_LookAt, &lookAt, sizeof(lookAt));
                            }
                        }
                    }
                    else
                    {
                        // Retain the offset module's existing aim/script exclusions.
                        CameraOffset::SuspendImmediately();
                    }
                }

                if (Config::Get().disable_camera_collision)
                {
                    call.input = state;
                    call.originalSkip = skip;
                    state[g_SkipProtection] = 1;
                    call.skipWritten = true;
                }
            }
            __except (EXCEPTION_EXECUTE_HANDLER)
            {
                // Unsupported/invalid state keeps the original native call.
            }
        }

        void __fastcall HookTick(void* self, double dt, void* input, void* output,
                                 void* extra, void* context, void* method)
        {
            CallState call;
            PrepareCall(input, output, dt, call);
            __try
            {
                // Offset is already in the desired pose. Walls/ground, radius
                // recovery, near-plane handling and damping resolve it natively.
                g_Tick(self, dt, input, output, extra, context, method);
            }
            __finally
            {
                if (call.skipWritten) call.input[g_SkipProtection] = call.originalSkip;
            }
        }
    }

    void Init()
    {
        auto* tick = Game73::CollisionTick.Resolve();
        auto* guard = Game73::CollisionGuard.Resolve();
        auto* lookAt = Game73::CollisionLookAt.Resolve();
        const uint32_t skipProtection = guard ? Scanner::ReadU32(guard, 2) : 0;
        const uint32_t lookAtOffset = lookAt ? Scanner::ReadU32(lookAt, 3) : 0;
        if (!tick || !guard || !lookAt ||
            skipProtection < 0x20 || skipProtection > 0x100000 ||
            lookAtOffset < 0x20 || lookAtOffset > 0x100000)
        {
            std::cout << "[WARN] Native camera protector layout unsupported; offset/collision options unavailable.\n";
            return;
        }
        g_SkipProtection = skipProtection;
        g_LookAt = lookAtOffset;
        if (!unlock_bridge::AttachHook(Game73::CollisionTick.id,
                reinterpret_cast<void*>(HookTick), reinterpret_cast<void**>(&g_Tick),
                "CollisionTick"))
        {
            g_SkipProtection = 0;
            g_LookAt = 0;
            std::cout << "[WARN] Native camera protector hook failed.\n";
            return;
        }
        // Always install, including when both options are initially disabled.
        std::cout << "[SCAN] Native third-person camera offset/collision hook ready (experimental).\n";
    }
}
