#ifndef WIN32_LEAN_AND_MEAN
#define WIN32_LEAN_AND_MEAN
#endif

#include "Hooks.h"
#include "../unlock_bridge.h"
#include "../Scanner/Scanner.h"
#include "../Config/Config.h"
#include "Hotkey.h"
#include "Utils.h"
#include "SharedState.h"
#include "../Patterns/Patterns.h"
#include "../Patterns/Game73.h"
#include "../Automation/Automation.h"
#include "../RainbowDamage/RainbowDamage.h"
#include "../HideUI/HideUI.h"
#include "../Visual/Visual.h"
#include "../UnderwaterMask/UnderwaterMask.h"
#include "../Camera/Camera.h"
#include "../CameraOffset/CameraOffset.h"
#include "../CameraTweaks/CameraTweaks.h"
#include "../CameraDistance/CameraDistance.h"
#include "../CameraCollision/CameraCollision.h"
#include "../PaimonFollow/PaimonFollow.h"
#include "../ResinChoices/ResinChoices.h"
#include "../DomainMap/DomainMap.h"
#include "../AntiCensor/AntiCensor.h"
#ifdef _M_X64
#endif
#include <iostream>
#include <atomic>
#include <mutex>
#include <string>
#include <cstdint>
#include <cstring>
#include <d3d11.h>
#include <processthreadsapi.h>
#include <algorithm>
#include <fstream>
#include <iterator>

#pragma comment(lib, "d3d11.lib")

using SwitchInputMode = bool (*)(void*, int, int, void*);
static SwitchInputMode g_SwitchInputMode = nullptr;
static uint8_t** g_InputModules = nullptr;
static std::atomic<HCURSOR> g_PCGameCursor{nullptr};
static thread_local int g_CursorShowBalance = 0;

static void RestoreTouchCursorVisibility()
{
    while (g_CursorShowBalance > 0)
    {
        ShowCursor(FALSE);
        --g_CursorShowBalance;
    }
}

static void TrySwitchTouchScreen(bool enabled)
{
    // The settings callbacks dereference their page. Use the manager's
    // Mobile/TouchScreen and PC/KeyboardWithMouse pairs directly.
    const uint32_t managerSlot = CameraTweaks::InputManagerSlot();
    if (!g_InputModules || !g_SwitchInputMode || !managerSlot) return;
    __try
    {
        auto modules = *g_InputModules;
        if (!modules) return;
        auto manager = *reinterpret_cast<void**>(modules + managerSlot);
        if (!manager || !g_SwitchInputMode(manager, enabled ? 0 : 1,
                enabled ? 0 : Offsets::CameraTweaks::KeyboardMouseMode, nullptr)) return;
        g_TouchScreenInit.store(enabled);
        if (!enabled) RestoreTouchCursorVisibility();
    }
    __except (EXCEPTION_EXECUTE_HANDLER) {}
}


using tSetCursor = HCURSOR(WINAPI*)(HCURSOR);
static tSetCursor o_SetCursor = nullptr;

static HCURSOR WINAPI hk_SetCursor(HCURSOR cursor)
{
    const bool touchMode = g_TouchScreenInit.load(std::memory_order_relaxed);
    const bool useSystemCursor = Config::Get().use_system_cursor;
    if (!touchMode && cursor && !useSystemCursor &&
        cursor != LoadCursorW(nullptr, IDC_ARROW))
        g_PCGameCursor.store(cursor, std::memory_order_relaxed);

    const HCURSOR pcCursor = g_PCGameCursor.load(std::memory_order_relaxed);
    if (touchMode && pcCursor)
        cursor = pcCursor;

    if (cursor && useSystemCursor)
    {
        static HCURSOR systemNormal = static_cast<HCURSOR>(LoadImageW(
            nullptr, IDC_ARROW, IMAGE_CURSOR, 0, 0,
            LR_SHARED | LR_DEFAULTSIZE));
        if (systemNormal) cursor = systemNormal;
    }
    HCURSOR previous = o_SetCursor ? o_SetCursor(cursor) : nullptr;
    if (touchMode && !cursor && previous && o_SetCursor)
    {
        o_SetCursor(previous);
        cursor = previous;
    }

    if (touchMode)
    {
        CURSORINFO info{sizeof(info)};
        if (cursor && GetCursorInfo(&info) && !(info.flags & CURSOR_SHOWING))
        {
            int count = -1;
            int attempts = 0;
            while (count < 0 && attempts < 8)
            {
                count = ShowCursor(TRUE);
                ++g_CursorShowBalance;
                ++attempts;
            }
        }
    }
    else
    {
        RestoreTouchCursorVisibility();
    }
    return previous;
}

static void StoreGameAddress(const char* name, void* address, std::atomic<void*>& target)
{
    if (!address)
    {
        std::cout << "[WARN] " << name << " failed 7.3 entry validation.\n";
        return;
    }
    target.store(address);
}

template<typename Callback>
static void InstallGameHook(const char* name, Game73::TargetRef target, Callback callback,
                            std::atomic<void*>& original)
{
    void* address = target.Resolve();
    if (!address)
    {
        std::cout << "[WARN] " << name << " failed 7.3 entry validation.\n";
        return;
    }
    void* trampoline = nullptr;
    if (!unlock_bridge::AttachHook(target.id, reinterpret_cast<void*>(callback), &trampoline, name))
    {
        std::cout << "[ERR] " << name << " hook creation failed.\n";
        return;
    }
    original.store(trampoline);
    std::cout << "[SCAN] " << name << " hook ready (Spindle API).\n";
}

static uintptr_t SPINDLE_CALL HookCheckCanOpenMap(SpindleCpuContext* context)
{
    if (context == nullptr) return 0;
    if (Config::Get().enable_redirect_craft_override)
    {
        // Replace the native helper call result with false while preserving
        // the rest of CheckCanOpenMap (the original code patched the CALL with
        // mov eax,0). Skipping the call also avoids invoking the helper.
        context->rax = 0;
        return static_cast<uintptr_t>(context->resume_address);
    }
    return static_cast<uintptr_t>(context->original);
}


static void __fastcall hk_UpdateInnerTarget(void* pThis, void* method)
{
    if (Config::Get().enable_low_render_scale)
    {
        uintptr_t p = (uintptr_t)pThis;
        *(float*)(p + 0x88) = Config::Get().render_scale_value;
        *(__int64*)(p + 0x94) = 0;
        *(__int64*)(p + 0x9C) = 0;
    }
    auto orig = (tUpdateInnerTarget)o_UpdateInnerTarget.load();
    if (orig) orig(pThis, method);
}

static void ClockPageOk_SafeLogic(void* pThis, bool& out_handled)
{
    out_handled = false;
    auto& cfg = Config::Get();
    auto orig = (tButtonClicked)o_ClockPageOk.load();

    if (cfg.debug_console)
    {
        std::cout << "[Clock Debug] OK Button Hook Triggered!" << std::endl;
    }

    if (cfg.enable_clock_speedup)
    {
        out_handled = true;

        if (orig && !IsBadReadPtr((void*)orig, 1))
        {
            orig(pThis);
        }

        auto finishFunc = (tButtonClicked)p_ClockPageFinish.load();
        if (finishFunc && !IsBadReadPtr((void*)finishFunc, 1))
        {
            if (cfg.debug_console)
            {
                std::cout << "[Clock Debug] Forcing Finish UI..." << std::endl;
            }
            finishFunc(pThis);
        }

        auto backFunc = (tClockPageBack)p_ClockPageBack.load();
        if (backFunc && !IsBadReadPtr((void*)backFunc, 1))
        {
            if (cfg.debug_console)
            {
                std::cout << "[Clock Debug] Forcing Back UI..." << std::endl;
            }
            backFunc(pThis, nullptr);
            return;
        }

        auto closeBtnFunc = (tButtonClicked)p_ClockPageClose.load();
        if (!closeBtnFunc || IsBadReadPtr((void*)closeBtnFunc, 1))
        {
            return;
        }
        if (cfg.debug_console)
        {
            std::cout << "[Clock Debug] Forcing Close UI..." << std::endl;
        }

        closeBtnFunc(pThis);
    }
}

void WINAPI hk_ClockPageOk(void* pThis)
{
    auto orig = (tButtonClicked)o_ClockPageOk.load();

    if (!pThis || IsBadReadPtr(pThis, sizeof(void*)))
    {
        if (orig && IsValidCodePtr(orig))
        {
            __try { orig(pThis); }
            __except (EXCEPTION_EXECUTE_HANDLER)
            {
            }
        }
        return;
    }

    bool handled = false;

    __try
    {
        ClockPageOk_SafeLogic(pThis, handled);
    }
    __except (EXCEPTION_EXECUTE_HANDLER)
    {
        handled = false;
    }

    if (!handled && orig && IsValidCodePtr(orig))
    {
        __try
        {
            orig(pThis);
        }
        __except (EXCEPTION_EXECUTE_HANDLER)
        {
        }
    }
}

int32_t WINAPI hk_GetFrameCount()
{
    UpdateTitleWatermark();

    auto orig = (tGetFrameCount)o_GetFrameCount.load();
    if (!orig) return 60;
    int32_t ret = 60;
    SafeInvoke([&] { ret = orig(); });

    if (!Config::Get().enable_fps_clamp) return ret;

    if (ret >= 60) return 60;
    if (ret >= 45) return 45;
    if (ret >= 30) return 30;

    return ret;
}


static void WINAPI hk_SetupPlayerProfilePage(void* pThis)
{
    auto orig = (tSetupPlayerProfilePage)o_SetupPlayerProfilePage.load();
    if (orig) orig(pThis);
    ApplyProfilePrivacyState();
}

static bool CheckCanUseShortcut()
{
    auto checkEnter = (tCheckCanEnter)p_CheckCanEnter.load();
    if (checkEnter)
    {
        bool canEnter = false;
        SafeInvoke([&] { canEnter = checkEnter(); });
        return canEnter;
    }
    return true;
}

static bool IsActiveGameObject(const char* name)
{
    auto findString = (tFindString)p_FindString.load();
    auto findGameObject = (tFindGameObject)p_FindGameObject.load();
    auto getActive = (tGetActive)p_GetActive.load();
    if (!IsValid(findString) || !IsValid(findGameObject)) return false;

    bool active = false;
    SafeInvoke([&]
    {
        Il2CppString* objectName = findString(name);
        if (!objectName) return;

        void* gameObject = findGameObject(objectName);
        if (!gameObject) return;

        active = !IsValid(getActive) || getActive(gameObject);
    });
    return active;
}

static bool IsDialogueOrCutsceneActive()
{
    static ULONGLONG lastCheck = 0;
    static bool cachedResult = false;

    ULONGLONG now = GetTickCount64();
    if (lastCheck != 0 && now - lastCheck < 1000) return cachedResult;
    lastCheck = now;

    cachedResult = IsActiveGameObject("TalkDialog") ||
        IsActiveGameObject("TalkDialogV1") ||
        IsActiveGameObject("InLevelCutScenePage");
    return cachedResult;
}

static bool IsCameraSensitivePageActive()
{
    return IsCameraPageActiveFromEvents();
}

bool Hooks::CanApplyCameraOffset()
{
    return !IsDialogueOrCutsceneActive();
}

static std::atomic<bool> g_IsAimingCamera{false};
static Hotkey::Latch g_CameraOffsetHotkey;

static void UpdateCameraFeatures()
{
    auto& cfg = Config::Get();
    static bool previousEnabled = false;
    // Re-read each tick so config reloads can rebind the hotkey.
    const int cameraOffsetKey = cfg.camera_offset_key;
    if (g_CameraOffsetHotkey.Pressed(cameraOffsetKey))
    {
        cfg.enable_camera_offset = !cfg.enable_camera_offset;
        if (!cfg.enable_camera_offset) CameraOffset::SuspendImmediately();
        unlock_bridge::ShowToggleToast("镜头偏移", "解锁 · 镜头", cfg.enable_camera_offset);
    }

    if (cfg.enable_camera_offset && IsCameraSensitivePageActive())
    {
        CameraOffset::SuspendImmediately();
        previousEnabled = false;
        return;
    }

    const bool isAimingCamera = g_IsAimingCamera.load(std::memory_order_relaxed);
    if (isAimingCamera) CameraOffset::SuspendImmediately();
    const bool dialogueOrCutsceneActive = cfg.enable_camera_offset &&
        IsDialogueOrCutsceneActive();
    CameraOffset::Tick(!isAimingCamera && !dialogueOrCutsceneActive, false);
    previousEnabled = cfg.enable_camera_offset;
    (void)previousEnabled;
}

// The auto cook and auto expedition keys repeat while they are held, so they
// use `Held` rather than `Pressed`: the retry every 300 ms is the point.
static Hotkey::Latch g_AutoCookHotkey;
static Hotkey::Latch g_AutoExpHotkey;
static Hotkey::Latch g_CraftHotkey;

void WINAPI hk_ChangeFov(void* __this, float value)
{
    if (!g_GameUpdateInit.load()) g_GameUpdateInit.store(true);
    auto& cfg = Config::Get();
    AntiCensor::SyncEnabled();
    UpdateTitleWatermark();

    static int frameCounter = 0;
    frameCounter++;

    if (frameCounter >= 100)
    {
        frameCounter = 0;
        UpdateHideUID();
        UpdateHideMainUI();
        PaimonFollow::Tick();
    }


    DWORD now = GetTickCount();
    bool canOpenUI = CheckCanUseShortcut();
    bool isFocused = CheckWindowFocused(GetForegroundWindow());

    if (g_RequestCraft.load())
    {
        g_RequestCraft.store(false);
        if (canOpenUI)
        {
            std::cout << "[Hotkey] Craft function triggered." << std::endl;

            auto findStr = (tFindString)p_FindString.load();
            auto partner = (tCraftPartner)p_CraftPartner.load();

            if (IsValid(findStr) && IsValid(partner))
            {
                SafeInvoke([&]
                {
                    Il2CppString* str = findStr(GameStrings::SynthesisPage);
                    if (str) partner(str, nullptr, nullptr, nullptr, nullptr);
                });
            }
        }
    }

    // Poll even while disabled so each latch observes the whole key press.
    const bool cookKeyHeld = g_AutoCookHotkey.Held(cfg.auto_cook_key);
    const bool expeditionKeyHeld = g_AutoExpHotkey.Held(cfg.auto_expedition_key);
    const bool craftKeyPressed = g_CraftHotkey.Pressed(cfg.craft_key);

    if (isFocused && craftKeyPressed && canOpenUI)
    {
        g_RequestCraft.store(true);
        std::cout << "[Hotkey] Craft shortcut pressed." << std::endl;
    }

    if (isFocused && cfg.enable_auto_cook && cookKeyHeld && now - g_LastCookTime > 300)
    {
        if (canOpenUI)
        {
            g_TrigCook = true;
            g_LastCookTime = now;
            std::cout << "[Hotkey] Auto Cook function triggered." << std::endl;
        }
    }
    if (isFocused && cfg.enable_auto_expedition && expeditionKeyHeld && now - g_LastExpTime > 300)
    {
        if (canOpenUI)
        {
            g_TrigExp = true;
            g_LastExpTime = now;
            std::cout << "[Hotkey] Auto Expedition function triggered." << std::endl;
        }
    }

    if (g_TrigCook)
    {
        g_TrigCook = false;
        DoCookingLogic();
    }
    if (g_TrigExp)
    {
        g_TrigExp = false;
        DoExpeditionLogic();
    }


    if (g_GameUpdateInit.load() && g_TouchScreenInit.load() != cfg.use_touch_screen)
    {
        TrySwitchTouchScreen(cfg.use_touch_screen);
    }


    bool isAimingCamera = value <= 30.0f;
    g_IsAimingCamera.store(isAimingCamera, std::memory_order_relaxed);

    auto orig = (tChangeFov)o_ChangeFov.load();
    if (orig) orig(__this, value);
    UpdateCameraFeatures();
}

bool Hooks::Init()
{
    if (!Offsets::InitOffsets())
    {
        std::cout << "[ERR] Unsupported executable. Expected YuanShen or GenshinImpact 7.3.\n";
        return false;
    }

    AntiCensor::Init();
    AntiCensor::SyncEnabled();

#ifdef _M_X64
#endif


    StoreGameAddress("GameObject.get_active", Game73::GetActive.Resolve(), p_GetActive);
    InstallGameHook("GetFrameCount", Game73::GetFrameCount, hk_GetFrameCount, o_GetFrameCount);
    InstallGameHook("ChangeFOV", Game73::ChangeFOV, hk_ChangeFov, o_ChangeFov);

    auto* load = Game73::InputRoot.Resolve();
    g_InputModules = static_cast<uint8_t**>(Scanner::ResolveRelative(load, 3, 7));
    g_SwitchInputMode = reinterpret_cast<SwitchInputMode>(Game73::SwitchInput.Resolve());

    InstallGameHook("QuestBanner", Game73::QuestBanner, hk_SetupQuestBanner, o_SetupQuestBanner);
    InstallGameHook("SetupPlayerProfilePage", Game73::SetupPlayerProfilePage,
                    hk_SetupPlayerProfilePage, o_SetupPlayerProfilePage);
    StoreGameAddress("FindGameObject", Game73::FindGameObject.Resolve(), p_FindGameObject);
    InstallGameHook("SetActive", Game73::SetActive, hk_SetActive, o_SetActive);
    StoreGameAddress("GetName", Game73::GetName.Resolve(), p_GetName);
    InitGrassTracking();
    InstallGameHook("DamageText", Game73::DamageText, hk_ShowDamage, o_ShowDamage);
    StoreGameAddress("FindString", Game73::StringNew.Resolve(), p_FindString);
    StoreGameAddress("CraftPartner", Game73::CraftPartner.Resolve(), p_CraftPartner);
    InstallGameHook("CraftEntry", Game73::CraftEntry, hk_CraftEntry, o_CraftEntry);
    StoreGameAddress("CheckCanEnter", Game73::CheckCanEnter.Resolve(), p_CheckCanEnter);
    InstallGameHook("DisplayFog", Game73::DisplayFog, hk_DisplayFog, o_DisplayFog);
    InstallGameHook("PlayerPerspective", Game73::PlayerPerspective, hk_PlayerPerspective, o_PlayerPerspective);
    if (!unlock_bridge::AttachInstruction(Game73::CheckCanOpenMap.id, &HookCheckCanOpenMap,
                                          "CheckCanOpenMap"))
        std::cout << "[WARN] CheckCanOpenMap instruction hook unavailable; redirect craft stays native.\n";
    ResinChoices::Init();
    StoreGameAddress("AvatarPaimonAppear", Game73::AvatarPaimonAppear.Resolve(), p_AvatarPaimonAppear);

    InitCooking();
    InitExpedition();

    {
        auto* ok = Game73::ClockPageOk.Resolve();
        auto* close = Game73::ClockPageClose.Resolve();
        auto* finish = Game73::ClockPageFinish.Resolve();
        auto* back = Game73::ClockPageBack.Resolve();
        void* trampoline = nullptr;
        if (ok && close && finish && back &&
            unlock_bridge::AttachHook(Game73::ClockPageOk.id, (void*)hk_ClockPageOk, &trampoline,
                                      "ClockPage.Ok"))
        {
            o_ClockPageOk.store(trampoline);
            p_ClockPageClose.store(close);
            p_ClockPageFinish.store(finish);
            p_ClockPageBack.store(back);
            std::cout << "[SCAN] Clock page entries validated; speedup hook ready.\n";
        }
        else std::cout << "[WARN] Clock page entries unsupported; native clock retained.\n";
    }

    // Install once even when disabled, so a config reload can enable colors.
    {
        struct ColorHook
        {
            Game73::TargetRef target;
            void* hook;
            void** original;
            SpindleHookHandle handle;
        };
        ColorHook hooks[] = {
            {Game73::DamageColorList, (void*)RainbowDamageFeature::HookGetColorA, (void**)&RainbowDamageFeature::g_oGetColorA, 0},
            {Game73::DamageColorArray, (void*)RainbowDamageFeature::HookGetColorB, (void**)&RainbowDamageFeature::g_oGetColorB, 0},
            {Game73::DamageColor1, (void*)RainbowDamageFeature::HookGetColor1, (void**)&RainbowDamageFeature::g_oGetColor1, 0},
            {Game73::DamageColor2, (void*)RainbowDamageFeature::HookGetColor2, (void**)&RainbowDamageFeature::g_oGetColor2, 0},
            {Game73::DamageColor3, (void*)RainbowDamageFeature::HookGetColor3, (void**)&RainbowDamageFeature::g_oGetColor3, 0},
            {Game73::DamageColor4, (void*)RainbowDamageFeature::HookGetColor4, (void**)&RainbowDamageFeature::g_oGetColor4, 0}
        };
        const bool validated = std::all_of(std::begin(hooks), std::end(hooks),
            [](const ColorHook& hook) { return hook.target.Resolve() != nullptr; });
        if (validated)
        {
            size_t installed = 0;
            for (auto& hook : hooks)
            {
                if (!unlock_bridge::AttachHook(hook.target.id, hook.hook, hook.original,
                                               "DamageColor", &hook.handle))
                    break;
                ++installed;
            }
            if (installed == sizeof(hooks) / sizeof(hooks[0]))
            {
                auto thread = CreateThread(nullptr, 0, RainbowDamageFeature::ColorCycleThread, nullptr, 0, nullptr);
                if (thread) CloseHandle(thread);
                std::cout << "   -> Rainbow Damage Hooks Ready (Spindle API)." << std::endl;
            }
            else
            {
                for (size_t i = 0; i < installed; ++i)
                {
                    unlock_bridge::RemoveHook(hooks[i].handle);
                    *hooks[i].original = nullptr;
                }
                std::cout << "[WARN] Damage color hooks failed; native colors retained.\n";
            }
        }
        else std::cout << "[WARN] Damage color entries unsupported; native colors retained.\n";
    }

    if (unlock_bridge::AttachApi("user32.dll", "SetCursor", (void*)hk_SetCursor, (void**)&o_SetCursor,
                                 "SetCursor"))
    {
        std::cout << "[SCAN] Hook SetCursor Ready (Spindle API)." << '\n';
    }
    else
    {
        std::cout << "[SCAN] Hook SetCursor Failed." << '\n';
    }

    UnderwaterMask::Init();

    CameraOffset::Init();

    CameraTweaks::Init();
    CameraDistance::Init();
    CameraCollision::Init();

    PaimonFollow::Init();

    DomainMap::Init();

    InstallGameHook("UpdateInnerTarget", Game73::UpdateInnerTarget,
                    hk_UpdateInnerTarget, o_UpdateInnerTarget);

    if (!unlock_bridge::EnableAllHooks())
    {
        std::cout << "[SCAN] EnableAllHooks Failed!" << '\n';
        return false;
    }

    return true;
}

void Hooks::Uninit()
{
    unlock_bridge::RemoveAllHooks();
}

