# Spindle Runtime 模块

**Spindle Runtime**（副标题 **Native Mod Loader**）是 Spindle 启动器的游戏内模块：

| 子组件 | 产物 | 目录 | 职责 |
|---|---|---|---|
| Runtime Core | SpindleRuntime.dll | core/、assets/fonts/ | adapter/mod 生命周期、映射校验、hook 管理、事件总线、Mod API；内置暗黑风 Loader UI（D3D11 Present + GDI+，`core/overlay_ui.cpp`，内嵌 Poppins 字体资源） |
| Injector | SpindleInjector.exe | injector/ | 挂起启动、远程 LoadLibrary、初始化、成功才恢复；可选 `--progress <json>` 输出 8 阶段进度 |
| Launcher UI | SpindleLauncher.exe | launcher/ | 桌面注入窗口（`WIN32` GUI 子系统，Win32 无边框分层窗口 + GDI+ 自绘，无 WebView/无控制台）：找游戏、检查包、生成请求、隐藏启动 Injector、显示进度/错误/Retry |
| Adapter: Genshin | SpindleAdapter.Genshin.dll | adapters/genshin/ | 原神 7.3.0 映射、GameManager.Update 钩子、genshin 事件/API |
| Mod API | 头文件 | mod-api/ | spindle.h / genshin.h 编译期 ABI |

公共实现依赖：

- `third_party/minhook`：MinHook（BSD 2-Clause），物理 inline hook。
- `common/`：内部 JSON 解析/序列化、UTF-8/UTF-16 路径与文件工具。
- `mappings/genshin/7.3.0/core.json`：运行时核心映射（特征扫描 + prologue 校验）。
- `mappings/genshin/7.3.0/spindle.map`：v5 dump 预生成的全量方法符号索引（1,316,303 条），Runtime 以只读 mmap 加载。

## 构建

~~~powershell
$cmake = 'C:\Program Files (x86)\Microsoft Visual Studio\18\BuildTools\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin\cmake.exe'
& $cmake -S D:\Spindle\src\Spindle.Runtime -B D:\Spindle\build\runtime -A x64
& $cmake --build D:\Spindle\build\runtime --config Release --parallel
~~~

输出：

- `build\runtime\bin\Release\SpindleRuntime.dll`、`SpindleInjector.exe`、`SpindleLauncher.exe`、`SpindleAdapter.Genshin.dll`
- `build\runtime\mods\fps_unlock\Release`、`mods\team_switch_skip\Release`、`mods\freecam\Release`、`mods\unlock\Release`（Mod 目录同时带 `spindle.mod.json` 与可选 `spindle.ui.json`）
- `build\runtime\fixtures`：dummy target、mock adapter、测试 Mod
- `dist`：已整理的可运行发布目录（根目录含 `SpindleLauncher.exe`）
- Runtime Core 额外链接 `d3d11` / `dxgi` / `d3dcompiler` / `gdiplus`，用于 Loader UI；`assets/fonts/fonts.rc` 以 RCDATA 内嵌 Poppins Regular/Medium/SemiBold/Bold（OFL 见同目录 `OFL.txt`），CMake 启用 `RC` 语言；Mod 仍只 include `mod-api/include`

## CMake 目标

| Target | 类型 | 说明 |
|---|---|---|
| spindle_mod_api | INTERFACE | 只导出 mod-api/include |
| spindle_minhook | STATIC | MinHook C 源码 |
| SpindleRuntime | SHARED | SpindleRuntime.dll |
| SpindleAdapterGenshin | SHARED | SpindleAdapter.Genshin.dll |
| SpindleInjector | EXECUTABLE | SpindleInjector.exe（控制台引擎，支持可选 `--progress`） |
| SpindleLauncher | WIN32 EXECUTABLE | SpindleLauncher.exe（GDI+ 无边框注入窗口，链接 gdiplus / comdlg32 / advapi32 / shell32 / ole32 / uuid） |
| SpindleSampleFpsUnlock / SpindleSampleTeamSwitchSkip / SpindleSampleFreecam / SpindleSampleUnlock | SHARED | 随包 Mod，只链接 `spindle_mod_api`，经 Mod API 安装 Hook（不链接 Runtime / MinHook） |
| SpindleAdapterMock / SpindleTestTarget / SpindleTestModBase / SpindleTestModDep / SpindleTestModPassive | 测试夹具 | 自动测试使用（含版本约束告警与被动 Mod 场景） |
| SpindleStage | CUSTOM | 把所有运行产物整理到 `dist` |

## 当前状态

M1–M4 已实现：

- Injector：`--version`、`--request [--progress <json>]`；成功注入 dummy target 与原神 7.3.0；`--progress` 按 8 阶段原子写进度，失败写 `state=failed`；自提升子进程使用 `SW_HIDE`，由 Launcher 启动时使用 `CREATE_NO_WINDOW`，不出现控制台黑框。
- Launcher UI（`SpindleLauncher.exe`）：原生 Win32 + GDI+ 312×137 无边框小窗（2× 快照 848×562 画布含阴影），复刻网页稿的 SPINDLE 图标/字标、状态行、底边悬浮进度条、检查阶段不确定进度、注入阶段渐变进度 + 光晕、完成态青色 Ready、错误态红色进度/Retry、入场 0.38s 缩放淡入与完成 0.38s 淡出；支持自动找游戏（文件选择框居中）、重试、Esc/右上角圆点关闭、`-Fps`/`--game-dir`/位置参数、隐藏 `--ui-preview`/`--ui-snapshot` QA 模式。真机原神 7.3.0 验证通过：自动找到游戏、无黑框注入成功（4 Mod）、已完成游戏占用时错误态停留并可 Retry 重试成功。
- Runtime Core：schemaVersion 2 特征扫描映射（PE 可执行节、`??` 通配、唯一匹配、RIP 解析）、prologue 校验、Adapter 加载、Mod 清单解析与拓扑加载、事件、Hook 链、完整 SpindleApi、日志和结果写入；Mod 版本约束不满足仅记 WARN，不匹配 Mod 的 `hook_attach` 被拒绝，`spindle_main` 中尝试 Hook 会终止初始化。
- Genshin Adapter：`GameManager.Update` 内置钩子、`genshin:game_ready` / `genshin:frame_end`、`SpindleGenshinApi`。
- 随包 Mod：`fps_unlock`（帧率解锁 + 视野角度 FOV 20–120° + 广角特殊视角修复 + 取消大招动画 EventCamera 开关，同一 Mod/同一配置页）、`team_switch_skip`（取消队伍读条）、`freecam`（类 MC 自由相机；默认 END 开关）、`unlock`（7.3.0 扩展功能集：画面/镜头/HUD/自动化/树脂/模型与立绘替换，46 项可滚动配置页）。
- Loader UI（Runtime Core 内置，2026-12-27，08:55 暗黑重设计）：默认 **PAUSE** 开关（游戏本体未占用，界面内可重绑）、**Ctrl + Home** 兜底强制呼出、`Esc` 关闭；D3D11 `Present`/`Present1` 钩子 + GDI+ 面板 + 自有 D3D11 着色器与随界面缩放的软件光标（22 设计像素）；四页（帧率 · 视野 · 大招 / 解锁 · 扩展 / 自由相机 / 加载器）；按 `spindle.ui.json` 生成配置页，修改原子写回 Mod 配置并触发 `spindle:config_changed` 热重载；打开/关闭触发 `spindle:overlay_visibility`（Freecam 自动退出并让出输入）。重设计：`#0E0C0E` 主面板 / `#141114` 字段与卡片、深青 `#006466` 激活态、1px 发丝描边、矢量 Spindle 图标/字标、内嵌 Poppins + HarmonyOS Sans SC，sRGB 交换链自动改用 sRGB 纹理（修复旧版颜色发灰泛白），不透明面板；`genshin:game_ready` 顶部 Bind Indicator；数值点击直输（Enter/Esc/Tab/右键清空）、Tab/Shift+Tab 翻页、按键右键恢复默认、Freecam Toggle/Hold（Shift + 点击重新绑定，`toggle_mode`）；「加载器」页内置「隐藏游戏 UID」开关（`core/uid_hide.cpp`，UID 日志脱敏）；窗口/全屏切换与 NVIDIA Smooth Motion（NvPresent64）环境已实测通过（后台缓冲 RTV 逐帧获取并提前释放、关闭界面清空 D3D 缓存、Present 钩子单入口串行）。
- 当前 7.3.0 核心映射：131 个目标（含 96 个 Game73 目标：90 个冻结 unlock.Game73.* + 6 个规范化 unlock.genshin.*，另加 2 个 unlock.Unity.*），92 个目标带 prologue，其余为指令站点/全局走直接或 RIP 解析（含 `UnityEngine.UI.Text::OnPopulateMesh` / `OnDisable` 供 Loader 内置 UID 隐藏使用，以及 `HHIKNMLNICD::CHEEDMDFIIA(AIHHBHKMLCC)` 供 `fps_unlock` 取消大招动画使用）。

尚未实现：完整 Launcher（M6 的 Profiles、在线更新等）与更多负路径测试。`spindle.map` 的格式与查询方式见 [docs/SPINDLE_MAP.md](../../docs/SPINDLE_MAP.md)，详细运行说明见 [docs/RUNBOOK.md](../../docs/RUNBOOK.md)，Mod 开发见 [docs/MODDING.md](../../docs/MODDING.md)。

## 约束

- Injector 和 Runtime 只通过导出的 `SpindleRuntimeInitialize` / `SpindleRuntimeShutdown` 交互。
- Runtime Core 不编译游戏专用常量；运行时映射只保存特征 pattern，不写死目标 RVA，所有地址由 Runtime 扫描主模块可执行节解析（分析用 RVA 仅留在 `research/`）。Adapter 只引用映射中的符号 ID。
- 跨 DLL 只使用 C ABI，结构体只追加字段；不抛出 C++ 异常跨边界。Loader UI 新增的 `SpindleConfigChangedEvent` / `SpindleOverlayVisibilityEvent` 与事件 ID 为纯追加。
- Mod 通过 `SpindleModContext::api` 使用能力，不链接 `SpindleRuntime.lib`；需要配置页的 Mod 可选提供 `spindle.ui.json`，热重载通过订阅 `spindle:config_changed` 实现。
- 随包默认配置在构建期以 RCDATA 200 内嵌进 `SpindleRuntime.dll` / `fps_unlock.dll` / `freecam.dll` / `unlock.dll`；启动时仅当 `config\` 或对应文件缺失才创建并写入模板，已有配置逐字节保留（详见 [common/default_config.hpp](common/default_config.hpp) 与 [docs/MODDING.md](../../docs/MODDING.md) §6.3）。
- 原神目录只读；注入和 code page 修改全部发生在进程内存，不写游戏文件。
