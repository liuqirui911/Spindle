# Spindle Mod 开发指南

## 1. Mod 目录与清单

每个 Mod 是 `modsDir` 下的一个目录，目录中必须包含 `spindle.mod.json` 和入口 DLL：

~~~text
mods\my_mod\
├─ spindle.mod.json
└─ my_mod.dll
~~~

`spindle.mod.json`：

~~~json
{
  "schemaVersion": 1,
  "id": "spindle.example.my_mod",
  "version": "0.1.0",
  "entry": "my_mod.dll",
  "dependencies": {
    "spindle": ">=0.1.0",
    "genshin": "7.3.*"
  }
}
~~~

| 字段 | 说明 |
|---|---|
| `schemaVersion` | 固定为 1 |
| `id` | 唯一 Mod ID；不能为 `spindle` 或当前 `gameId` |
| `version` | 语义化版本 `major.minor.patch` |
| `entry` | Mod 目录内的相对 DLL 路径；禁止逃出目录 |
| `dependencies` | 可选依赖表 |

依赖约束支持：精确版本、`>= <= > < ==`、通配符（如 `7.3.*`）、`^`、`~`、逗号分隔的 AND。特殊依赖名：

- `spindle`：当前 Runtime 版本（0.1.0）。
- 当前 `gameId` / Adapter id（例如 `genshin`）：Adapter 报告的 `game_version`（7.3.0）。
- 其他名字：必须是另一个 Mod 的 `id`。

Runtime 会对 Mod 依赖做拓扑排序，并采用以下加载策略：

- **版本约束不满足只告警**：`spindle`、当前游戏/Adapter、其他 Mod 的版本约束不满足时，日志记录 `mod version mismatch` WARN，Mod 继续加载并标记为版本不匹配。
- **不匹配的 Mod 可以运行非 Hook 功能**：日志、事件、`resolve_symbol` 等仍可调用；但 `hook_attach` 会被拒绝并返回 `17`（`SPINDLE_ERR_DEPENDENCY`），同时记录 ERROR。
- **直接 Hook 的不匹配 Mod 会退出**：如果在 `spindle_main` 初始化阶段调用 `hook_attach`，Runtime 在入口点返回后以状态码 `17` 终止 Mod 加载，Injector 保持目标挂起并终止它；如果在 `spindle_client` 或事件回调阶段才尝试，Hook 被拒绝并记 ERROR，不会安装代码修改。
- **结构性错误仍会失败**：缺失 Mod 依赖、重复 ID、循环依赖、非法 manifest 或入口 DLL 缺失仍按原有错误码在加载前失败。
- Runtime 只能约束通过 `hook_attach` 安装的逻辑 Hook；绕过 API 自行改内存的 Mod 不受这套检查保护。

## 2. 入口点

Mod DLL 不链接 `SpindleRuntime.lib`，只包含 `<spindle/spindle.h>` 并通过函数表调用 Runtime：

~~~cpp
#include <spindle/spindle.h>

SPINDLE_MOD_EXPORT void SPINDLE_CALL spindle_main(const SpindleModContext* context) {
    // 只加载一次。注册事件、安装 hook、记日志；不要在此时调用游戏托管 API。
}

SPINDLE_MOD_EXPORT void SPINDLE_CALL spindle_client(const SpindleModContext* context) {
    // 可选导出。游戏第一帧进入 Adapter 钩子时在主线程调用一次。
}
~~~

- `spindle_main`：必选；Runtime 在初始化线程按依赖顺序调用。
- `spindle_client`：可选；Genshin Adapter 的第一次 `GameManager.Update` 内调用，此时主线程已进入游戏帧循环。
- 入口点不应抛出 C++ 异常穿过 DLL 边界。

`SpindleModContext` 字段：`id`、`version`、`mod_dir`、`config_dir`、`api`、`adapter_api`。`config_dir` 已自动创建。

## 3. SpindleApi 函数表

`context->api` 指向 Runtime Core 填充的 `SpindleApi`：

| 函数 | 行为 |
|---|---|
| `log(context, level, message)` | 写入 `spindle-loader.log`，带 `[mod id]` 前缀，并输出到调试器 |
| `resolve_symbol(context, symbol_id, &address, &signature)` | 先查 `core.json`（特征扫描并校验 prologue），再查 `spindle.map`（7.3.0 全量 RVA 索引）；返回绝对地址，`signature` 为 ABI 字符串（core）或 dump 参数类型列表（map，可为空串）。同名多 RVA 需要参数列表或 `@0xRVA` 消歧，否则返回 4 |
| `hook_attach(context, target_id, detour, &original, options, &handle)` | 对映射目标安装逻辑 hook；`out_original` 是可调用的原函数/下一级链入口 |
| `hook_attach_instruction(context, target_id, callback, options, &handle)` | 对映射目标安装指令级上下文 hook（函数入口或函数中间指令点）；回调接收 `SpindleCpuContext*` 并返回下一跳地址 |
| `hook_attach_api(context, module_name, function_name, detour, &original, options, &handle)` | 对已加载模块的导出函数（如 `user32.dll!SetCursor`）安装 detour，由 Runtime hook 链统一管理 |
| `hook_enable(handle)` / `hook_disable(handle)` | 启用/停用逻辑 hook 并原子重建优先级链 |
| `hook_remove(handle)` | 移除逻辑 hook；目标无剩余 hook 时恢复原始字节 |
| `event_subscribe(context, event_id, callback, user, priority, &sub)` | 订阅事件；priority 大者先回调，同优先级按订阅先后 |
| `event_unsubscribe(sub)` | 取消订阅 |
| `event_emit(context, event_id, payload, size)` | 派发事件；回调在当前线程同步执行 |
| `mod_symbol(context, mod_id, export_name)` | 在指定已加载 Mod 上查找额外导出符号 |

Hook 选项 `SpindleHookOptions`：

~~~cpp
SpindleHookOptions options{};
options.struct_size = sizeof(SpindleHookOptions);
options.signature = "void(int32_t)";
options.priority = 100;                      // 数值越大越先执行
options.flags = SPINDLE_HOOK_FLAG_ENABLE_NOW; // 不设置则初始为停用
~~~

规则：

- **Hook 引擎边界**：`SpindleRuntime` 内部静态链接 MinHook 作为统一物理 Hook 引擎，允许直接调用 `MH_*`；随包第一方 Mod（`fps_unlock`、`freecam`、`team_switch_skip`、`unlock`）只链接 `spindle_mod_api`，必须通过 `hook_attach` / `hook_attach_instruction` / `hook_attach_api` 接入，不直接链接或调用 MinHook。第三方 Mod 可按需自带 MinHook，但不会获得 Runtime 的映射校验、目标冲突检测、Hook 链与统一生命周期管理。
- `resolve_symbol` 可查询 `core.json` 与 `spindle.map`：`core.json` 符号优先；`spindle.map` 只用于地址解析（例如调用游戏方法），`hook_attach`/`validate_target` 仍只接受 `core.json` 中带 prologue 的目标。
- 版本约束不满足的 Mod 调用 `hook_attach` 时返回 `17` 且不安装 Hook；初始化阶段（`spindle_main`）出现该调用会终止整个 Runtime 初始化。
- `spindle.map` 查询形式：`Type$$Method`、`Type::Method`、`Type::Method(paramTypes...)`（dump C++ 参数拼写）以及 `...@0xRVA`；具体格式见 [SPINDLE_MAP.md](SPINDLE_MAP.md)。
- Runtime 启动加载映射时完成特征唯一匹配与 prologue 校验；Mod 安装 hook 时直接使用已解析并校验的地址。
- 同一物理目标支持多个逻辑 hook：按 priority 降序组成链；每个 hook 拿到的 `out_original` 会跳到下一个 hook 或 MinHook trampoline。链拓扑（attach/enable/disable/remove）应在 Mod 初始化阶段（游戏进程仍挂起）完成；运行期只切换配置/原子开关，不从游戏线程重建链。
- 不调用 `out_original` 即可截断后续链。
- `hook_remove` 会先从逻辑链摘除节点并把 `head_stub` 指回 trampoline；被摘除节点的入口 thunk / original stub 延迟到 Runtime 关闭时统一释放，避免并发线程仍在该节点代码中执行时出现 use-after-free。物理 hook 与其 trampoline 保留到 Runtime 卸载阶段，不再即时恢复目标原始字节。
- `SpindleApi` 只允许在尾部追加成员；读取较新成员前必须使用 `SPINDLE_API_HAS(context->api, member)` 按 `struct_size` 探测，旧 Runtime 上会安全返回 false。
- `GameManager.Update` 标记为 Adapter 保留目标，Mod 的 `hook_attach` 会得到 `SPINDLE_ERR_CONFLICT`。
- Hook 回调运行在触发目标的线程上；游戏事件回调运行在游戏主线程。

### 指令上下文 hook

映射目标带 prologue（包括函数中间指令点，如 `unlock.Game73.RegionCompare`）时可用 `hook_attach_instruction`：

~~~cpp
uintptr_t SPINDLE_CALL OnInstruction(SpindleCpuContext* ctx) {
    // ctx 保存 hook 点处的 GPR/RFLAGS；ctx->rip 为 hook 点地址，
    // ctx->original 为 Runtime 链的下一节点/原跳板，
    // ctx->resume_address 为跳过被覆盖指令后的下一条指令地址。
    if (skip_condition) {
        ctx->rax = 0;                  // 可修改寄存器
        return ctx->resume_address;    // 跳过原指令
    }
    return ctx->original;              // 执行原指令并回到 Runtime 链
}
~~~

- 回调按 Windows x64 ABI 调用；Runtime 生成的入口 thunk 会保存/恢复全部 GPR、RFLAGS、XMM0–XMM5 与 MXCSR（回调自身保留 XMM6–XMM15），并修正栈对齐。
- 回调返回的地址会被恢复完整寄存器状态后跳转；可以返回 `ctx->original`、`ctx->resume_address` 或自定义的原生分支地址。
- 回调必须快速、不能抛出 C++ 异常，且返回值必须是有效的非零可执行地址；不要在高频指令点写日志或分配内存。
- `ctx->rsp` / `ctx->rip` 是只读元数据；thunk 总会恢复原始栈指针，不能通过修改 `ctx->rsp` 切换栈。
- 保存范围为 GPR、RFLAGS、XMM0–XMM5（低 128 位）与 MXCSR；YMM/AVX 高 128 位不在保存范围内，指令 hook 目标应限定为不在 hook 点持有活跃 AVX/YMM 状态的代码（当前 unlock 的 3 个目标已核对为纯 GPR/SSE 路径）。
- 指令长度在 MinHook 改写目标前用 HDE 解码；目标同样必须具备 mapping 与 prologue 校验。当前 API 假定目标前几条指令不包含 RET、短跳或会被 MinHook patchAbove 的特殊边界指令；新增指令 hook 目标时应核对 `resume_address` 与实际 MinHook trampoline 覆盖长度。

## 4. Genshin 事件与专用 API

头文件：`<spindle/genshin.h>`。

事件：

| 事件 ID | 时机 | payload |
|---|---|---|
| `genshin:game_ready` | 第一帧进入 `GameManager.Update` 钩子，`spindle_client` 调用之后、原 Update 之前 | `SpindleGenshinFrameEvent`（`frame_index=0`） |
| `genshin:frame_end` | 原 `GameManager.Update` 返回之后 | `SpindleGenshinFrameEvent`（`frame_index` 从 1 递增） |

`SpindleGenshinFrameEvent` 包含 `struct_size`、`abi_version`、`frame_index`、`timestamp_ns`。

事件顺序（第一帧）：`spindle_client` → `genshin:game_ready` → 原 Update → `genshin:frame_end`。后续帧：原 Update → `genshin:frame_end`。

`context->adapter_api` 指向 `SpindleGenshinApi`：

~~~cpp
const SpindleGenshinApi* genshin = spindle_genshin_api(context);
if (genshin != nullptr) {
    genshin->set_target_frame_rate(120);
    int32_t current = 0;
    genshin->get_target_frame_rate(&current);
}
~~~

它直接调用映射中的原生 `UnityEngine.Application` 访问器（由 `core.json` 的特征扫描定位），不经过 IL2CPP wrapper。

## 5. 随包 Mod

- [fps_unlock.cpp](../src/Spindle.Runtime/mods/fps_unlock/fps_unlock.cpp)：同一 Mod 内处理目标帧率、视野角度与大招动画开关。hook `Application.set_targetFrameRate`、原神内部 FPS setter 与 `QualitySettings.set_vSyncCount`，把目标帧率强制为配置值并关闭 VSync；追加 hook `miHoYoCamera.CameraStateMgr::FlushStateData(CameraStateData)`，在 Unity 应用相机前把 `CameraStateData.fov`（+0x00，double，垂直视角/度）覆写为配置值（20–120，默认 45）；追加 hook `HHIKNMLNICD::CHEEDMDFIIA(AIHHBHKMLCC)`（`EventCamera.HandleEvent`），当 `disable_burst_anim=1` 时直接返回 `true` 跳过 EventCamera 特写镜头事件，为 `0` 时调用原函数；`fov_limit_check` 缺省 `1`，当原生 FOV ≤ 30°（瞄准/特殊视角）时跳过 FOV 覆写。每 2 秒输出实际帧率、目标值、FOV、`disable_burst_anim`、`burst_skips` 与 setter 调用统计。订阅 `spindle:config_changed`，在下一帧读取 `fps_unlock.txt` 并热重载 `target`、`fov` 与 `disable_burst_anim`（只改后两者也会触发并立即生效）；[spindle.ui.json](../src/Spindle.Runtime/mods/fps_unlock/spindle.ui.json) 暴露目标帧率 30–360、视野角度 20–120° 两个滑杆、「广角特殊视角修复」（默认开启）与「取消大招动画」开关（默认关闭）。
- [team_switch_skip.cpp](../src/Spindle.Runtime/mods/team_switch_skip/team_switch_skip.cpp)：hook 读条协程 `DBAMOOKHKNE.MoveNext()`，把状态机外层记录的已过时间推进到总时长，跳过“正在读取队伍信息…”读条；演示单 Hook 加结构体偏移的用法（偏移只对 7.3.0 布局有效）。
- [freecam.cpp](../src/Spindle.Runtime/mods/freecam/freecam.cpp)：类 MC 自由相机。hook `HHIKNMLNICD::IBJPNNMGNEE(System.Single)` 做每帧输入/开关计时，hook `miHoYoCamera.CameraStateMgr::FlushStateData(CameraStateData)` 在 Unity 应用前替换 `CameraStateData.Position (+0x30)` / `Orientation (+0x48)`；默认 **END** 开关，WASD 移动、Space 上升、Shift 下降、Ctrl 加速、鼠标（原始输入）或方向键转向、滚轮调速。激活期间通过窗口子类拦截 `WM_INPUT` 与键鼠消息，角色不会随相机输入移动；退出时恢复游戏相机。
  - 配置文件：`<configDir>\mods\spindle.sample.freecam\freecam.txt`，键为 `toggle`（默认 `END`，支持 `F1`–`F12`、`HOME/END/INSERT/DELETE/PAGEUP/PAGEDOWN/PAUSE/SCROLLLOCK/TAB/CAPSLOCK/BACKSPACE`、单字符或 `0xVV`）、`toggle_mode`（`TOGGLE` 缺省：按一下切换、再按退出；`HOLD`：按住生效、松开退出）、`speed`（默认 8.0）、`boost`（默认 3.0）、`sensitivity`（默认 0.12 度/计数）、`key_look_speed`（默认 90 度/秒）、`capture_input`（默认 1）。`F8` 在游戏内有占用，不建议作为开关。
  - 订阅 `spindle:config_changed`（在 `UpdateFreecamInput` 顶部热重载）和 `spindle:overlay_visibility`：Loader UI 打开时自动退出 Freecam 并把 WndProc 消息转交给 UI；[spindle.ui.json](../src/Spindle.Runtime/mods/freecam/spindle.ui.json) 暴露 6 个可调项，其中 `toggle` 带 `"holdMode": true`，Loader 会维护 `toggle_mode=TOGGLE|HOLD`（Shift + 点击「重新绑定」切换）。
  - CameraStateData 的字段偏移是 7.3.0 布局，游戏更新后必须随 `core.json` 一起重新复核。
- [unlock](../src/Spindle.Runtime/mods/unlock/unlock_main.cpp)（`spindle.unlock` / `unlock.dll` / `unlock.txt`）：把 7.3.0 unlock 扩展功能集统一打包进单个 Mod：`PreventDetectionPopup`、`LowRenderScale`/`RenderScaleValue`、`TouchScreen`、镜头平滑/混合/碰撞/距离/偏移、`DisableDamageText`、`DisableFog`、`DisableCharFade`、`HideGrass*`、`UseSystemCursor`、`EnableCustomTitle`/`CustomTitleText`、`HideQuestBanner`、`HideProfileUID`、`HideProfileBirthday`、`HideMainUI`、`EnableRainbowDamage`/`RainbowDamageMode`/`RainbowFixedColorIdx`、`DisableUnderwaterMask`、`RedirectCraft`/`CraftKey`、`EnableDomainMap`、`ClockSpeedup`、`AutoCook`/`AutoCookKey`、`AutoExpedition`/`AutoExpeditionKey`、5 个 `ResinItem*`、`EnablePaimonFollow`、`EnableAntiCensor`。它不再链接本地 MinHook/汇编，全部 38 个逻辑 hook 经 `hook_attach` / `hook_attach_instruction` / `hook_attach_api` 安装；用 `resolve_symbol` 解析 `core.json` 中的 96 个 Game73 目标（90 个冻结 `unlock.Game73.*` + 6 个规范化 `unlock.genshin.*`，旧 ID 保留为 `aliases`）与 2 个 `unlock.Unity.*` 目标（7.3.0 CN 特征表，经 `targets.json`/`core.json` 扫描）；订阅 `spindle:config_changed` 在 `genshin:frame_end` 热重载 `unlock.txt`。`EnableAntiCensor` 是资产/模型与立绘替换（区域资源索引 + 剧情服装资源），位于 unlock.dll 内，不属于反作弊绕过。

Mod 构建时只需要包含目录：

~~~text
src\Spindle.Runtime\mod-api\include
~~~

不需要也不应链接 `SpindleRuntime.lib`。可参考 [CMakeLists.txt](../src/Spindle.Runtime/CMakeLists.txt) 中 `SpindleSampleFpsUnlock` 的目标定义。

## 6. Loader UI 配置页与热重载

Runtime Core 内置的 Loader 界面（默认 **PAUSE** 开关、**85%** 缩放，`Esc` 关闭；可在「加载器」页调 65–100%）由 `overlay_ui.cpp` 实现：它在第一帧 `GameManager.Update` 之后安装 `IDXGISwapChain::Present/Present1` 钩子并子类化游戏窗口，用 D3D11 在后台缓冲上叠加 GDI+ 绘制的配置面板，同时绘制自己的软件光标。光标按 22 设计像素、与面板共用同一个 `layout.scale`，所以调整界面缩放时指针同步缩放，热点保持在箭头尖端。面板位图缓冲每次重绘前整体清零，缩放尺寸变化后圆角外透明区域不会残留旧尺寸的像素。叠加层不跨帧持有 swapchain/后台缓冲：每帧在 Present 内获取 `GetBuffer(0)` 并创建临时 RTV，绘制完在调用原始 Present 前释放；关闭界面时释放全部 D3D 缓存；Present 钩子单入口串行，NVIDIA Smooth Motion（`NvPresent64.dll`）的额外/跨线程 Present 直接透传。这样窗口/全屏切换（`ResizeBuffers`）不会被叠加层的 RTV 引用卡住，也不会与 NvPresent64 的后台缓冲轮换冲突。界面本身不依赖游戏 UI 与 IL2CPP；「加载器」页额外内置「隐藏游戏 UID」开关（`loader_ui.txt` 的 `hide_uid=`，默认 `0`），通过 `core/uid_hide.cpp` hook `UnityEngine.UI.Text::OnPopulateMesh` / `OnDisable` 清除右下角 HUD UID 文本网格，不改 UID 数值与布局，日志中的 UID 数字会脱敏为 `*`；同时提供「界面语言」循环切换项（`loader_ui.txt` 的 `language=`，支持 `auto`、`zh-CN`、`zh-TW`、`en-US`、`ja-JP`、`ko-KR`、`fr-FR`、`de-DE`、`es-ES`、`ru-RU`，默认 `auto` 跟随系统，切换后即时重排并同步桌面启动器偏好）。

2026-12-27 起界面采用暗黑低侵入视觉：主面板 `#0E0C0E`、字段/卡片 `#141114`、深青 `#006466` 激活态与滑杆填充、1px 发丝描边、16px 面板圆角、45° 菱形识别点；Poppins Regular/Medium/SemiBold/Bold 以 RCDATA 内嵌进 Runtime（`assets/fonts/fonts.rc`，OFL 见 `assets/fonts/OFL.txt`），中文/日文/韩文及西里尔/拉丁字符按当前界面语言自动选择系统字体（`overlay_i18n.cpp` 的 `ChooseUiFontFamily`，简体中文优先 HarmonyOS Sans SC、回退 Microsoft YaHei UI）；Spindle 图标/字标按 Brand Kit SVG 坐标矢量绘制。面板纹理在 sRGB 交换链（原神实测 `DXGI_FORMAT_R8G8B8A8_UNORM_SRGB`）下改用 `B8G8R8A8_UNORM_SRGB`，保证颜色 token 不被二次编码。交互侧：`genshin:game_ready` 后顶部显示 5.2 秒 Bind Indicator；Ctrl + Home 强制兜底呼出；数值读数/文本框支持点击直输（Enter 保存 / Esc 取消 / Tab 提交并翻页 / 右键清空，数值提交不强制吸附滑杆 step）；`scroll: true` 的长页可用鼠标滚轮浏览；Tab / Shift + Tab 正反向切页；按键字段右键恢复默认，`holdMode` 字段 Shift + 点击切换 Toggle/Hold。

### 6.1 `spindle.ui.json`

Mod 可在 `spindle.mod.json` 同目录放一个可选的 `spindle.ui.json`；构建时它会被复制到 `dist\mods\<目录>\`。没有该文件的 Mod 不会出现在界面中。

`schemaVersion: 1` 支持可选的顶层 `"i18n"` 对象（完全向后兼容，未提供时仍直接显示顶层 `title`、`description` 与 `fields[].label` / `fields[].hint` 作为基准文案）。查找顺序为：精确语言码（如 `fr-FR`）→ 语言前缀（非中文，如 `fr`）→ `en-US`（非中文回退）→ 基准 `zh-CN` 文案：

~~~json
"i18n": {
  "en-US": {
    "title": "FPS · FOV · Burst",
    "description": "Adjust target frame rate, FOV, and burst camera.",
    "fields": {
      "target": { "label": "Target FPS", "hint": "Game frame rate limit · 30–360 FPS" }
    }
  }
}
~~~

~~~json
{
  "schemaVersion": 1,
  "order": 10,
  "title": "帧率 · 视野 · 大招",
  "description": "调整目标帧率、视野角度（FOV）与大招动画镜头，写入 fps_unlock.txt 并热重载。",
  "configFile": "fps_unlock.txt",
  "fields": [
    {
      "key": "target",
      "label": "目标帧率",
      "type": "int",
      "min": 30,
      "max": 360,
      "step": 1,
      "default": 120,
      "unit": "FPS",
      "hint": "游戏帧率上限 · 30–360 FPS"
    },
    {
      "key": "fov",
      "label": "视野角度",
      "type": "float",
      "min": 20,
      "max": 120,
      "step": 1,
      "default": 45,
      "unit": "°",
      "hint": "垂直视野角度（FOV）· 20–120° · 默认 45°"
    },
    {
      "key": "fov_limit_check",
      "label": "广角特殊视角修复",
      "type": "bool",
      "default": true,
      "hint": "瞄准/特殊镜头 FOV ≤ 30° 时不套用自定义 FOV"
    },
    {
      "key": "disable_burst_anim",
      "label": "取消大招动画",
      "type": "bool",
      "default": false,
      "hint": "跳过五星角色霸屏动画的 EventCamera 特写镜头 · 也会跳过部分剧情/首领强制镜头"
    }
  ]
}
~~~

| 字段 | 说明 |
|---|---|
| `schemaVersion` | 固定 1 |
| `order` | 页签排序，越小越靠前（内置「加载器」页固定最后） |
| `title` / `description` | 页签标题与页头说明 |
| `configFile` | Mod 配置目录下的文件名，只能包含字母、数字、`_`、`-`、`.`，不允许路径与 `..` |
| `fields` | 默认最多 6 个控件；声明 `"scroll": true` 时可超过 6 个（如 `unlock` 的 46 项），内容区支持鼠标滚轮上下滚动 |

字段对象：`key`（配置键）、`label`、`type`、`unit`、`hint`、`default`，数值类型的 `min` / `max` / `step`，`key` 类型可选的 `holdMode`（布尔，默认 false）；`string` 类型的 `default` 是字符串。

| `type` | 控件 | 说明 |
|---|---|---|
| `int` | 滑杆 + 数值读数（直输） | 30–360 等整数范围，`step` 为正整数；拖动/滚轮按 step，点击读数直输可提交范围内任意整数 |
| `float` | 滑杆 + 数值读数（直输） | `min < max`，`step > 0`；拖动/滚轮按 step，点击读数直输可提交范围内任意值（保留 3 位小数） |
| `bool` | 开关 | 配置文件写 `1` / `0` |
| `key` | 键值 + 重新绑定 | 点击「重新绑定」后按新键，写入合法键名；`Esc` 取消；右键「重新绑定」恢复 `default`；`"holdMode": true` 时额外显示 Toggle/Hold 胶囊并维护 `<key>_mode` |
| `string` | 文本框（点击编辑） | 点击文本框直接编辑，`Enter` 保存、`Esc` 取消、`Backspace` 按 UTF-8 码点退格、右键清空（恢复 `default`）；最长 120 字节；配置值原样写回 |

`key` 字段接受 `F1`–`F12`、`PAUSE`、`SCROLLLOCK`、`INSERT`、`DELETE`、`HOME`、`END`、`PAGEUP`、`PAGEDOWN`、`TAB`、`CAPSLOCK`、`BACKSPACE`、单字符 `A-Z` / `0-9` 或 `0xVV`；修饰键会被拒绝。声明 `"holdMode": true` 的 key 字段还会在该页配置文件中读写 `<key>_mode=TOGGLE|HOLD`（Shift + 点击「重新绑定」切换；Hold 模式键帽底部绘制下划线），Mod 需自行读取该键实现 Hold 语义（`freecam` 的 `toggle_mode` 已实现）。Loader 自己的开关、缩放与 UID 隐藏保存在 `<configDir>\loader_ui.txt`：`toggle=` 缺省 `PAUSE`，`scale=` 取 65–100（百分比，缺省 `85`；也兼容 `0.65`–`1.00` 的小数写法），`hide_uid=` 取 `1` / `0`（缺省 `0`，关闭）。游戏中 **F8 会拉起星之归还页面**，不要绑定 F8。

### 6.2 写入与热重载事件

1. 拖动滑杆后松手、提交数值直输、切换开关、切换 Toggle/Hold、恢复默认键或完成按键绑定，Loader 会立即把该页全部字段（以及适用的 `<key>_mode`）写回 `<configDir>\mods\<mod id>\<configFile>`（原子替换；保留未知键与注释）。
2. 随后触发 `spindle:config_changed` 事件，payload 为 `SpindleConfigChangedEvent`：

~~~cpp
#define SPINDLE_EVENT_CONFIG_CHANGED "spindle:config_changed"
#define SPINDLE_EVENT_OVERLAY_VISIBILITY "spindle:overlay_visibility"
#define SPINDLE_EVENT_TOAST "spindle:toast"

typedef struct SpindleConfigChangedEvent {
    uint32_t struct_size;
    uint32_t abi_version;   // SPINDLE_EVENT_ABI_VERSION = 1
    const char* mod_id;     // 目标 Mod id
    const char* config_file;
    const char* key;        // 发生变化的键
} SpindleConfigChangedEvent;

typedef struct SpindleOverlayVisibilityEvent {
    uint32_t struct_size;
    uint32_t abi_version;
    int32_t visible;        // 1 打开，0 关闭
} SpindleOverlayVisibilityEvent;
~~~

3. 事件在 Present 线程同步派发。Mod 回调里只应记录“待重载”标志，在游戏线程（例如 `genshin:frame_end` 回调或每帧 Hook）读取配置并应用，参考 `fps_unlock` 与 `freecam`：

~~~cpp
void SPINDLE_CALL OnConfigChanged(const SpindleModContext*, const char*,
                                  const void* payload, size_t size, void*) {
    if (payload == nullptr || size < sizeof(SpindleConfigChangedEvent)) return;
    const auto* event = static_cast<const SpindleConfigChangedEvent*>(payload);
    if (event->struct_size < sizeof(SpindleConfigChangedEvent)) return;
    if (event->mod_id != nullptr && g_context != nullptr && strcmp(event->mod_id, g_context->id) == 0) {
        g_reload_pending.store(true, std::memory_order_relaxed);
    }
}

// spindle_main 中：
SpindleSubscription sub = 0;
context->api->event_subscribe(context, SPINDLE_EVENT_CONFIG_CHANGED, &OnConfigChanged, nullptr, 0, &sub);
~~~

4. 界面打开/关闭时还会触发 `spindle:overlay_visibility`。Freecam 收到 `visible=1` 后会退出自由相机、恢复游戏相机，并在自己的 WndProc 中把键鼠消息转交给 Loader；因此界面打开期间不会继续移动相机或让角色响应输入。其他会子类化 WndProc 的 Mod 应同样监听该事件，避免与 Loader 争抢输入。

5. Mod 需要通过游戏内热键切换功能时，可调用 `event_emit(context, SPINDLE_EVENT_TOAST, &event, sizeof(event))` 显示与 Loader 开关一致的右下角 Toast（面板关闭时也由 Present 隐式路径渲染）。连续多条会向上展开为最多 4 张卡片的堆栈，逐条按各自计时滑出；相同 `title + severity` 会刷新原卡片、增加 `×N` 计数并移到最底部。payload 为：

~~~cpp
typedef struct SpindleToastEvent {
    uint32_t struct_size;
    uint32_t abi_version;   // SPINDLE_EVENT_ABI_VERSION = 1
    const char* title;      // UTF-8，粗体标题
    const char* message;    // UTF-8，副标题（通常为页面名 / 功能分组）
    const char* keycap;     // UTF-8，例如 "ON" / "OFF" / "HOLD"
    int32_t severity;       // SpindleToastSeverity: 0 信息、1 警告、2 错误
    int32_t duration_ms;    // 0 使用默认 2600 ms，范围 500–10000
} SpindleToastEvent;
~~~

例如 `freecam` 在 END 热键启停时发送「自由相机 / 相机 · 自由视角 / ON|OFF」，`unlock` 在 F7 切换镜头偏移时发送「镜头偏移 / 解锁 · 镜头 / ON|OFF」。

Loader 界面打开期间会吞掉游戏的键鼠消息（`WM_INPUT`、`WM_KEY*`、`WM_MOUSE*`、`WM_SETCURSOR` 等）；关闭后 WndProc 链恢复，游戏与 Freecam 不受影响。

### 6.3 默认配置内嵌与初始化

- 构建期由 [CMakeLists.txt](../src/Spindle.Runtime/CMakeLists.txt) 的 `spindle_embed_default_config` 把 [tools/release-template/config](../tools/release-template/config) 中的 `loader_ui.txt`、`fps_unlock.txt`、`freecam.txt`、`unlock.txt` 以 **RCDATA 资源 ID 200** 编译进 `SpindleRuntime.dll` 与对应的 `fps_unlock.dll` / `freecam.dll` / `unlock.dll`；配置模板仍是唯一的发布默认值来源，修改模板会触发 CMake 重新配置与资源重编。
- 运行时入口使用 [common/default_config.hpp](../src/Spindle.Runtime/common/default_config.hpp) 的 `spindle::defaults::EnsureConfigFileFromResource`：在 `spindle_main`（Runtime 为初始化阶段）先检查 `<configDir>\<configFile>`，仅当文件不存在（或父目录不存在）时创建目录并以 `CREATE_NEW` 写入内嵌模板；已有文件（包括空文件/用户注释）逐字节保留。成功创建记录 `created default config <file>` INFO，失败记录 WARN 并带 Win32 错误码。
- 随包第一方 Mod 新增/修改配置页时，要同步：`spindle.ui.json` 默认值、`tools/release-template/config/**` 模板、CMake 的 `spindle_embed_default_config` 调用、`spindle_main` 中的 `EnsureDefaultConfig` 调用、[tests/ui-schema.test.mjs](../tests/ui-schema.test.mjs) 的模板/默认值一致性检查和 `tests/smoke.ps1` 内嵌配置初始化回归。
- Launcher 与 `Start-Spindle.ps1 -CheckOnly` 不再把 `config\**` 列为必需文件，这样删除整个 `config\` 后仍可启动，并由 Runtime/Mod 立即生成完整默认配置。
- 2026-12-27 17:59–18:02 真机验证：删除 `dist\config` 后经 `launch-genshin.ps1` 与 `SpindleLauncher.exe` 两次注入均自动生成 4 份配置且与模板逐字节一致；已有配置附加哨兵注释后重启，4 份文件字节、mtime 与哨兵均保持不变，且无 `created default config` 日志；三次会话日志均 0 WARN / 0 ERROR / 0 FAILED，详见 [RUNBOOK.md](RUNBOOK.md) 的 Loader UI 真机记录。

## 7. 本地模组二进制目录（D:\Spindle-Mods）

`D:\Spindle-Mods` 是仓库外的本地存放区，**只保存可直接部署的 Mod 二进制包、第三方 Mod 转换/清单/索引生成脚本，以及根目录启动器索引**，不承担源码开发或构建：

```text
D:\Spindle-Mods\
├─ index.json             # 启动器拉取的模组索引（generate-mod-index.ps1 生成，不手改）
├─ mods\<mod_id>\         # 可部署二进制包：DLL、spindle.mod.json、可选 UI/资源/许可证
├─ scripts\*.ps1          # 第三方 Mod 转换/清单/索引脚本（fetch-fsr-bridge.ps1、generate-mod-manifests.ps1、generate-mod-index.ps1）
└─ README.md              # 目录规则、索引格式与当前二进制清单
```

- 第一方 Mod 源码只放在主仓库 `src\Spindle.Runtime\mods\`，由主仓库 CMake 构建到 `D:\Spindle\dist\mods\`，再复制到 `D:\Spindle-Mods\mods\` 作为可部署副本。不要在 `D:\Spindle-Mods` 中保存 `.c/.cpp/.h`、`CMakeLists.txt`、SDK 头、`build/` 或 `dist/`。
- 第三方 Mod 的宿主源码放在主仓库对应工具目录；例如 FSR Bridge 宿主源码在 `tools\fsr-bridge-host`，构建产物为 `dist\mods\fsr_bridge\fsr_bridge.dll`。`D:\Spindle-Mods\scripts\fetch-fsr-bridge.ps1` 负责拉取上游 Release、校验哈希、提取 Bridge/AMD FFX，并与宿主 DLL、`spindle.ui.json` 拼装到 `D:\Spindle-Mods\mods\fsr_bridge`。
- 转换脚本默认从同级主仓库 `..\Spindle` 构建宿主；可用 `-SpindleRoot` 指定主仓库，或用 `-HostDll` 直接提供已构建的宿主 DLL。下载缓存写到主仓库已忽略的 `build\fsr-bridge-cache`，不写进 `D:\Spindle-Mods`。传 `-InstallDist` 时脚本会把完整包复制到 `<SpindleRoot>\dist\mods\fsr_bridge`，供本机注入测试直接使用。
- FSR Bridge 的 `spindle.ui.json` 位于 `tools\fsr-bridge-host\spindle.ui.json`，定义 Loader UI「FSR Bridge」页；宿主构建与转换脚本都会复制该文件。该页写入 `fsr_bridge.txt`，更改在下次游戏启动时应用。
- `scripts\generate-mod-manifests.ps1` 为 `mods\<mod_id>\` 中的二进制包生成或校验 `spindle.mod.json`：默认保留已有清单元数据，缺失时读取主仓库对应源清单或按目录名/DLL 生成默认清单；`-Check` 只校验不写文件，`-ModDir` 配合 `-Id` / `-Version` / `-Entry` / `-Dependency` 可为新二进制目录写入自定义元数据。
- `scripts\generate-mod-index.ps1` 扫描 `mods\` 并生成根目录 `index.json`：包含每个 Mod 的 `id`/`version`/`title`/`description`/`directory`/`entry`/`dependencies`/`manifest`/`ui`，以及包内全部文件的相对路径、大小与 SHA-256；路径相对仓库根目录、POSIX 分隔符，启动器拉取索引后按目录拼接即可下载并校验。`-Check` 逐字节校验索引是否与当前包一致；内容未变时保留 `generatedAt`。
- 运行时配置（如 `config\mods\fsr_bridge\fsr_bridge.txt` 与 `Dx11FsrBridge.ini`）由 Mod/宿主在首次启动时创建，不随二进制目录预置。

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File D:\Spindle\tools\fsr-bridge-host\build.ps1
powershell.exe -NoProfile -ExecutionPolicy Bypass -File D:\Spindle-Mods\scripts\fetch-fsr-bridge.ps1
```

修改主仓库 Mod 源码后，同步 `dist\mods\` 中对应二进制到 `D:\Spindle-Mods\mods\`；新增模组时按同样的 `mods\<id>\` 结构追加，在缺少清单时运行 `scripts\generate-mod-manifests.ps1`，随后运行 `scripts\generate-mod-index.ps1` 更新 `index.json`（或分别用 `-Check` 校验）。仓库卫生检查不覆盖仓库外目录，按此规则人工核对。
