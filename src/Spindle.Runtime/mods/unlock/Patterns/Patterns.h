#pragma once
#include <cstdint>

namespace GameStrings
{
    inline constexpr const char* SynthesisPage = "SynthesisPage";
    inline constexpr const char* QuestBannerPath = "Canvas/Pages/InLevelMapPage/GrpMap/GrpPointTips/Layout/QuestBanner";
    inline constexpr const char* ProfileLayerPath = "/Canvas/Pages/PlayerProfilePage";
    inline constexpr const char* UIDPathMain = "/Canvas/Pages/PlayerProfilePage/GrpProfile/Right/GrpPlayerCard/UID";
    inline constexpr const char* ProfileUIDPath = "/Canvas/Pages/PlayerProfilePage/GrpProfile/Right/GrpPlayerCard/UID";
    inline constexpr const char* ProfileBirthdayTargets[] = {
        "/Canvas/Pages/PlayerProfilePage/GrpProfile/Right/GrpPlayerCard/Birthday",
        "/Canvas/Pages/PlayerProfilePage/GrpProfile/Right/GrpPlayerCard/BirthDay",
        "/Canvas/Pages/PlayerProfilePage/GrpProfile/Right/GrpPlayerCard/BirthdaySlot",
        "/Canvas/Pages/PlayerProfilePage/GrpProfile/Right/GrpPlayerCard/GrpBirthday",
        "/Canvas/Pages/PlayerProfilePage/GrpProfile/Left/GrpPlayerInfo/Birthday",
        "/Canvas/Pages/PlayerProfilePage/GrpProfile/Left/GrpPlayerInfo/BirthdaySlot",
        "/Canvas/Pages/PlayerProfilePage/GrpProfile/Left/GrpBaseInfo/Birthday",
        "/Canvas/Pages/PlayerProfilePage/GrpProfile/Left/GrpBaseInfo/BirthdaySlot",
        "Birthday",
        "BirthDay",
        "BirthdaySlot",
        "Birthdate",
        "BirthDate",
        "GrpBirthday"
    };
    inline constexpr const char* UIDPathWatermark = "/BetaWatermarkCanvas(Clone)/Panel/TxtUID";

    inline constexpr const char* PaimonPath = "/EntityRoot/OtherGadgetRoot/NPC_Guide_Paimon(Clone)";
    inline constexpr const char* DivePaimonPath = "/EntityRoot/OtherGadgetRoot/NPC_Guide_Paimon_Dive(Clone)";
    inline constexpr const char* BeydPaimonPath = "/EntityRoot/OtherGadgetRoot/Beyd_NPC_Kanban_Paimon(Clone)";
}

namespace Offsets
{

    // Remaining structural constants only. Offsets that are encoded in mapped
    // instructions are decoded at runtime from the resolved anchor bytes.
    namespace CameraTweaks
    {
        inline constexpr uint32_t InputModeField = 0x150;
        inline constexpr int KeyboardMouseMode = 2;
    }

    namespace CameraDistance
    {
        inline constexpr uint32_t MaximumFields[] = {0x60, 0x64, 0x68, 0x6C, 0xA4, 0xA8, 0xAC};
        inline constexpr uint32_t StateMode = 0x13C;
        inline constexpr uint32_t StateBlend = 0x34;
        inline constexpr uint32_t StateRadiusMode = 0x4C4;
    }

    namespace CameraCollision
    {
        inline constexpr uint32_t DesiredPosition = 0x60; // unboxed input state
        inline constexpr uint32_t CameraMode = 0x240;
        inline constexpr uint32_t EventTarget = 0x293;
        inline constexpr uint32_t CameraUp = 0x18; // CameraStateData.Up
        inline constexpr uint32_t Position = 0x30; // unboxed output pose
        inline constexpr uint32_t Orientation = 0x48;
    }

    namespace ResinChoices
    {
        // IL2CPP managed array payload layout; independent of game field layout.
        inline constexpr uint32_t ArrayData = 0x20;
    }

    namespace DomainMap
    {
        inline constexpr uint32_t DailyCallReturnBias = 0xA;
        inline constexpr uint32_t TypeToModules = 0x08;
        inline constexpr uint32_t GuardToModules = 0x12;

        inline constexpr uint32_t ModuleSceneSlot = 0x7DF0;
        inline constexpr uint32_t ModuleTransitionSlot = 0xE950;
        inline constexpr uint32_t ModuleDungeonSlot = 0x62C0;
        inline constexpr uint32_t SceneRootToScene = 0x70;
        inline constexpr uint32_t SceneToScript = 0x28;
        inline constexpr uint32_t ScriptState = 0x70;
        inline constexpr uint32_t SceneState = 0x58;
        inline constexpr uint32_t TransitionRootToObject = 0x68;
        inline constexpr uint32_t TransitionState = 0x28;
        inline constexpr uint32_t TransitionDungeonId = 0x44;
        inline constexpr uint32_t DungeonId = 0x1D4;
    }

    bool InitOffsets();
}
