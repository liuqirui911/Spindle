# fsr_bridge 宿主源码

本目录是 Spindle `fsr_bridge` 宿主 Mod 的源码归属地。编译产物放到主仓库
`dist\mods\fsr_bridge\`，再由 `D:\Spindle-Mods\scripts\fetch-fsr-bridge.ps1`
与上游 Dx11FsrBridge Release 拼装为可部署模组。

宿主只负责三件事：

1. 读取 Runtime 配置目录中的 `fsr_bridge.txt` 与 `Dx11FsrBridge.ini`；
2. 把归属相关的受控项写回 `mods\fsr_bridge\Bridge\Dx11FsrBridge.ini`；
3. 在 Spindle 启动的挂起阶段加载 `Bridge\Dx11FsrBridge.dll`，并导出能力位。

## 构建

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File D:\Spindle\tools\fsr-bridge-host\build.ps1
powershell.exe -NoProfile -ExecutionPolicy Bypass -File D:\Spindle\tools\fsr-bridge-host\build.ps1 -Clean
```

要求 Windows x64、Visual Studio MSVC（C++20）和 CMake 3.24+。构建使用主仓库
`src\Spindle.Runtime\mod-api\include` 下的 `spindle.h`，输出：

```text
D:\Spindle\dist\mods\fsr_bridge\fsr_bridge.dll
D:\Spindle\dist\mods\fsr_bridge\spindle.mod.json
D:\Spindle\dist\mods\fsr_bridge\spindle.ui.json
```

宿主仅依赖 `KERNEL32.dll`，不链接 `SpindleRuntime.lib`。`build.ps1 -Clean` 只清理
`build\fsr-bridge-host`，不会删除 `dist\mods\fsr_bridge` 中由转换脚本拼装的
`Bridge\`、`AMD\` 与 `release.json`。

## 源码与产物边界

- 源码位置：本目录、主仓库 `src` 和 `tools`。
- 主仓库构建产物：`D:\Spindle\dist\mods\fsr_bridge`。
- 本地二进制存放区与第三方转换脚本：`D:\Spindle-Mods`。
- `D:\Spindle-Mods` 只保存可部署模组二进制和转换脚本，不保存 `.cpp`、头文件、`CMakeLists.txt` 或构建目录。

## 宿主配置

| 键 | 默认 | 说明 |
|---|---|---|
| `Enabled` | `1` | `0` 时不加载 `Dx11FsrBridge.dll`，能力位为 `0` |
| `RenderScaleOwner` | `spindle` | `spindle` 强制 `RenderScaleMenu=0`；`bridge` 强制 `RenderScaleMenu=1` 并导出 `0x2` |
| `UpscaleBackend` | `native` | `native`、`ngx` 或 `auto` |
| `BridgeOsd` | `0` | 上游 OSD 开关 |
| `FrameGen` | `0` | 上游帧生成开关 |
| `LowLatency` | `off` | `off`、`on` 或 `boost` |

宿主会在首次启动时写入缺失的 `fsr_bridge.txt`，并从
`mods\fsr_bridge\Bridge\Dx11FsrBridge.ini` 复制种子生成用户配置
`Dx11FsrBridge.ini`。`FfxAntiLag2MaxFps` 始终强制为 `0`。

## Loader UI

`spindle.ui.json` 随宿主 DLL 一起暂存，用于在 Loader 界面生成「FSR Bridge」页
（`order=25`，6 项，写入 `fsr_bridge.txt`）：

| 字段 | 类型 | 默认 | 说明 |
|---|---|---|---|
| `Enabled` | bool | `1` | 关闭后不加载 `Dx11FsrBridge.dll` |
| `RenderScaleOwner` | string | `spindle` | `spindle` 或 `bridge` |
| `UpscaleBackend` | string | `native` | `native` / `ngx` / `auto` |
| `BridgeOsd` | bool | `0` | 上游内置 OSD |
| `FrameGen` | bool | `0` | 上游帧生成 |
| `LowLatency` | string | `off` | `off` / `on` / `boost` |

界面修改会立即写入 `fsr_bridge.txt`，宿主在下次游戏启动时读取并同步到
`Bridge\Dx11FsrBridge.ini`。转换脚本 `fetch-fsr-bridge.ps1` 会复制该 schema，
并可用 `-InstallDist` 将完整包同步到主仓库 `dist\mods\fsr_bridge`。

## 能力导出

头文件位于 `include\spindle\fsr_bridge.h`，导出函数：

```cpp
extern "C" __declspec(dllexport) uint32_t SPINDLE_CALL
spindle_fsr_bridge_caps();
```

- `SPINDLE_FSR_BRIDGE_CAPS_UPSCALE = 0x1`
- `SPINDLE_FSR_BRIDGE_CAPS_RENDER_SCALE = 0x2`

Runtime 或 `unlock` 可通过 `mod_symbol(context, "fsr_bridge", "spindle_fsr_bridge_caps")`
查询能力位；当渲染精度归 Bridge 所有时，`unlock` 跳过自身的
`UpdateInnerTarget` Hook。
