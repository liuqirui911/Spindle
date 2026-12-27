#define NOMINMAX
#include <windows.h>

#include <atomic>
#include <cstdint>

extern "C" __declspec(dllexport) __declspec(noinline) void MockTick(void* self) {
    if (self != nullptr) {
        volatile int32_t* value = static_cast<volatile int32_t*>(self);
        *value = *value + 1;
    }
}

int wmain(int argc, wchar_t** argv) {
    volatile int32_t counter = 0;
    int iterations = 200;
    if (argc >= 2) {
        int parsed = _wtoi(argv[1]);
        if (parsed > 0 && parsed <= 5000) iterations = parsed;
    }
    for (int i = 0; i < iterations; ++i) {
        MockTick(const_cast<int32_t*>(&counter));
        Sleep(5);
    }
    return 0;
}
