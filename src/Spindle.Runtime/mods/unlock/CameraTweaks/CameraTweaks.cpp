#include "CameraTweaks.h"

#include "../Config/Config.h"
#include "../unlock_bridge.h"
#include "../Patterns/Patterns.h"
#include "../Patterns/Game73.h"
#include "../Scanner/Scanner.h"

#include <Windows.h>
#include <cmath>
#include <cstdint>
#include <cstring>
#include <iostream>

namespace CameraTweaks
{
    namespace
    {
        using namespace Offsets::CameraTweaks;
        using BlenderTick = void (__fastcall*)(void*, float);
        BlenderTick g_OriginalBlenderTick = nullptr;
        using ViewInput = void(__fastcall*)(void*, uint64_t, bool, bool, void*);
        ViewInput g_OriginalViewInput = nullptr;
        void** g_InputRootSlot = nullptr;
        using ViewDispatch = void(__fastcall*)(void*, uint64_t, void*);
        using ViewSensitivity = float(__fastcall*)(void*, void*);
        using ViewDeltaTime = float(__fastcall*)();
        using ViewEventDispatch = void(__fastcall*)(void*, void*, void*);
        ViewDispatch g_OriginalViewDispatch = nullptr;
        ViewSensitivity g_HorizontalSensitivity = nullptr, g_VerticalSensitivity = nullptr;
        ViewDeltaTime g_ViewDeltaTime = nullptr;
        ViewEventDispatch g_ViewEventDispatch = nullptr;
        const uint8_t* g_ViewDispatchHotfix = nullptr;
        float g_ViewMinimumSquared = 0, g_ViewRadians = 0, g_ViewTimeBias = 0;
        uint32_t g_InputManagerSlot = 0;
        uint32_t g_ViewInputActive = 0;
        uint32_t g_ViewInputBinding = 0;
        uint32_t g_ViewInputEvent = 0;
        uint32_t g_ViewBindingOwner = 0;
        uint32_t g_ViewBindingTarget = 0;
        uint32_t g_BlenderDuration = 0;
        uint32_t g_BlenderElapsed = 0;
        thread_local bool g_PreserveSmallViewInput = false;

        bool PlausibleField(uint32_t value, uint32_t minimum = 0x8)
        {
            return value >= minimum && value <= 0x1000000;
        }

        int InputMode()
        {
            __try
            {
                if (!g_InputRootSlot || !*g_InputRootSlot || !g_InputManagerSlot) return 0;
                auto* manager = *reinterpret_cast<uint8_t**>(static_cast<uint8_t*>(*g_InputRootSlot) +
                    g_InputManagerSlot);
                return manager ? *reinterpret_cast<int*>(manager + InputModeField) : 0;
            }
            __except (EXCEPTION_EXECUTE_HANDLER) { return 0; }
        }

        void __fastcall HookViewInput(void* self, uint64_t input, bool smooth, bool sensitivity, void* method)
        {
            const bool preserve = Config::Get().disable_camera_smooth && InputMode() == KeyboardMouseMode;
            const bool previous = g_PreserveSmallViewInput;
            g_PreserveSmallViewInput = preserve;
            if (preserve) smooth = false;
            __try { g_OriginalViewInput(self, input, smooth, sensitivity, method); }
            __finally { g_PreserveSmallViewInput = previous; }
        }

        bool IsSmallViewInput(uint64_t input)
        {
            float value[2]; memcpy(value, &input, sizeof(value));
            return std::isfinite(value[0]) && std::isfinite(value[1]) &&
                (value[0] != 0 || value[1] != 0) &&
                value[0] * value[0] + value[1] * value[1] < g_ViewMinimumSquared;
        }

        bool PrepareSmallViewInput(void* self)
        {
            __try
            {
                // Keep the native hotfix route and the two live-binding checks.
                if (!self || !g_ViewDispatchHotfix || *g_ViewDispatchHotfix ||
                    !g_ViewInputBinding || !g_ViewBindingOwner || !g_ViewBindingTarget) return false;
                auto* bytes = static_cast<uint8_t*>(self);
                auto* binding = *reinterpret_cast<uint8_t**>(bytes + g_ViewInputBinding);
                if (!binding || !*reinterpret_cast<void**>(binding + g_ViewBindingOwner) ||
                    !*reinterpret_cast<void**>(binding + g_ViewBindingTarget)) return false;
                return true;
            }
            __except (EXCEPTION_EXECUTE_HANDLER) { return false; }
        }

        void __fastcall HookViewDispatch(void* self, uint64_t input, void* method)
        {
            if (!g_PreserveSmallViewInput || !IsSmallViewInput(input) || !PrepareSmallViewInput(self))
            {
                g_OriginalViewDispatch(self, input, method);
                return;
            }
            // Only replace the native near-zero rejection. Use its getters,
            // float operation order, reusable event and dispatcher unchanged.
            float value[2]; memcpy(value, &input, sizeof(value));
            auto* bytes = static_cast<uint8_t*>(self);
            bytes[g_ViewInputActive] = 1;
            const auto event = g_ViewInputEvent;
            const float horizontal = g_HorizontalSensitivity(self, nullptr);
            const float dx = ((-value[0] * horizontal) * g_ViewRadians) / (g_ViewDeltaTime() + g_ViewTimeBias);
            *reinterpret_cast<double*>(bytes + event + 8) = dx;
            const float vertical = g_VerticalSensitivity(self, nullptr);
            const float dy = ((-value[1] * vertical) * g_ViewRadians) / (g_ViewDeltaTime() + g_ViewTimeBias);
            *reinterpret_cast<double*>(bytes + event + 16) = dy;
            g_ViewEventDispatch(self, bytes + event, nullptr);
        }

        uint8_t* Relative(uint8_t* instruction, size_t displacement, size_t length)
        {
            int32_t relative = 0; memcpy(&relative, instruction + displacement, sizeof(relative));
            return instruction + length + relative;
        }

        bool ResolveViewDispatch(uint8_t* dispatch)
        {
            // 7.3 stores the binding and event through RCX and RDI. The
            // guarded conversion includes both getter calls and the tail jump.
            // Field displacements are read from the mapping-resolved instruction
            // bytes instead of being copied into a separate fixed offset table.
            auto gate = Game73::DispatchGate.Resolve();
            auto convert = Game73::DispatchConvert.Resolve();
            if (!dispatch || !gate || !convert) return false;
            const uint32_t active = Scanner::ReadU32(gate, 0x0E);
            const uint32_t binding = Scanner::ReadU32(gate, 0x15);
            const uint32_t owner = Scanner::ReadU8(gate, 0x21);
            const uint32_t target = Scanner::ReadU8(gate, 0x28);
            const uint32_t event = Scanner::ReadU32(convert, 3);
            const uint32_t event8 = Scanner::ReadU32(convert, 0x57);
            const uint32_t event16 = Scanner::ReadU32(convert, 0x8D);
            if (!PlausibleField(active, 0x20) || !PlausibleField(binding) ||
                !PlausibleField(owner) || !PlausibleField(target) ||
                !PlausibleField(event, 0x20) ||
                event > 0x1000000 - 16 || event8 != event + 8 || event16 != event + 16)
                return false;

            auto horizontal = Game73::HorizontalSensitivity.Resolve();
            auto vertical = Game73::VerticalSensitivity.Resolve();
            auto delta = Game73::DeltaTime.Resolve();
            auto send = Game73::SendEvent.Resolve();
            if (!horizontal || !vertical || !delta || !send ||
                Relative(convert + 0x0A, 1, 5) != horizontal ||
                Relative(convert + 0x5E, 1, 5) != vertical ||
                Relative(convert + 0x12, 1, 5) != delta ||
                Relative(convert + 0x66, 1, 5) != delta ||
                Relative(convert + 0xC3, 1, 5) != send) return false;

            memcpy(&g_ViewMinimumSquared, Relative(gate, 4, 8), sizeof(float));
            memcpy(&g_ViewRadians, Relative(convert + 0x2A, 5, 9), sizeof(float));
            memcpy(&g_ViewTimeBias, Relative(convert + 0x38, 5, 9), sizeof(float));
            if (g_ViewMinimumSquared != 0.00001f * 0.00001f ||
                g_ViewRadians != 0.017453292f || g_ViewTimeBias != 0.0001f) return false;
            g_HorizontalSensitivity = reinterpret_cast<ViewSensitivity>(horizontal);
            g_VerticalSensitivity = reinterpret_cast<ViewSensitivity>(vertical);
            g_ViewDeltaTime = reinterpret_cast<ViewDeltaTime>(delta);
            g_ViewEventDispatch = reinterpret_cast<ViewEventDispatch>(send);
            g_ViewDispatchHotfix = Relative(dispatch + 0x2C, 2, 7);
            g_ViewInputActive = active;
            g_ViewInputBinding = binding;
            g_ViewBindingOwner = owner;
            g_ViewBindingTarget = target;
            g_ViewInputEvent = event;
            return true;
        }

        void __fastcall HookBlenderTick(void* self, float deltaTime)
        {
            if (self && deltaTime >= 0.0f && Config::Get().disable_camera_blend)
            {
                __try
                {
                    auto* state = static_cast<uint8_t*>(self);
                    if (g_BlenderDuration && g_BlenderElapsed)
                    {
                        const float duration = *reinterpret_cast<float*>(state + g_BlenderDuration);
                        if (std::isfinite(duration) && duration > 0.0f)
                        {
                            *reinterpret_cast<float*>(state + g_BlenderElapsed) = duration;
                        }
                    }
                }
                __except (EXCEPTION_EXECUTE_HANDLER)
                {
                }
            }
            if (g_OriginalBlenderTick) g_OriginalBlenderTick(self, deltaTime);
        }
    }

    void Init()
    {
        // This is the observed mouse-input filter before camera event dispatch.
        // Native sensitivity, inversion, TPS and output delivery remain native.
        auto* input = Game73::ViewInput.Resolve();
        auto* dispatch = Game73::ViewDispatch.Resolve();
        auto* root = Game73::InputRoot.Resolve();
        const uint32_t managerSlot = root ? Scanner::ReadU32(root, 0x0A) : 0;
        const bool valid = input && root && Game73::InputFilter.Resolve() &&
            PlausibleField(managerSlot, 0x20) && ResolveViewDispatch(dispatch);
        if (valid)
        {
            g_InputManagerSlot = managerSlot;
            g_InputRootSlot = reinterpret_cast<void**>(Relative(root, 3, 7));
            SpindleHookHandle dispatch_handle = 0;
            if (unlock_bridge::AttachHook(Game73::ViewDispatch.id,
                    reinterpret_cast<void*>(HookViewDispatch),
                    reinterpret_cast<void**>(&g_OriginalViewDispatch), "ViewDispatch", &dispatch_handle))
            {
                SpindleHookHandle input_handle = 0;
                if (unlock_bridge::AttachHook(Game73::ViewInput.id,
                        reinterpret_cast<void*>(HookViewInput),
                        reinterpret_cast<void**>(&g_OriginalViewInput), "ViewInput", &input_handle))
                    std::cout << "[SCAN] Camera view-input filter and small-input dispatch hooks ready (Spindle API).\n";
                else
                {
                    unlock_bridge::RemoveHook(dispatch_handle);
                    g_OriginalViewDispatch = nullptr;
                    std::cout << "[WARN] Camera view-input hook failed; dispatch hook removed.\n";
                }
            }
            else std::cout << "[WARN] Camera view-input hook failed; native filtering retained.\n";
        }
        else std::cout << "[WARN] Camera view-input path unsupported; native filtering retained.\n";

        // Install while disabled too: configuration reload must be able to enable it.
        {
            auto* code = Game73::BlenderTick.Resolve();
            auto* timers = Game73::BlendTimers.Resolve();
            // OS 7.3 encodes the anchor as movss xmm9,[rsi+duration];
            // movss xmm7,[rsi+elapsed]; ...; movss [rsi+elapsed],xmm0.
            // CN uses xmm7/xmm9 in the opposite order with different REX prefixes.
            const bool os_layout = GetModuleHandleW(L"GenshinImpact.exe") == GetModuleHandleW(nullptr);
            const auto read_disp = [&](size_t offset) -> uint32_t {
                if (!timers) return 0;
                // OS uses disp8 fields (0x74/0x7c); CN uses disp32 fields (0x1dc/0x1e0).
                return os_layout ? Scanner::ReadU8(timers, offset) : Scanner::ReadU32(timers, offset);
            };
            const uint32_t elapsed = read_disp(os_layout ? 0x0A : 0x04);
            const uint32_t duration = read_disp(os_layout ? 0x05 : 0x0D);
            const uint32_t storedElapsed = read_disp(os_layout ? 0x16 : 0x1C);
            const bool layoutOk = PlausibleField(elapsed, 0x20) && PlausibleField(duration, 0x20) &&
                elapsed == storedElapsed;
            if (code && layoutOk && unlock_bridge::AttachHook(Game73::BlenderTick.id,
                    reinterpret_cast<void*>(HookBlenderTick),
                    reinterpret_cast<void**>(&g_OriginalBlenderTick), "BlenderTick"))
            {
                g_BlenderElapsed = elapsed;
                g_BlenderDuration = duration;
                std::cout << "[SCAN] CameraStateBlender Tick Hook Ready (Spindle API).\n";
            }
            else
            {
                std::cout << "[WARN] CameraStateBlender unavailable or layout unsupported; state blending unchanged.\n";
            }
        }
    }

    uint32_t InputManagerSlot()
    {
        return g_InputManagerSlot;
    }
}
