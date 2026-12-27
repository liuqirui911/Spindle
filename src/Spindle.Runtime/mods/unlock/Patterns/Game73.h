// Generated from the Spindle 7.3.0 CN target table. Targets resolve through Spindle mapping.
#pragma once
#include <cstdint>

namespace unlock_bridge { void* ResolveTarget(const char* target_id); }

namespace Game73
{
    struct TargetRef
    {
        const char* id;
        uint8_t* Resolve() const { return static_cast<uint8_t*>(unlock_bridge::ResolveTarget(id)); }
    };

    inline constexpr TargetRef GetFrameCount{"unlock.Game73.GetFrameCount"};
    inline constexpr TargetRef ChangeFOV{"unlock.Game73.ChangeFOV"};
    inline constexpr TargetRef DisplayFog{"unlock.Game73.DisplayFog"};
    inline constexpr TargetRef FindGameObject{"unlock.Game73.FindGameObject"};
    inline constexpr TargetRef SetActive{"unlock.Game73.SetActive"};
    inline constexpr TargetRef GetActive{"unlock.Game73.GetActive"};
    inline constexpr TargetRef GetName{"unlock.Game73.GetName"};
    inline constexpr TargetRef StringNew{"unlock.Game73.StringNew"};
    inline constexpr TargetRef QuestBanner{"unlock.Game73.QuestBanner"};
    inline constexpr TargetRef SetupPlayerProfilePage{"unlock.Game73.SetupPlayerProfilePage"};
    inline constexpr TargetRef UpdateInnerTarget{"unlock.Game73.UpdateInnerTarget"};
    inline constexpr TargetRef PlayerPerspective{"unlock.Game73.PlayerPerspective"};
    inline constexpr TargetRef AvatarPaimonAppear{"unlock.Game73.AvatarPaimonAppear"};
    inline constexpr TargetRef HideOtherPaimon{"unlock.Game73.HideOtherPaimon"};
    inline constexpr TargetRef InputRoot{"unlock.Game73.InputRoot"};
    inline constexpr TargetRef SwitchInput{"unlock.Game73.SwitchInput"};
    inline constexpr TargetRef CameraCurrent{"unlock.Game73.CameraCurrent"};
    inline constexpr TargetRef AllCameras{"unlock.Game73.AllCameras"};
    inline constexpr TargetRef ComponentTransform{"unlock.Game73.ComponentTransform"};
    inline constexpr TargetRef GetPosition{"unlock.Game73.GetPosition"};
    inline constexpr TargetRef SetPosition{"unlock.Game73.SetPosition"};
    inline constexpr TargetRef GetRotation{"unlock.Game73.GetRotation"};
    inline constexpr TargetRef SetRotation{"unlock.Game73.SetRotation"};
    inline constexpr TargetRef CheckCanEnter{"unlock.Game73.CheckCanEnter"};
    inline constexpr TargetRef CraftPartner{"unlock.Game73.CraftPartner"};
    inline constexpr TargetRef CraftEntry{"unlock.Game73.CraftEntry"};
    inline constexpr TargetRef CheckCanOpenMap{"unlock.Game73.CheckCanOpenMap"};
    inline constexpr TargetRef ClockPageOk{"unlock.Game73.ClockPageOk"};
    inline constexpr TargetRef ClockPageClose{"unlock.Game73.ClockPageClose"};
    inline constexpr TargetRef ClockPageFinish{"unlock.Game73.ClockPageFinish"};
    inline constexpr TargetRef ClockPageBack{"unlock.Game73.ClockPageBack"};
    inline constexpr TargetRef DamageText{"unlock.Game73.DamageText"};
    inline constexpr TargetRef DamageColorList{"unlock.genshin.visual.damage_color_list"};
    inline constexpr TargetRef DamageColorArray{"unlock.genshin.visual.damage_color_array"};
    inline constexpr TargetRef DamageColor1{"unlock.Game73.DamageColor1"};
    inline constexpr TargetRef DamageColor2{"unlock.Game73.DamageColor2"};
    inline constexpr TargetRef DamageColor3{"unlock.Game73.DamageColor3"};
    inline constexpr TargetRef DamageColor4{"unlock.Game73.DamageColor4"};
    inline constexpr TargetRef SetupResinList{"unlock.Game73.SetupResinList"};
    inline constexpr TargetRef ResinListRead{"unlock.Game73.ResinListRead"};
    inline constexpr TargetRef RefreshResinList{"unlock.Game73.RefreshResinList"};
    inline constexpr TargetRef RefreshView{"unlock.Game73.RefreshView"};
    inline constexpr TargetRef ResinRefreshSetupCall{"unlock.genshin.resin.refresh_setup_call_site"};
    inline constexpr TargetRef ViewObject{"unlock.Game73.ViewObject"};
    inline constexpr TargetRef ViewStore{"unlock.Game73.ViewStore"};
    inline constexpr TargetRef ResinSetupViewRefreshJump{"unlock.genshin.resin.setup_view_refresh_jump"};
    inline constexpr TargetRef ResinContextShow{"unlock.Game73.ResinContextShow"};
    inline constexpr TargetRef ResinContextDisable{"unlock.Game73.ResinContextDisable"};
    inline constexpr TargetRef InventoryChanged{"unlock.Game73.InventoryChanged"};
    inline constexpr TargetRef BagSlotUpdate{"unlock.Game73.BagSlotUpdate"};
    inline constexpr TargetRef InventoryRead{"unlock.Game73.InventoryRead"};
    inline constexpr TargetRef ItemCount{"unlock.Game73.ItemCount"};
    inline constexpr TargetRef SourceEntry{"unlock.Game73.SourceEntry"};
    inline constexpr TargetRef DomainMapSourceGuardCall{"unlock.genshin.domain_map.source_guard_call_site"};
    inline constexpr TargetRef SourceGuard{"unlock.Game73.SourceGuard"};
    inline constexpr TargetRef DungeonTypeCheck{"unlock.Game73.DungeonTypeCheck"};
    inline constexpr TargetRef DomainMapDailyFightCall{"unlock.genshin.domain_map.daily_fight_call_site"};
    inline constexpr TargetRef ViewInput{"unlock.Game73.ViewInput"};
    inline constexpr TargetRef InputFilter{"unlock.Game73.InputFilter"};
    inline constexpr TargetRef ViewDispatch{"unlock.Game73.ViewDispatch"};
    inline constexpr TargetRef DispatchGate{"unlock.Game73.DispatchGate"};
    inline constexpr TargetRef DispatchConvert{"unlock.Game73.DispatchConvert"};
    inline constexpr TargetRef HorizontalSensitivity{"unlock.Game73.HorizontalSensitivity"};
    inline constexpr TargetRef VerticalSensitivity{"unlock.Game73.VerticalSensitivity"};
    inline constexpr TargetRef DeltaTime{"unlock.Game73.DeltaTime"};
    inline constexpr TargetRef SendEvent{"unlock.Game73.SendEvent"};
    inline constexpr TargetRef BlenderTick{"unlock.Game73.BlenderTick"};
    inline constexpr TargetRef BlendTimers{"unlock.Game73.BlendTimers"};
    inline constexpr TargetRef CollisionTick{"unlock.Game73.CollisionTick"};
    inline constexpr TargetRef CollisionGuard{"unlock.Game73.CollisionGuard"};
    inline constexpr TargetRef CollisionLookAt{"unlock.Game73.CollisionLookAt"};
    inline constexpr TargetRef DistanceCollect{"unlock.Game73.DistanceCollect"};
    inline constexpr TargetRef DistanceConfig{"unlock.Game73.DistanceConfig"};
    inline constexpr TargetRef DistanceWrite{"unlock.Game73.DistanceWrite"};
    inline constexpr TargetRef InitializeRadius{"unlock.Game73.InitializeRadius"};
    inline constexpr TargetRef RadiusWrite{"unlock.Game73.RadiusWrite"};
    inline constexpr TargetRef IsRadiusMode{"unlock.Game73.IsRadiusMode"};
    inline constexpr TargetRef UnderwaterPre{"unlock.Game73.UnderwaterPre"};
    inline constexpr TargetRef UnderwaterMain{"unlock.Game73.UnderwaterMain"};
    inline constexpr TargetRef UnderwaterPost{"unlock.Game73.UnderwaterPost"};
    inline constexpr TargetRef UnderwaterClear{"unlock.Game73.UnderwaterClear"};
    inline constexpr TargetRef CookHandler{"unlock.Game73.CookHandler"};
    inline constexpr TargetRef CookEntity{"unlock.Game73.CookEntity"};
    inline constexpr TargetRef CookPage{"unlock.Game73.CookPage"};
    inline constexpr TargetRef CookFire{"unlock.Game73.CookFire"};
    inline constexpr TargetRef CookFireParam{"unlock.Game73.CookFireParam"};
    inline constexpr TargetRef CookSubmit{"unlock.Game73.CookSubmit"};
    inline constexpr TargetRef ShowPage{"unlock.Game73.ShowPage"};
    inline constexpr TargetRef Expedition{"unlock.Game73.Expedition"};
    inline constexpr TargetRef ExpeditionParse{"unlock.Game73.ExpeditionParse"};
    inline constexpr TargetRef ExpeditionSubmit{"unlock.Game73.ExpeditionSubmit"};
    inline constexpr TargetRef AssetReader{"unlock.Game73.AssetReader"};
    inline constexpr TargetRef HashRead{"unlock.Game73.HashRead"};
    inline constexpr TargetRef RegionCompare{"unlock.Game73.RegionCompare"};
    inline constexpr TargetRef ResourceIdentifier{"unlock.Game73.ResourceIdentifier"};
    inline constexpr TargetRef PackResource{"unlock.Game73.PackResource"};
}

namespace Unity73
{
    inline constexpr Game73::TargetRef GetInstanceID{"unlock.Unity.GetInstanceID"};
    inline constexpr Game73::TargetRef FindObjectFromInstanceID{"unlock.Unity.FindObjectFromInstanceID"};
}
