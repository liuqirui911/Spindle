#include "Scanner.h"
#include <Windows.h>
#include <cstring>

namespace Scanner
{
    void* ResolveRelative(void* instruction, int offset, int instrSize)
    {
        if (!instruction) return nullptr;
        __try
        {
            const auto address = reinterpret_cast<uintptr_t>(instruction);
            return reinterpret_cast<void*>(address + instrSize + *reinterpret_cast<int32_t*>(address + offset));
        }
        __except (EXCEPTION_EXECUTE_HANDLER) { return nullptr; }
    }

    uint8_t ReadU8(const void* instruction, size_t offset)
    {
        if (!instruction) return 0;
        __try
        {
            return *reinterpret_cast<const uint8_t*>(static_cast<const uint8_t*>(instruction) + offset);
        }
        __except (EXCEPTION_EXECUTE_HANDLER) { return 0; }
    }

    uint32_t ReadU32(const void* instruction, size_t offset)
    {
        if (!instruction) return 0;
        __try
        {
            uint32_t value = 0;
            memcpy(&value, static_cast<const uint8_t*>(instruction) + offset, sizeof(value));
            return value;
        }
        __except (EXCEPTION_EXECUTE_HANDLER) { return 0; }
    }
}
