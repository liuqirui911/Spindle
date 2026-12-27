#include "AntiCensor.h"
#include "../Config/Config.h"
#include "../unlock_bridge.h"
#include "../Patterns/Game73.h"
#include <atomic>
#include <cstdint>
#include <iostream>

namespace
{
    struct StoryCostume
    {
        uint64_t alternatePath;
        uint64_t originalPath;
    };

    // GameObject path hashes of the CostumeWic NPC prefabs and their original counterparts.
    constexpr StoryCostume storyCostumes[] = {
        {0x1E91FA4EA48DB9D3ULL, 0xAD3D81DEF51B4749ULL}, // Qin
        {0xC7FBE4A6386B2C69ULL, 0x2BB46CB9359AB870ULL}, // Qin_Edit
        {0x28B9BDBA44299875ULL, 0x7E999FDC86B491EEULL}, // Ambor
        {0xAECE0AEBB5773524ULL, 0xD5CEFFD774380F19ULL}, // Ambor_Edit
        {0xB46BB98D8E58A4ABULL, 0xD5F630DDB3E67B91ULL}, // Mona
        {0xA2B19315F1310CD0ULL, 0xD0E5D223982333ADULL}, // Mona_Edit
        {0x351CB3BE114A99E1ULL, 0x41F28DF079507D61ULL}, // Rosaria
        {0x3D6E90F61DA6D6D3ULL, 0xD1625B3345113A22ULL}, // Rosaria_Edit
        {0x126BC0C034BC3EF1ULL, 0x5D75F13AFB5A7CFAULL}, // PhantomQin_10241_Edit
    };

    constexpr uint64_t kCostumeAssets[] =
/* Extracted from the former AssetRegion.asm table (CN 7.2/7.3 streaming and persistent indexes). */
        {0x85B867189B3901A3ULL, // UI_AvatarIcon_Qin
        0xDCF22DA5DE22EAD7ULL, // UI_AvatarIcon_Qin_Card
        0x8D6BD2C0C207A307ULL, // UI_AvatarIcon_Qin_Circle
        0xC163CA3CF18DFC15ULL, // Avatar_Lady_Sword_Qin
        0x982F6A1734D05A8FULL, // Avatar_Lady_Sword_Qin_Edit
        0x19EE2BC0F60F042DULL, // Avatar_Lady_Sword_Qin_Kanban
        0x14CB06A82D918EF0ULL, // Avatar_Lady_Sword_Qin_Kanban_Edit
        0xE87B4AE7B0CB2961ULL, // Avatar_Lady_Sword_Qin_Manekin
        0xA57CEA9CCECF2296ULL, // Avatar_Lady_Sword_Qin_Remote
        0xAD3D81DEF51B4749ULL, // NPC_Avatar_Lady_Sword_Qin
        0x2BB46CB9359AB870ULL, // NPC_Avatar_Lady_Sword_Qin_Edit
        0x3287100986CF3885ULL, // NPC_Homeworld_Avatar_Lady_Sword_Qin
        0x43D78DE524805695ULL, // NPC_Homeworld_Avatar_Lady_Sword_Qin_Edit
        0xF1DF6B82E3FFBED4ULL, // Avatar_Lady_Sword_Qin_Model_Body
        0x6E12CF44AB6C6FF5ULL, // Avatar_Lady_Sword_Qin_Model_Face
        0x24AB19F41F643586ULL, // Avatar_Lady_Sword_Qin_Model_Face_Eye
        0xFB373680E8A32C66ULL, // UI_AvatarIcon_Side_Qin
        0x143D9AC5A790BB26ULL, // UI_Gacha_AvatarIcon_Qin
        0xB003C31BA64FC667ULL, // UI_Gacha_AvatarImg_Qin
        0xBDA683F43F295895ULL, // Avatar_Girl_Bow_Ambor
        0x64FF87018ACA036FULL, // Avatar_Girl_Bow_Ambor_Edit
        0x620EE6854A797D45ULL, // Avatar_Girl_Bow_Ambor_Manekin
        0x8F16A7BAF0603D6FULL, // Avatar_Girl_Bow_Ambor_Model_Body
        0xC4AB550F4E93EF50ULL, // Avatar_Girl_Bow_Ambor_Model_Face
        0x3B56D36AB0F97734ULL, // Avatar_Girl_Bow_Ambor_Model_Face_Eye
        0x097B9EEAF75B81D4ULL, // UI_AvatarIcon_Side_Ambor
        0xE8C079120E3F24A4ULL, // UI_Gacha_AvatarImg_Ambor
        0xE7BF47AF0121B5F6ULL, // UI_AvatarIcon_Ambor
        0x158DB98E9B8F3DAFULL, // UI_AvatarIcon_Ambor_Card
        0x2C1D687AE0AC0BE2ULL, // UI_AvatarIcon_Ambor_Circle
        0xA56081AE3AE01AA8ULL, // Avatar_Girl_Bow_Ambor_Kanban
        0xEED963793B179D84ULL, // Avatar_Girl_Bow_Ambor_Kanban_Edit
        0x84B9DFF5411BFDA5ULL, // Avatar_Girl_Bow_Ambor_Remote
        0x7E999FDC86B491EEULL, // NPC_Avatar_Girl_Bow_Ambor
        0xD5CEFFD774380F19ULL, // NPC_Avatar_Girl_Bow_Ambor_Edit
        0x36C14C5E79340339ULL, // NPC_Homeworld_Avatar_Girl_Bow_Ambor
        0xDFACFC8C7E17B628ULL, // NPC_Homeworld_Avatar_Girl_Bow_Ambor_Edit
        0x033A68B6D6B55ED5ULL, // UI_Gacha_AvatarIcon_Ambor
        0x6B6B0AD28609B0E6ULL, // UI_AvatarIcon_Mona
        0x635D334297D8A4F8ULL, // UI_AvatarIcon_Mona_Card
        0xB3EB98E73CD00F63ULL, // UI_AvatarIcon_Mona_Circle
        0xEBACB8FBE8F4A0D5ULL, // Avatar_Girl_Catalyst_Mona
        0xDAADAA9D621B9CACULL, // Avatar_Girl_Catalyst_Mona_Edit
        0x925F39E4E799FEABULL, // Avatar_Girl_Catalyst_Mona_Kanban
        0xAD1F60C0BEBB383FULL, // Avatar_Girl_Catalyst_Mona_Kanban_Edit
        0x5637D70956527E49ULL, // Avatar_Girl_Catalyst_Mona_Manekin
        0xDCF9573EA9A58FD7ULL, // Avatar_Girl_Catalyst_Mona_Remote
        0xD5F630DDB3E67B91ULL, // NPC_Avatar_Girl_Catalyst_Mona
        0xD0E5D223982333ADULL, // NPC_Avatar_Girl_Catalyst_Mona_Edit
        0xCEE758378ACE63D9ULL, // NPC_Homeworld_Avatar_Girl_Catalyst_Mona
        0xC42095ADAE09DB3EULL, // NPC_Homeworld_Avatar_Girl_Catalyst_Mona_Edit
        0x903D86FF283D25C8ULL, // Avatar_Girl_Catalyst_Mona_Model_Body
        0x0BA416E3D8474A42ULL, // Avatar_Girl_Catalyst_Mona_Model_Face
        0x087343EBAB64B69AULL, // Avatar_Girl_Catalyst_Mona_Model_Face_Eye
        0x2F2ECE07DD9542C3ULL, // UI_AvatarIcon_Side_Mona
        0x0FFE4B2E75EDEB96ULL, // UI_Gacha_AvatarIcon_Mona
        0x70F061AC694BB293ULL, // UI_Gacha_AvatarImg_Mona
        0x238F6F7854BFBD69ULL, // UI_AvatarIcon_Rosaria
        0x5A6B0DC02B73CDF9ULL, // UI_AvatarIcon_Rosaria_Card
        0x596FFF533342052DULL, // UI_AvatarIcon_Rosaria_Circle
        0x8A461F04442D24DDULL, // Avatar_Lady_Pole_Rosaria
        0xF2145EBB5D7DC73EULL, // Avatar_Lady_Pole_Rosaria_Edit
        0x2783633CA1723781ULL, // Avatar_Lady_Pole_Rosaria_Kanban
        0x164C168C35EA2E6DULL, // Avatar_Lady_Pole_Rosaria_Kanban_Edit
        0x44F667266101C117ULL, // Avatar_Lady_Pole_Rosaria_Manekin
        0x016B2219C554B5EBULL, // Avatar_Lady_Pole_Rosaria_Remote
        0x41F28DF079507D61ULL, // NPC_Avatar_Lady_Pole_Rosaria
        0xD1625B3345113A22ULL, // NPC_Avatar_Lady_Pole_Rosaria_Edit
        0x2CC1756FB5CB8D4FULL, // NPC_Homeworld_Avatar_Lady_Pole_Rosaria
        0x3EB8516DAC155D40ULL, // NPC_Homeworld_Avatar_Lady_Pole_Rosaria_Edit
        0xDFB7215BE3221F4CULL, // Avatar_Lady_Pole_Rosaria_Model_Body
        0x3E41A73184DA2697ULL, // Avatar_Lady_Pole_Rosaria_Model_Face
        0x4B37069E66798BE1ULL, // Avatar_Lady_Pole_Rosaria_Model_Face_Eye
        0x27C51B5E4D28CAF5ULL, // UI_AvatarIcon_Side_Rosaria
        0xA24924D875692BCCULL, // UI_Gacha_AvatarIcon_Rosaria
        0xEB6C6FA9293A2074ULL, // UI_Gacha_AvatarImg_Rosaria
    };

    std::atomic<bool> g_anti_censor_enabled{false};

    using ResourceIdentifierLookup = uint64_t (*)(void*, uint64_t, const void*);
    ResourceIdentifierLookup originalResourceIdentifier = nullptr;

    bool IsCostumeAsset(uint64_t hash)
    {
        for (const uint64_t asset : kCostumeAssets)
        {
            if (asset == hash) return true;
        }
        return false;
    }

    // Spindle instruction hook at RegionDecision's region comparison. The
    // Runtime entry thunk saves the native registers and restores the return
    // target selected here. Returning ctx->original executes the original
    // cmp [rip+region], ecx and resumes at the following je; returning
    // ctx->resume_address skips the cmp with our own ZF value.
    uintptr_t SPINDLE_CALL HookRegionCompare(SpindleCpuContext* context)
    {
        if (context == nullptr) return 0;
        if (!g_anti_censor_enabled.load(std::memory_order_relaxed))
            return static_cast<uintptr_t>(context->original);
        if (static_cast<uint32_t>(context->rbp) == static_cast<uint32_t>(context->r13))
            return static_cast<uintptr_t>(context->original);
        if (static_cast<uint32_t>(context->rcx) > 1)
            return static_cast<uintptr_t>(context->original);
        if (!IsCostumeAsset(context->r14))
            return static_cast<uintptr_t>(context->original);

        // Original test ecx, ecx: ZF=1 when ecx == 0. The following je then
        // selects the international bundle from the native loop.
        context->rflags &= ~0x40ull;
        if (static_cast<uint32_t>(context->rcx) == 0)
            context->rflags |= 0x40ull;
        return static_cast<uintptr_t>(context->resume_address);
    }

    uint64_t ResolveStoryCostume(void* index, uint64_t assetPath, const void* method)
    {
        if (!originalResourceIdentifier) return 0;
        if (!Config::Get().enable_anti_censor)
            return originalResourceIdentifier(index, assetPath, method);
        for (const auto& costume : storyCostumes)
        {
            if (assetPath != costume.alternatePath)
                continue;

            // The lower 32 bits are the bundle ID. Keep the asset name and
            // bundle ID from the same native lookup.
            const auto original = originalResourceIdentifier(index, costume.originalPath, method);
            if (static_cast<uint32_t>(original) != 0)
                return original;
            break;
        }
        return originalResourceIdentifier(index, assetPath, method);
    }

    bool InitRegionalAssets()
    {
        if (!Game73::AssetReader.Resolve() || !Game73::HashRead.Resolve() ||
            !Game73::RegionCompare.Resolve())
        {
            std::cout << "[WARN] AntiCensor: unsupported CN asset index reader.\n";
            return false;
        }

        if (!unlock_bridge::AttachInstruction(Game73::RegionCompare.id, &HookRegionCompare,
                                              "RegionCompare"))
        {
            std::cout << "[WARN] AntiCensor: failed to attach the asset region hook.\n";
            return false;
        }
        std::cout << "[SCAN] AntiCensor asset region hook ready (Spindle instruction API).\n";
        return true;
    }

    void InitStoryCostumes()
    {
        if (!Game73::ResourceIdentifier.Resolve() || !Game73::PackResource.Resolve())
        {
            std::cout << "[WARN] AntiCensor: unsupported story costume resource lookup.\n";
            return;
        }
        if (!unlock_bridge::AttachHook(Game73::ResourceIdentifier.id,
                reinterpret_cast<void*>(&ResolveStoryCostume),
                reinterpret_cast<void**>(&originalResourceIdentifier), "ResourceIdentifier"))
        {
            std::cout << "[WARN] AntiCensor: failed to attach the story costume hook.\n";
            return;
        }
        std::cout << "[SCAN] AntiCensor story costume hook ready (Spindle API).\n";
    }
}

void AntiCensor::Init()
{
    const auto game = GetModuleHandleW(nullptr);
    if (GetModuleHandleW(L"YuanShen.exe") == game)
    {
        if (InitRegionalAssets())
            InitStoryCostumes();
    }
    else if (GetModuleHandleW(L"GenshinImpact.exe") == game)
    {
        InitStoryCostumes();
    }
}
void AntiCensor::SyncEnabled()
{
    g_anti_censor_enabled.store(Config::Get().enable_anti_censor, std::memory_order_relaxed);
}
