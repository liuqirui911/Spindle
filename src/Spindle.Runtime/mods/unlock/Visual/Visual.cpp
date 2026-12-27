#include "Visual.h"
#include "../Patterns/Patterns.h"
#include "../Config/Config.h"
#include "../Core/Utils.h"
#include "../Automation/Automation.h"
#include "../HideUI/HideUI.h"
#include "../Patterns/Game73.h"
#include <iostream>
#include <fstream>
#include <iomanip>
#include <sstream>
#include <vector>
#include <unordered_set>
#include <unordered_map>
#include <mutex>
#include <string>
#include <cwchar>
#include <wincodec.h>

#pragma comment(lib, "windowscodecs.lib")

bool LoadTextureFromFile(const char* filename, ID3D11Device* device, ID3D11ShaderResourceView** out_srv, int* out_width,
                         int* out_height)
{
    HRESULT coResult = CoInitialize(NULL);

    IWICImagingFactory* iwicFactory = nullptr;
    HRESULT hr = CoCreateInstance(CLSID_WICImagingFactory, NULL, CLSCTX_INPROC_SERVER, IID_PPV_ARGS(&iwicFactory));

    if (FAILED(hr))
    {
        std::cout << "[Error] WIC Factory Create Failed: " << std::hex << hr << '\n';
        if (coResult == S_OK || coResult == S_FALSE) CoUninitialize();
        return false;
    }

    IWICBitmapDecoder* decoder = nullptr;
    wchar_t wFilename[MAX_PATH];
    MultiByteToWideChar(CP_ACP, 0, filename, -1, wFilename, MAX_PATH);

    hr = iwicFactory->CreateDecoderFromFilename(wFilename, NULL, GENERIC_READ, WICDecodeMetadataCacheOnDemand,
                                                &decoder);
    if (FAILED(hr))
    {
        std::cout << "[Error] Image File Not Found or Locked: " << filename << '\n';
        iwicFactory->Release();
        if (coResult == S_OK || coResult == S_FALSE) CoUninitialize();
        return false;
    }

    IWICBitmapFrameDecode* frame = nullptr;
    decoder->GetFrame(0, &frame);

    IWICFormatConverter* converter = nullptr;
    iwicFactory->CreateFormatConverter(&converter);

    converter->Initialize(frame, GUID_WICPixelFormat32bppRGBA, WICBitmapDitherTypeNone, NULL, 0.0,
                          WICBitmapPaletteTypeCustom);

    UINT width, height;
    frame->GetSize(&width, &height);
    *out_width = (int)width;
    *out_height = (int)height;

    UINT stride = width * 4;
    UINT imageSize = stride * height;
    std::vector<unsigned char> buffer(imageSize);

    converter->CopyPixels(NULL, stride, imageSize, buffer.data());

    D3D11_TEXTURE2D_DESC desc = {};
    desc.Width = width;
    desc.Height = height;
    desc.MipLevels = 1;
    desc.ArraySize = 1;
    desc.Format = DXGI_FORMAT_R8G8B8A8_UNORM;
    desc.SampleDesc.Count = 1;
    desc.Usage = D3D11_USAGE_DEFAULT;
    desc.BindFlags = D3D11_BIND_SHADER_RESOURCE;

    D3D11_SUBRESOURCE_DATA subResource = {};
    subResource.pSysMem = buffer.data();
    subResource.SysMemPitch = stride;

    ID3D11Texture2D* pTexture = nullptr;
    device->CreateTexture2D(&desc, &subResource, &pTexture);

    if (pTexture)
    {
        device->CreateShaderResourceView(pTexture, NULL, out_srv);
        pTexture->Release();
    }

    frame->Release();
    converter->Release();
    decoder->Release();
    iwicFactory->Release();

    if (coResult == S_OK || coResult == S_FALSE) CoUninitialize();

    return (*out_srv != nullptr);
}

float GetProcessCpuUsage()
{
    static ULONGLONG lastRun = 0;
    static double cpuUsage = 0.0;
    static FILETIME prevSysKernel, prevSysUser, prevProcKernel, prevProcUser;
    static bool firstRun = true;

    ULONGLONG now = GetTickCount64();
    if (now - lastRun < 500) return (float)cpuUsage;
    lastRun = now;

    FILETIME sysIdle, sysKernel, sysUser;
    FILETIME procCreation, procExit, procKernel, procUser;

    if (!GetSystemTimes(&sysIdle, &sysKernel, &sysUser) ||
        !GetProcessTimes(GetCurrentProcess(), &procCreation, &procExit, &procKernel, &procUser))
    {
        return 0.0f;
    }

    if (firstRun)
    {
        prevSysKernel = sysKernel;
        prevSysUser = sysUser;
        prevProcKernel = procKernel;
        prevProcUser = procUser;
        firstRun = false;
        return 0.0f;
    }

    ULARGE_INTEGER ulSysKernel, ulSysUser, ulProcKernel, ulProcUser;
    ULARGE_INTEGER ulPrevSysKernel, ulPrevSysUser, ulPrevProcKernel, ulPrevProcUser;

    ulSysKernel.LowPart = sysKernel.dwLowDateTime;
    ulSysKernel.HighPart = sysKernel.dwHighDateTime;
    ulSysUser.LowPart = sysUser.dwLowDateTime;
    ulSysUser.HighPart = sysUser.dwHighDateTime;
    ulProcKernel.LowPart = procKernel.dwLowDateTime;
    ulProcKernel.HighPart = procKernel.dwHighDateTime;
    ulProcUser.LowPart = procUser.dwLowDateTime;
    ulProcUser.HighPart = procUser.dwHighDateTime;

    ulPrevSysKernel.LowPart = prevSysKernel.dwLowDateTime;
    ulPrevSysKernel.HighPart = prevSysKernel.dwHighDateTime;
    ulPrevSysUser.LowPart = prevSysUser.dwLowDateTime;
    ulPrevSysUser.HighPart = prevSysUser.dwHighDateTime;
    ulPrevProcKernel.LowPart = prevProcKernel.dwLowDateTime;
    ulPrevProcKernel.HighPart = prevProcKernel.dwHighDateTime;
    ulPrevProcUser.LowPart = prevProcUser.dwLowDateTime;
    ulPrevProcUser.HighPart = prevProcUser.dwHighDateTime;

    ULONGLONG sysDiff = (ulSysKernel.QuadPart - ulPrevSysKernel.QuadPart) + (ulSysUser.QuadPart - ulPrevSysUser.
        QuadPart);
    ULONGLONG procDiff = (ulProcKernel.QuadPart - ulPrevProcKernel.QuadPart) + (ulProcUser.QuadPart - ulPrevProcUser.
        QuadPart);

    if (sysDiff > 0) cpuUsage = (double)procDiff / (double)sysDiff * 100.0;

    prevSysKernel = sysKernel;
    prevSysUser = sysUser;
    prevProcKernel = procKernel;
    prevProcUser = procUser;

    return (float)cpuUsage;
}

void WINAPI hk_PlayerPerspective(void* a1, float a2, void* a3)
{
    if (Config::Get().disable_character_fade)
    {
        a2 = 1.0f;
    }
    auto orig = (tPlayerPerspective)o_PlayerPerspective.load();
    if (orig) orig(a1, a2, a3);
}

void WINAPI hk_CraftEntry(void* _this)
{
    if (Config::Get().enable_redirect_craft_override)
    {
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
        return;
    }
    auto orig = (tCraftEntry)o_CraftEntry.load();
    if (orig) orig(_this);
}

static Il2CppString* SafeGetName(tGetName getName, void* obj)
{
    if (!getName || !obj) return nullptr;
    __try { return getName(obj); }
    __except (EXCEPTION_EXECUTE_HANDLER) { return nullptr; }
}

static std::atomic<bool> g_MapPageActive{false};
static std::atomic<bool> g_GachaPageActive{false};
static std::atomic<void*> g_MapPageObject{nullptr};
static std::atomic<void*> g_GachaPageObject{nullptr};

bool IsCameraPageActiveFromEvents()
{
    return g_MapPageActive.load(std::memory_order_relaxed) ||
        g_GachaPageActive.load(std::memory_order_relaxed);
}

namespace
{
    using GetInstanceIdFn = int(__fastcall*)(void*);
    using FindObjectFn = void* (__fastcall*)(int);
    GetInstanceIdFn g_GetInstanceID = nullptr;
    FindObjectFn g_FindObjectFromInstanceID = nullptr;
    void* g_GrassGameObjectKlass = nullptr;

    struct TrackedGrass
    {
        int id = 0;
        std::wstring name;
        bool suppressed = false;
    };

    std::unordered_map<int, TrackedGrass> g_TrackedGrass;
    std::mutex g_GrassMutex;
}

static bool ShouldHideGrassObject(const wchar_t* objectName, const ModConfig& cfg);

void InitGrassTracking()
{
    // UnityEngine.Object.GetInstanceID / FindObjectFromInstanceID are mapped
    // through Spindle so game updates only touch core.json targets.
    g_GetInstanceID = reinterpret_cast<GetInstanceIdFn>(Unity73::GetInstanceID.Resolve());
    g_FindObjectFromInstanceID = reinterpret_cast<FindObjectFn>(Unity73::FindObjectFromInstanceID.Resolve());
    if (g_GetInstanceID && g_FindObjectFromInstanceID)
        std::cout << "[SCAN] Grass restore helpers ready." << std::endl;
    else
        std::cout << "[WARN] Grass restore helpers unavailable; hiding remains one-way this session." << std::endl;
}

static void RememberGrass(void* object, const wchar_t* name, bool suppressed)
{
    if (!object || !name || !g_GetInstanceID) return;
    int id = 0;
    SafeInvoke([&] { id = g_GetInstanceID(object); });
    if (id == 0) return;
    if (g_GrassGameObjectKlass == nullptr)
    {
        SafeInvoke([&] { g_GrassGameObjectKlass = *reinterpret_cast<void**>(object); });
    }
    std::lock_guard<std::mutex> lock(g_GrassMutex);
    auto& entry = g_TrackedGrass[id];
    entry.id = id;
    entry.name.assign(name);
    entry.suppressed = suppressed;
}

void ApplyGrassVisibility()
{
    tSetActive orig = (tSetActive)o_SetActive.load();
    if (!orig || !g_FindObjectFromInstanceID || !g_GetInstanceID) return;
    const auto& cfg = Config::Get();
    auto getName = (tGetName)p_GetName.load();

    std::lock_guard<std::mutex> lock(g_GrassMutex);
    for (auto& item : g_TrackedGrass)
    {
        TrackedGrass& entry = item.second;
        const bool hide = ShouldHideGrassObject(entry.name.c_str(), cfg);
        if (hide == entry.suppressed) continue;

        void* object = nullptr;
        SafeInvoke([&] { object = g_FindObjectFromInstanceID(entry.id); });
        if (!object) continue;
        if (g_GrassGameObjectKlass && *reinterpret_cast<void**>(object) != g_GrassGameObjectKlass) continue;

        bool sameName = false;
        if (getName)
        {
            Il2CppString* current = SafeGetName(getName, object);
            sameName = current && current->chars && wcscmp(current->chars, entry.name.c_str()) == 0;
        }
        if (!sameName) continue;

        bool ok = false;
        SafeInvoke([&] { orig(object, !hide); ok = true; });
        if (ok) entry.suppressed = hide;
    }
}

static bool ContainsNoCase(const wchar_t* text, const wchar_t* needle)
{
    if (!text || !needle || !*needle) return false;
    const size_t n = wcslen(needle);
    for (const wchar_t* p = text; *p; ++p)
    {
        if (_wcsnicmp(p, needle, n) == 0) return true;
    }
    return false;
}

static bool IsNonGrassObject(const wchar_t* objectName)
{
    // Never suppress gameplay/interaction objects that merely share the word
    // "Grass" with the meadow renderer (notably Sumeru/Dendro grass seeds,
    // trigger volumes, effects, audio emitters and UI helpers).
    static const wchar_t* const excluded[] = {
        L"Seed", L"Eff", L"Effect", L"Monster", L"NPC", L"Item", L"Drop",
        L"Trigger", L"Collider", L"Audio", L"Sound", L"UI", L"Icon",
        L"Camera", L"Player", L"Marker", L"Gadget", L"Interact"
    };
    for (const wchar_t* token : excluded)
    {
        if (ContainsNoCase(objectName, token)) return true;
    }
    return false;
}

static bool IsWorldGrassPrefix(const wchar_t* objectName)
{
    static const wchar_t* const prefixes[] = {
        L"Area_", L"Stages_", L"BigWorld_", L"Tower_", L"Dungeon_", L"Domain_"
    };
    for (const wchar_t* prefix : prefixes)
    {
        if (ContainsNoCase(objectName, prefix)) return true;
    }
    // Keep any user-extended/legacy prefixes from SharedState as well.
    for (const auto& prefix : GrassPrefix)
    {
        if (wcsstr(objectName, prefix.c_str())) return true;
    }
    return false;
}

static bool ShouldHideGrassObject(const wchar_t* objectName, const ModConfig& cfg)
{
    if (!cfg.hide_grass || !objectName || !*objectName) return false;
    if (!ContainsNoCase(objectName, L"Grass")) return false;
    if (IsNonGrassObject(objectName)) return false;
    if (cfg.hide_grass_indiscriminate) return true;
    if (!ContainsNoCase(objectName, L"_Grass_")) return false;
    return IsWorldGrassPrefix(objectName);
}

static void DebugLogGrassDecision(const wchar_t* objectName, bool hidden)
{
    static const bool debug = [] {
        wchar_t value[8] = {};
        return GetEnvironmentVariableW(L"SPINDLE_UNLOCK_GRASS_DEBUG", value, 8) > 0 &&
            wcscmp(value, L"1") == 0;
    }();
    if (!debug || !objectName || !*objectName) return;
    static std::unordered_set<std::wstring> seen;
    static int logged = 0;
    if (logged >= 160) return;
    std::wstring key(objectName);
    if (!seen.insert(key).second) return;
    ++logged;
    char utf8[1024] = {};
    WideCharToMultiByte(CP_UTF8, 0, objectName, -1, utf8, sizeof(utf8), nullptr, nullptr);
    std::cout << "[GrassDebug] " << (hidden ? "HIDE " : "KEEP ") << utf8 << std::endl;
}

void WINAPI hk_SetActive(void* pThis, bool active)
{
    tSetActive orig = (tSetActive)o_SetActive.load();
    if (!orig) return;

    const auto& cfg = Config::Get();

    // Only used for hide-grass. Profile UID/birthday are now hidden by the
    // SetupPlayerProfilePage hook instead (see ApplyProfilePrivacyState).
    Il2CppString* name = nullptr;
    if (active)
    {
        auto getName = (tGetName)p_GetName.load();
        if (getName) name = SafeGetName(getName, pThis);
    }

    const wchar_t* objectName =
        name && name->chars && name->length > 0 ? name->chars : nullptr;

    if (active && objectName && ContainsNoCase(objectName, L"Grass"))
    {
        const bool hide = ShouldHideGrassObject(objectName, cfg);
        if (cfg.hide_grass) DebugLogGrassDecision(objectName, hide);
        if (hide)
        {
            RememberGrass(pThis, objectName, true);
            return;
        }
        // Track real grass renderers while hiding is off, so enabling the
        // option later can hide the already-loaded chunks immediately.
        if (!IsNonGrassObject(objectName)) RememberGrass(pThis, objectName, false);
    }

    const bool isMapPage = active
                               ? objectName && wcscmp(objectName, L"InLevelMapPage") == 0
                               : pThis && pThis == g_MapPageObject.load(std::memory_order_relaxed);
    const bool isGachaPage = active
                                 ? objectName && wcscmp(objectName, L"InLevelGachaPage") == 0
                                 : pThis && pThis == g_GachaPageObject.load(std::memory_order_relaxed);
    orig(pThis, active);
    if (isMapPage)
    {
        g_MapPageObject.store(active ? pThis : nullptr, std::memory_order_relaxed);
        g_MapPageActive.store(active, std::memory_order_relaxed);
    }
    if (isGachaPage)
    {
        g_GachaPageObject.store(active ? pThis : nullptr, std::memory_order_relaxed);
        g_GachaPageActive.store(active, std::memory_order_relaxed);
    }
}

static SafeFogBuffer g_fogBuf = {0};

auto hk_DisplayFog(__int64 a1, __int64 a2) -> __int64
{
    if (Config::Get().disable_fog && a2)
    {
        memcpy(g_fogBuf.data, (void*)a2, 404);
        g_fogBuf.data[0] = 0;
        auto orig = (tDisplayFog)o_DisplayFog.load();
        if (orig) return orig(a1, reinterpret_cast<__int64>(g_fogBuf.data));
    }
    auto orig = (tDisplayFog)o_DisplayFog.load();
    return orig ? orig(a1, a2) : 0;
}
