#pragma once
#include "../Core/SharedState.h"
#include <d3d11.h>

bool LoadTextureFromFile(const char* filename, ID3D11Device* device, ID3D11ShaderResourceView** out_srv, int* out_width,
                         int* out_height);
float GetProcessCpuUsage();
void WINAPI hk_PlayerPerspective(void* a1, float a2, void* a3);
void WINAPI hk_CraftEntry(void* _this);
void WINAPI hk_SetActive(void* pThis, bool active);
bool IsCameraPageActiveFromEvents();
void InitGrassTracking();
void ApplyGrassVisibility();
auto hk_DisplayFog(__int64 a1, __int64 a2) -> __int64;

bool CheckWindowFocused(HWND window);
