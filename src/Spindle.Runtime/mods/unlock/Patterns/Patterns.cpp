#include "Patterns.h"
#include "Game73.h"
#include <Windows.h>
#include <iostream>

namespace Offsets
{
    bool InitOffsets()
    {
        const auto game = GetModuleHandleW(nullptr);
        if (game != GetModuleHandleW(L"YuanShen.exe")) return false;
        if (!Game73::GetFrameCount.Resolve() || !Game73::ChangeFOV.Resolve()) return false;
        std::cout << "[INFO] Selected 7.3.0 offsets\n";
        return true;
    }
}
