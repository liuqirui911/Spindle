#pragma once
#include <cstddef>
#include <cstdint>

namespace Scanner
{
    // Reads a RIP-relative displacement from a native instruction. Signature
    // lookup itself is owned by Spindle mapping files (core.json).
    void* ResolveRelative(void* instruction, int offset = 1, int instrSize = 5);

    // Reads an operand byte/dword from a resolved mapping anchor. Callers must
    // validate the decoded value (nonzero, range, alignment) before use.
    uint8_t ReadU8(const void* instruction, size_t offset);
    uint32_t ReadU32(const void* instruction, size_t offset);
}
