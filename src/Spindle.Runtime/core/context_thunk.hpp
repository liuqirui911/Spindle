#ifndef SPINDLE_CONTEXT_THUNK_HPP
#define SPINDLE_CONTEXT_THUNK_HPP

#include <spindle/spindle.h>

#include <cstddef>
#include <cstdint>
#include <vector>

namespace spindle {

/* Stack layout used by the Runtime-generated instruction hook entry thunk:
   [0 .. sizeof(SpindleCpuContext))       captured registers and metadata
   [168 .. 176)                            return target slot (internal)
   [176 .. 272)                            XMM0-XMM5 save area (6 x 16 bytes)
   [272 .. 276)                            MXCSR save slot
   [276 .. 288)                            padding
   Above the frame (at +288)               saved RFLAGS from the initial pushfq */
inline constexpr size_t kContextFrameSize = 288;
inline constexpr size_t kContextTargetSlot = sizeof(SpindleCpuContext);
inline constexpr size_t kContextXmmSlots = 176;
inline constexpr size_t kContextMxcsrSlot = 272;
inline constexpr size_t kContextStackBytes = kContextFrameSize + 8;

static_assert(sizeof(SpindleCpuContext) == 168, "SpindleCpuContext layout changed; update context thunk encodings");
static_assert(kContextTargetSlot == 168, "unexpected context target slot");
static_assert(kContextStackBytes == 296, "unexpected context thunk stack footprint");

class ContextThunkBuilder {
public:
    std::vector<uint8_t> Build(uintptr_t rip, uintptr_t resume, uintptr_t original, uintptr_t callback) {
        code_.clear();

        // Save the original flags before SUB changes them. pushfq stores them
        // at [original_rsp - 8] == [frame_base + kContextFrameSize].
        Byte(0x9C);
        EmitSubRsp(static_cast<uint32_t>(kContextFrameSize));

        // Save every general-purpose register except RSP.
        const int regs[] = {0, 3, 1, 2, 6, 7, 5, 8, 9, 10, 11, 12, 13, 14, 15};
        for (const int reg : regs) StoreReg(reg, ContextOffset(reg));

        // Move the saved flags into the context. RAX is already saved.
        LoadReg(0, kContextFrameSize);
        StoreReg(0, offsetof(SpindleCpuContext, rflags));

        // The original RSP is frame_base + frame_size + 8 (pushed flags).
        Byte(0x48); Byte(0x8D); Byte(0x84); Byte(0x24);
        U32(static_cast<uint32_t>(kContextStackBytes));
        StoreReg(0, offsetof(SpindleCpuContext, rsp));

        // Preserve the volatile SSE state. The C++ callback may freely use
        // XMM0-XMM5 at an arbitrary mid-function hook point.
        for (int xmm = 0; xmm < 6; ++xmm) {
            const size_t disp = kContextXmmSlots + static_cast<size_t>(xmm) * 16;
            Byte(0xF3); Byte(0x0F); Byte(0x7F);
            Byte(static_cast<uint8_t>(0x84 | (xmm << 3)));
            Byte(0x24); U32(static_cast<uint32_t>(disp));
        }
        Byte(0x0F); Byte(0xAE); Byte(0x9C); Byte(0x24); U32(static_cast<uint32_t>(kContextMxcsrSlot));

        StoreImm64At(offsetof(SpindleCpuContext, rip), rip);
        StoreImm64At(offsetof(SpindleCpuContext, resume_address), resume);
        StoreImm64At(offsetof(SpindleCpuContext, original), original);
        StoreImm32At(offsetof(SpindleCpuContext, struct_size), static_cast<uint32_t>(sizeof(SpindleCpuContext)));
        StoreImm32At(offsetof(SpindleCpuContext, abi_version), SPINDLE_HOOK_CONTEXT_ABI_VERSION);

        // Call the C++ callback with an aligned stack and a pointer to the
        // captured context. R12 is callee-saved, so it survives the callback
        // (R10/R11 are volatile and cannot hold the frame pointer across it).
        Byte(0x49); Byte(0x89); Byte(0xE4);              // mov r12, rsp
        Byte(0x48); Byte(0x83); Byte(0xE4); Byte(0xF0);  // and rsp, -16
        Byte(0x48); Byte(0x83); Byte(0xEC); Byte(0x20);  // sub rsp, 32 (shadow space)
        Byte(0x4C); Byte(0x89); Byte(0xE1);              // mov rcx, r12
        Byte(0x48); Byte(0xB8); U64(callback);           // mov rax, callback
        Byte(0xFF); Byte(0xD0);                          // call rax
        Byte(0x49); Byte(0x89); Byte(0xC3);              // mov r11, rax
        Byte(0x4C); Byte(0x89); Byte(0xE4);              // mov rsp, r12
        StoreReg(11, kContextTargetSlot);

        // Restore SSE state, RFLAGS and every GPR. The handler's selected jump
        // target lives in the frame's trailing slot and is consumed by a
        // memory-indirect JMP after RSP is restored, so nothing is clobbered.
        for (int xmm = 0; xmm < 6; ++xmm) {
            const size_t disp = kContextXmmSlots + static_cast<size_t>(xmm) * 16;
            Byte(0xF3); Byte(0x0F); Byte(0x6F);
            Byte(static_cast<uint8_t>(0x84 | (xmm << 3)));
            Byte(0x24); U32(static_cast<uint32_t>(disp));
        }
        Byte(0x0F); Byte(0xAE); Byte(0x94); Byte(0x24); U32(static_cast<uint32_t>(kContextMxcsrSlot));
        Byte(0xFF); Byte(0xB4); Byte(0x24);
        U32(static_cast<uint32_t>(offsetof(SpindleCpuContext, rflags)));  // push [rsp+rflags]
        Byte(0x9D);                                                        // popfq

        for (const int reg : regs) LoadReg(reg, ContextOffset(reg));

        Byte(0x48); Byte(0x8D); Byte(0xA4); Byte(0x24);  // lea rsp, [rsp+stack_bytes]
        U32(static_cast<uint32_t>(kContextStackBytes));
        Byte(0xFF); Byte(0xA4); Byte(0x24);              // jmp qword ptr [rsp+target_slot-stack_bytes]
        U32(static_cast<uint32_t>(static_cast<int32_t>(kContextTargetSlot) -
                                  static_cast<int32_t>(kContextStackBytes)));
        return code_;
    }

private:
    static size_t ContextOffset(int reg) {
        switch (reg) {
            case 0: return offsetof(SpindleCpuContext, rax);
            case 3: return offsetof(SpindleCpuContext, rbx);
            case 1: return offsetof(SpindleCpuContext, rcx);
            case 2: return offsetof(SpindleCpuContext, rdx);
            case 6: return offsetof(SpindleCpuContext, rsi);
            case 7: return offsetof(SpindleCpuContext, rdi);
            case 5: return offsetof(SpindleCpuContext, rbp);
            case 8: return offsetof(SpindleCpuContext, r8);
            case 9: return offsetof(SpindleCpuContext, r9);
            case 10: return offsetof(SpindleCpuContext, r10);
            case 11: return offsetof(SpindleCpuContext, r11);
            case 12: return offsetof(SpindleCpuContext, r12);
            case 13: return offsetof(SpindleCpuContext, r13);
            case 14: return offsetof(SpindleCpuContext, r14);
            case 15: return offsetof(SpindleCpuContext, r15);
            default: return 0;
        }
    }

    void Byte(uint8_t value) { code_.push_back(value); }
    void U32(uint32_t value) {
        for (int i = 0; i < 4; ++i) code_.push_back(static_cast<uint8_t>(value >> (8 * i)));
    }
    void U64(uint64_t value) {
        for (int i = 0; i < 8; ++i) code_.push_back(static_cast<uint8_t>(value >> (8 * i)));
    }
    void EmitSubRsp(uint32_t amount) {
        Byte(0x48); Byte(0x81); Byte(0xEC); U32(amount);
    }
    void StoreReg(int reg, size_t disp) {
        Byte(static_cast<uint8_t>(0x48 | (reg >= 8 ? 0x04 : 0)));
        Byte(0x89);
        Byte(static_cast<uint8_t>(0x84 | ((reg & 7) << 3)));
        Byte(0x24);
        U32(static_cast<uint32_t>(disp));
    }
    void LoadReg(int reg, size_t disp) {
        Byte(static_cast<uint8_t>(0x48 | (reg >= 8 ? 0x04 : 0)));
        Byte(0x8B);
        Byte(static_cast<uint8_t>(0x84 | ((reg & 7) << 3)));
        Byte(0x24);
        U32(static_cast<uint32_t>(disp));
    }
    void StoreImm64At(size_t disp, uint64_t value) {
        Byte(0x48); Byte(0xB8); U64(value);
        StoreReg(0, disp);
    }
    void StoreImm32At(size_t disp, uint32_t value) {
        // 32-bit C7 /0 store: writing the two headers must not spill into the
        // following qword register slot (offset 4 + 8 would clobber RAX low).
        Byte(0xC7);
        Byte(0x84); Byte(0x24); U32(static_cast<uint32_t>(disp));
        U32(value);
    }

    std::vector<uint8_t> code_;
};

}  // namespace spindle

#endif  // SPINDLE_CONTEXT_THUNK_HPP
