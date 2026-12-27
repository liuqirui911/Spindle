#include "Automation.h"
#include "../Scanner/Scanner.h"
#include "../Patterns/Game73.h"
#include "../unlock_bridge.h"
#include <iostream>

namespace HelperAddr
{
    uintptr_t CookHandler = 0;
    uintptr_t CookPage = 0;
    uintptr_t ExpHandler = 0;
}

Fn_CookShowPage g_oCookShowPage = nullptr;

static uint32_t g_CookFireState = 0;
static uint32_t g_CookFireParam = 0;
static uint32_t g_CookCtxV35 = 0;
static uint32_t g_CookCtxV2 = 0;
bool g_CookReady = false;
BYTE g_CookHandlerPrologue[8] = {0};
static thread_local bool g_CookActive = false;
static volatile LONG g_CookLock = 0;

bool g_ExpReady = false;
BYTE g_ExpHandlerPrologue[8] = {0};
static volatile LONG g_ExpLock = 0;

volatile bool g_TrigCook = false;
volatile bool g_TrigExp = false;
DWORD g_LastCookTime = 0;
DWORD g_LastExpTime = 0;

static bool SEH_Memcmp(const void* p1, const void* p2, size_t sz)
{
    __try { return memcmp(p1, p2, sz) == 0; }
    __except (EXCEPTION_EXECUTE_HANDLER) { return false; }
}

void __fastcall hk_CookShowPage(__int64 page)
{
    if (g_CookActive && page)
    {
        g_CookActive = false;
        __try
        {
            uintptr_t v35 = g_CookCtxV35 ? *(uintptr_t*)(page + g_CookCtxV35) : 0;
            if (v35 && g_CookCtxV2)
            {
                uintptr_t v2 = *(uintptr_t*)(v35 + g_CookCtxV2);
                if (v2 && g_CookFireState && g_CookFireParam)
                {
                    *reinterpret_cast<float*>(v2 + g_CookFireState) = 1.0f;
                    *reinterpret_cast<float*>(v2 + g_CookFireParam) = 1.0f;
                }
            }
        }
        __except (EXCEPTION_EXECUTE_HANDLER)
        {
        }
    }

    __try
    {
        if (g_oCookShowPage)
        {
            g_oCookShowPage(page);
        }
    }
    __except (EXCEPTION_EXECUTE_HANDLER)
    {
    }
}

static bool SEH_CallCookHandler(Fn_CookHandler handler, __int64 dummy)
{
    __try
    {
        handler(dummy, dummy);
        return true;
    }
    __except (EXCEPTION_EXECUTE_HANDLER)
    {
        return false;
    }
}

// The 7.3 handler has a native branch for constructing a page without a
// world entity. A Spindle instruction hook on CookEntity runs with the
// native register context, sets the BPL flag and resumes at CookPage for
// this auto-cook call only. The code page is never modified.
static uintptr_t SPINDLE_CALL HookCookEntity(SpindleCpuContext* context)
{
    if (context == nullptr) return 0;
    if (g_CookActive)
    {
        context->rbp = (context->rbp & ~0xFFull) | 1ull;
        return HelperAddr::CookPage;
    }
    return static_cast<uintptr_t>(context->original);
}

static void CallCooking()
{
    g_CookActive = true;
    SEH_CallCookHandler(reinterpret_cast<Fn_CookHandler>(HelperAddr::CookHandler), 0);
    g_CookActive = false;
}

void DoCookingLogic()
{
    std::cout << "[Cook] Attempting to execute auto cook." << std::endl;

    if (!HelperAddr::CookHandler)
    {
        std::cout << "[Cook] Failed: CookHandler is null." << std::endl;
        return;
    }
    if (!g_CookReady)
    {
        std::cout << "[Cook] Failed: g_CookReady is false." << std::endl;
        return;
    }
    if (InterlockedCompareExchange(&g_CookLock, 1, 0) != 0)
    {
        std::cout << "[Cook] Failed: Currently executing (lock conflict)." << std::endl;
        return;
    }

    if (!SEH_Memcmp((void*)HelperAddr::CookHandler, g_CookHandlerPrologue, 8))
    {
        InterlockedExchange(&g_CookLock, 0);
        std::cout << "[Cook] Failed: Prologue changed or memory inaccessible." << std::endl;
        return;
    }

    CallCooking();
    InterlockedExchange(&g_CookLock, 0);
}

void InitCooking()
{
    auto handler = Game73::CookHandler.Resolve();
    auto entity = Game73::CookEntity.Resolve();
    auto page = Game73::CookPage.Resolve();
    auto fire = Game73::CookFire.Resolve();
    auto param = Game73::CookFireParam.Resolve();
    auto submit = Game73::CookSubmit.Resolve();
    auto show = Game73::ShowPage.Resolve();
    if (!handler || !entity || !page || !fire || !param || !submit || !show ||
        Scanner::ResolveRelative(submit + 3, 1, 5) != show) return;
    HelperAddr::CookHandler = reinterpret_cast<uintptr_t>(handler);
    HelperAddr::CookPage = reinterpret_cast<uintptr_t>(page);
    memcpy(g_CookHandlerPrologue, handler, sizeof(g_CookHandlerPrologue));
    // The field displacements are embedded in the mapped CookFire/CookFireParam
    // instructions. The page -> v35 -> v2 links are validated against the mapped
    // CookPage sequence before installing either auto-cook hook.
    const uint32_t fireState = Scanner::ReadU32(fire, 0x11);
    const uint32_t fireParam = Scanner::ReadU32(param, 2);
    const bool pageLayoutOk =
        Scanner::ReadU8(page, 0x39) == 0x4C && Scanner::ReadU8(page, 0x3A) == 0x89 &&
        Scanner::ReadU8(page, 0x3B) == 0x73 && Scanner::ReadU8(page, 0xBC) == 0x48 &&
        Scanner::ReadU8(page, 0xBD) == 0x89 && Scanner::ReadU8(page, 0xBE) == 0x58;
    const uint32_t ctxV2 = Scanner::ReadU8(page, 0x3C);
    const uint32_t ctxV35 = Scanner::ReadU8(page, 0xBF);
    if (!pageLayoutOk || fireState < 0x20 || fireState > 0x1000000 ||
        fireParam < 0x20 || fireParam > 0x1000000 || fireState == fireParam ||
        ctxV2 < 0x8 || ctxV35 < 0x8) return;
    g_CookFireState = fireState;
    g_CookFireParam = fireParam;
    g_CookCtxV2 = ctxV2;
    g_CookCtxV35 = ctxV35;
    SpindleHookHandle show_handle = 0;
    if (!unlock_bridge::AttachHook(Game73::ShowPage.id,
            reinterpret_cast<void*>(hk_CookShowPage),
            reinterpret_cast<void**>(&g_oCookShowPage), "CookShowPage", &show_handle))
        return;
    if (!unlock_bridge::AttachInstruction(Game73::CookEntity.id, &HookCookEntity,
            "CookEntity"))
    {
        unlock_bridge::RemoveHook(show_handle);
        g_oCookShowPage = nullptr;
        return;
    }
    g_CookReady = true;
}

static bool SEH_CallExpHandler(Fn_ExpHandler handler, void* dummy)
{
    __try
    {
        handler(dummy, dummy);
        return true;
    }
    __except (EXCEPTION_EXECUTE_HANDLER)
    {
        return false;
    }
}

void DoExpeditionLogic()
{
    std::cout << "[Expedition] Attempting to execute auto expedition." << std::endl;

    if (!HelperAddr::ExpHandler)
    {
        std::cout << "[Expedition] Failed: ExpHandler is null." << std::endl;
        return;
    }
    if (!g_ExpReady)
    {
        std::cout << "[Expedition] Failed: g_ExpReady is false." << std::endl;
        return;
    }
    if (InterlockedCompareExchange(&g_ExpLock, 1, 0) != 0)
    {
        std::cout << "[Expedition] Failed: Currently executing (lock conflict)." << std::endl;
        return;
    }

    if (!SEH_Memcmp((void*)HelperAddr::ExpHandler, g_ExpHandlerPrologue, 8))
    {
        InterlockedExchange(&g_ExpLock, 0);
        std::cout << "[Expedition] Failed: Prologue changed or memory inaccessible." << std::endl;
        return;
    }

    // UInt32.TryParse(null, out id) selects the default expedition page.
    SEH_CallExpHandler(reinterpret_cast<Fn_ExpHandler>(HelperAddr::ExpHandler), nullptr);
    InterlockedExchange(&g_ExpLock, 0);
}

void InitExpedition()
{
    auto handler = Game73::Expedition.Resolve();
    auto submit = Game73::ExpeditionSubmit.Resolve();
    auto show = Game73::ShowPage.Resolve();
    if (!handler || !Game73::ExpeditionParse.Resolve() || !submit || !show ||
        Scanner::ResolveRelative(submit + 3, 1, 5) != show) return;
    HelperAddr::ExpHandler = reinterpret_cast<uintptr_t>(handler);
    memcpy(g_ExpHandlerPrologue, handler, sizeof(g_ExpHandlerPrologue));
    g_ExpReady = true;
}
