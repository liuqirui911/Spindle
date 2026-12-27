#include "Config.h"
#include "../ResinChoices/ResinChoices.h"
#include "../DomainMap/DomainMap.h"
#include "../Core/Utils.h"
#include "../unlock_bridge.h"
#include <algorithm>
#include <atomic>
#include <cctype>
#include <cmath>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <map>
#include <string>

ModConfig g_Config;
static std::atomic<unsigned int> g_ResinChoiceMask{31};

namespace Config
{
    ModConfig& Get() { return g_Config; }

    unsigned int GetResinChoiceMask()
    {
        return g_ResinChoiceMask.load(std::memory_order_acquire);
    }

    static std::string Trim(std::string s)
    {
        size_t a = 0, b = s.size();
        while (a < b && std::isspace(static_cast<unsigned char>(s[a]))) ++a;
        while (b > a && std::isspace(static_cast<unsigned char>(s[b - 1]))) --b;
        return s.substr(a, b - a);
    }

    static bool ParseBool(const std::string& value, bool fallback)
    {
        std::string v = Trim(value);
        if (v == "1" || _stricmp(v.c_str(), "true") == 0 || _stricmp(v.c_str(), "yes") == 0 || _stricmp(v.c_str(), "on") == 0) return true;
        if (v == "0" || _stricmp(v.c_str(), "false") == 0 || _stricmp(v.c_str(), "no") == 0 || _stricmp(v.c_str(), "off") == 0) return false;
        return fallback;
    }

    static int ParseInt(const std::string& value, int fallback)
    {
        char* end = nullptr;
        long v = std::strtol(Trim(value).c_str(), &end, 0);
        return (end && *end == '\0') ? static_cast<int>(v) : fallback;
    }

    static float ParseFloat(const std::string& value, float fallback)
    {
        char* end = nullptr;
        double v = std::strtod(Trim(value).c_str(), &end);
        return (end && *end == '\0' && std::isfinite(v)) ? static_cast<float>(v) : fallback;
    }

    static int ParseVk(const std::string& value, int fallback)
    {
        std::string v = Trim(value);
        if (v.empty()) return fallback;
        char* end = nullptr;
        long n = std::strtol(v.c_str(), &end, 0);
        if (end && *end == '\0' && n >= 0 && n <= 0xFF) return static_cast<int>(n);
        if ((v[0] == 'F' || v[0] == 'f') && v.size() >= 2) {
            char* e2 = nullptr;
            long f = std::strtol(v.c_str() + 1, &e2, 10);
            if (e2 && *e2 == '\0' && f >= 1 && f <= 12) return VK_F1 + static_cast<int>(f) - 1;
        }
        if (_stricmp(v.c_str(), "END") == 0) return VK_END;
        if (_stricmp(v.c_str(), "HOME") == 0) return VK_HOME;
        if (_stricmp(v.c_str(), "INSERT") == 0) return VK_INSERT;
        if (_stricmp(v.c_str(), "DELETE") == 0) return VK_DELETE;
        if (_stricmp(v.c_str(), "PAGEUP") == 0) return VK_PRIOR;
        if (_stricmp(v.c_str(), "PAGEDOWN") == 0) return VK_NEXT;
        if (_stricmp(v.c_str(), "PAUSE") == 0) return VK_PAUSE;
        if (v.size() == 1) {
            const char c = v[0];
            if (c >= 'a' && c <= 'z') return c - 'a' + 'A';
            if (c >= 'A' && c <= 'Z') return c;
            if (c >= '0' && c <= '9') return c;
        }
        return fallback;
    }

    static const std::string* Find(const std::map<std::string, std::string>& values, const char* key)
    {
        for (const auto& pair : values) {
            if (_stricmp(pair.first.c_str(), key) == 0) return &pair.second;
        }
        return nullptr;
    }

    static std::string GetStr(const std::map<std::string, std::string>& values, const char* key, const std::string& fallback)
    {
        const std::string* v = Find(values, key);
        return v ? Trim(*v) : fallback;
    }

    static bool GetBool(const std::map<std::string, std::string>& values, const char* key, bool fallback)
    {
        const std::string* v = Find(values, key);
        return v ? ParseBool(*v, fallback) : fallback;
    }

    static int GetInt(const std::map<std::string, std::string>& values, const char* key, int fallback)
    {
        const std::string* v = Find(values, key);
        return v ? ParseInt(*v, fallback) : fallback;
    }

    static float GetFloat(const std::map<std::string, std::string>& values, const char* key, float fallback)
    {
        const std::string* v = Find(values, key);
        return v ? ParseFloat(*v, fallback) : fallback;
    }

    static int GetVk(const std::map<std::string, std::string>& values, const char* key, int fallback)
    {
        const std::string* v = Find(values, key);
        return v ? ParseVk(*v, fallback) : fallback;
    }

    void Load()
    {
        std::map<std::string, std::string> values;
        const wchar_t* dir = unlock_bridge::ConfigDir();
        if (dir && *dir) {
            wchar_t path[MAX_PATH];
            swprintf_s(path, L"%ls\\unlock.txt", dir);
            FILE* file = nullptr;
            if (_wfopen_s(&file, path, L"rb") == 0 && file) {
                char line[512];
                while (fgets(line, sizeof(line), file)) {
                    char* p = line;
                    while (*p == ' ' || *p == '\t') ++p;
                    if (*p == '#' || *p == ';' || *p == '\0' || *p == '\r' || *p == '\n') continue;
                    char* eq = strchr(p, '=');
                    if (!eq) continue;
                    *eq = '\0';
                    std::string key = Trim(p);
                    std::string val = Trim(eq + 1);
                    if (!key.empty()) values[key] = val;
                }
                fclose(file);
            }
        }

        ModConfig c;
        c.debug_console = GetBool(values, "DebugConsole", c.debug_console);
        c.enable_fps_clamp = GetBool(values, "PreventDetectionPopup", c.enable_fps_clamp);
        c.enable_anti_censor = GetBool(values, "EnableAntiCensor", c.enable_anti_censor);
        c.enable_fps_clamp = GetBool(values, "PreventDetectionPopup", c.enable_fps_clamp);

        c.disable_camera_smooth = GetBool(values, "DisableCameraSmooth", c.disable_camera_smooth);
        c.disable_camera_blend = GetBool(values, "DisableCameraBlend", c.disable_camera_blend);
        c.disable_camera_collision = GetBool(values, "DisableCameraCollision", c.disable_camera_collision);

        c.enable_camera_distance = GetBool(values, "EnableCameraDistance", c.enable_camera_distance);
        c.camera_max_distance = GetFloat(values, "CameraMaxDistance", c.camera_max_distance);
        if (!std::isfinite(c.camera_max_distance) || c.camera_max_distance < 6.0f) c.camera_max_distance = 6.0f;

        c.enable_camera_offset = GetBool(values, "EnableCameraOffset", c.enable_camera_offset);
        c.camera_offset_key = GetVk(values, "CameraOffsetKey", c.camera_offset_key);
        c.camera_offset_x = std::clamp(GetFloat(values, "CameraOffsetX", c.camera_offset_x), -5.0f, 5.0f);
        c.camera_offset_z = std::clamp(GetFloat(values, "CameraOffsetZ", c.camera_offset_z), -5.0f, 5.0f);
        c.camera_offset_y = std::clamp(GetFloat(values, "CameraOffsetY", GetFloat(values, "CameraHeightOffset", c.camera_offset_y)), -5.0f, 5.0f);
        c.camera_height_transition_speed = std::clamp(GetFloat(values, "CameraHeightTransitionSpeed", c.camera_height_transition_speed), 0.1f, 30.0f);

        c.use_touch_screen = GetBool(values, "TouchScreen", c.use_touch_screen);
        c.hide_quest_banner = GetBool(values, "HideQuestBanner", c.hide_quest_banner);
        c.hide_uid = GetBool(values, "HideUID", c.hide_uid);
        c.use_resin_000106 = GetBool(values, "ResinItem000106", c.use_resin_000106);
        c.use_resin_000201 = GetBool(values, "ResinItem000201", c.use_resin_000201);
        c.use_resin_107009 = GetBool(values, "ResinItem107009", c.use_resin_107009);
        c.use_resin_107012 = GetBool(values, "ResinItem107012", c.use_resin_107012);
        c.use_resin_220007 = GetBool(values, "ResinItem220007", c.use_resin_220007);
        c.disable_show_damage_text = GetBool(values, "DisableDamageText", c.disable_show_damage_text);
        c.disable_fog = GetBool(values, "DisableFog", c.disable_fog);
        c.disable_character_fade = GetBool(values, "DisableCharFade", c.disable_character_fade);
        c.enable_redirect_craft_override = GetBool(values, "RedirectCraft", c.enable_redirect_craft_override);
        c.enable_domain_map = GetBool(values, "EnableDomainMap", GetBool(values, "EnableDungeonMap", c.enable_domain_map));
        c.craft_key = GetVk(values, "CraftKey", c.craft_key);
        c.enable_custom_title = GetBool(values, "EnableCustomTitle", c.enable_custom_title);
        c.custom_title_text = GetStr(values, "CustomTitleText", c.custom_title_text);
        c.hide_main_ui = GetBool(values, "HideMainUI", c.hide_main_ui);
        c.hide_profile_uid = GetBool(values, "HideProfileUID", c.hide_profile_uid);
        c.hide_profile_birthday = GetBool(values, "HideProfileBirthday", c.hide_profile_birthday);
        c.use_system_cursor = GetBool(values, "UseSystemCursor", c.use_system_cursor);
        c.hide_grass = GetBool(values, "HideGrass", c.hide_grass);
        c.hide_grass_indiscriminate = GetBool(values, "HideGrassIndiscriminate", c.hide_grass_indiscriminate);
        c.enable_clock_speedup = GetBool(values, "ClockSpeedup", c.enable_clock_speedup);
        c.enable_auto_cook = GetBool(values, "AutoCook", c.enable_auto_cook);
        c.enable_auto_expedition = GetBool(values, "AutoExpedition", c.enable_auto_expedition);
        c.auto_cook_key = GetVk(values, "AutoCookKey", c.auto_cook_key);
        c.auto_expedition_key = GetVk(values, "AutoExpeditionKey", c.auto_expedition_key);
        c.enable_rainbow_damage = GetBool(values, "EnableRainbowDamage", c.enable_rainbow_damage);
        c.rainbow_damage_mode = GetInt(values, "RainbowDamageMode", c.rainbow_damage_mode);
        c.rainbow_fixed_color_idx = GetInt(values, "RainbowFixedColorIdx", c.rainbow_fixed_color_idx);
        c.disable_underwater_mask = GetBool(values, "DisableUnderwaterMask", c.disable_underwater_mask);
        c.enable_low_render_scale = GetBool(values, "LowRenderScale", c.enable_low_render_scale);
        c.render_scale_value = std::clamp(GetFloat(values, "RenderScaleValue", c.render_scale_value), 0.01f, 3.0f);
        c.enable_paimon_follow = GetBool(values, "EnablePaimonFollow", c.enable_paimon_follow);

        g_Config = c;
        const unsigned int choices =
            (g_Config.use_resin_000106 ? 1u : 0u) |
            (g_Config.use_resin_220007 ? 2u : 0u) |
            (g_Config.use_resin_107012 ? 4u : 0u) |
            (g_Config.use_resin_107009 ? 8u : 0u) |
            (g_Config.use_resin_000201 ? 16u : 0u);
        if (g_ResinChoiceMask.exchange(choices, std::memory_order_acq_rel) != choices)
            ResinChoices::ChoicesChanged();
        DomainMap::SetEnabled(g_Config.enable_domain_map);
    }
}
