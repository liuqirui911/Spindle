#include "Patterns.h"
#include "Game73.h"
#include <Windows.h>
#include <iostream>

namespace Offsets
{
    bool InitOffsets()
    {
        const auto game = GetModuleHandleW(nullptr);
        const bool is_cn = game == GetModuleHandleW(L"YuanShen.exe");
        const bool is_os = game == GetModuleHandleW(L"GenshinImpact.exe");
        if (!is_cn && !is_os) return false;
        if (!Game73::GetFrameCount.Resolve() || !Game73::ChangeFOV.Resolve()) return false;
        std::cout << (is_os ? "[INFO] Selected 7.3.0 OS offsets\n"
                            : "[INFO] Selected 7.3.0 CN offsets\n");
        return true;
    }
}
