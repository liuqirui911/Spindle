#pragma once
#include <cstdint>

namespace CameraTweaks
{
    void Init();
    // Decoded from the mapped InputRoot anchor; zero until Init succeeds.
    uint32_t InputManagerSlot();
}
