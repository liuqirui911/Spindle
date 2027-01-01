# Spindle 架构与层级

## 1. 产品与模块定位

- 产品：**Spindle Launcher**（Spindle 启动器）。
- 游戏内模块：**Spindle Runtime**，副标题 **Native Mod Loader**。
- 本次合并对象：Spindle Runtime、Spindle Injector、Spindle Adapter for Genshin、Spindle Mod API。
- 合并结果：四者不再是并列的顶层模块，而是统一挂在 **Spindle Runtime** 之下，作为一个模块的四个子组件。启动器只面对 Spindle Runtime 模块。

## 2. 合并后的层级

~~~text
Spindle（产品/仓库）
├─ Spindle Launcher                   SpindleLauncher.exe（原生 Win32/GDI+ 注入窗口）
└─ Spindle Runtime                   （模块：Native Mod Loader）
   ├─ Runtime Core                   SpindleRuntime.dll
   │  ├─ 游戏进程内的加载、mapping、hook、事件、mod 生命周期
   │  └─ Loader UI：D3D11 Present + GDI+ 暗黑风游戏内配置界面（默认 PAUSE，Ctrl+Home 兜底，内嵌 Poppins，内置 UID 隐藏）
   ├─ Injector                       SpindleInjector.exe
   │  └─ 游戏进程外的提权与启动注入桥
   ├─ Adapter: Genshin               SpindleAdapter.Genshin.dll（adapter id = genshin）
   │  └─ 原神 7.3.0 的特征映射、内置帧钩子、genshin:* 事件
   └─ Mod API                        spindle/spindle.h（ABI 头文件）
      └─ mod 编译期接口；运行时由 Runtime Core 填表
~~~

## 3. 子组件表

| 子组件 | 正式名称 | 产物 | 源码位置 | 运行位置 |
|---|---|---|---|---|
| Runtime Core | Spindle Runtime（DLL） | SpindleRuntime.dll | src/Spindle.Runtime/core | 游戏进程内 |
| Loader UI | Runtime Core 内置叠加界面 | 编入 SpindleRuntime.dll（字体资源 `assets/fonts/fonts.rc`） | src/Spindle.Runtime/core/overlay_ui.cpp/.hpp、assets/fonts/ | 游戏进程内，首帧后安装 `IDXGISwapChain::Present/Present1` 钩子与窗口子类 |
| Launcher UI | Spindle Launcher（注入窗口） | SpindleLauncher.exe | src/Spindle.Runtime/launcher | 桌面进程；仅负责找游戏、写请求、隐藏启动 Injector、显示请求/进度/结果 |
| Injector | Spindle Injector | SpindleInjector.exe | src/Spindle.Runtime/injector | 游戏进程外，按需提权 |
| Adapter | Spindle Adapter for Genshin | SpindleAdapter.Genshin.dll | src/Spindle.Runtime/adapters/genshin | 游戏进程内，由 Runtime Core 加载 |
| Mod API | Spindle Mod API | 头文件，无二进制 | src/Spindle.Runtime/mod-api | 编译期 |

adapter id 固定为 genshin，mod 清单里用 "genshin": "7.3.*" 表示依赖该适配器。

## 4. 保持 3 个二进制 + 1 组头文件的原因

这四个子组件共享同一个模块名和版本线，但运行边界不同：

| 产物 | 保留独立形态的原因 |
|---|---|
| SpindleRuntime.dll | 必须位于游戏进程地址空间内，才能做 mapping 解析、hook 和 mod 生命周期管理 |
| SpindleInjector.exe | 位于游戏进程外，负责 UAC 提权、CreateProcess(CREATE_SUSPENDED)、远程加载 Runtime 并回传结果 |
| SpindleLauncher.exe | 桌面侧 GUI 前端，无 WebView/无控制台：Win32 无边框分层窗口 + GDI+ 自绘，与 Injector 仅通过 `launch.request.json`、可选 `launch.progress.json`、`launch.result.json` 和退出码交互 |
| SpindleAdapter.Genshin.dll | 与游戏版本绑定，由 Runtime Core 按 game_id 动态加载；新增游戏只需要增加 adapter DLL |
| Mod API 头文件 | 是编译期 ABI 契约，不是可执行文件；mod 只 include 头文件，运行时接收 Runtime Core 传入的函数表 |

进程内代码与进程外 helper 共享模块版本号和发布包，但不共享地址空间；把它们塞进一个二进制会破坏提权边界和加载时序。

## 5. 依赖方向

~~~text
Spindle Launcher (SpindleLauncher.exe)
   │ 写 launch.request.json，隐藏启动 Injector，读取 progress/result
   ▼
Spindle Injector
   │ LoadLibraryW("SpindleRuntime.dll")
   │ GetProcAddress("SpindleRuntimeInitialize")
   ▼
Spindle Runtime Core ────────────────▶ Spindle Adapter.Genshin.dll
   │                                      （adapter id = genshin）
   │ 把函数表放进 SpindleModContext
   ▼
Spindle Mod API（spindle/spindle.h）
   ▲
   │ include 头文件
mods
~~~

固定方向：

- Launcher 到 Injector：只交换启动请求、可选进度文件和结果，不加载 Runtime Core，不接触 hook 与 mapping。
- Injector 到 Runtime Core：只通过导出函数 SpindleRuntimeInitialize 和 SpindleRuntimeShutdown 交互；不静态链接 Runtime Core，不引用内部符号。
- Runtime Core 到 Adapter：按 game_id 加载对应 adapter DLL，调用 SpindleAdapterGetInfo / SpindleAdapterInitialize，校验 adapter ABI 和 game_version。
- Mod 到 Mod API：mod 只在编译期 include 头文件，通过 SpindleModContext::api 使用函数表；不链接 Runtime 的 import library。
- Adapter 到 Runtime：通过 Runtime 传入的 SpindleAdapterHost 使用宿主服务；不包含 Injector 或 Launcher 的头文件。
- 依赖关系保持单向，不出现反向依赖。

## 6. ABI 和版本

| 常量 | 值 | 对应边界 |
|---|---|---|
| 项目版本 | 0.1.0 | M0 骨架 |
| SPINDLE_RUNTIME_ABI_VERSION | 1 | Injector → Runtime Core 入口点 |
| SPINDLE_ADAPTER_ABI_VERSION | 1 | Runtime Core ↔ Adapter |
| SPINDLE_MOD_ABI_VERSION | 1 | Runtime Core → Mod |

通用规则：

- 全部使用 C ABI，x64 Windows 调用约定。
- 每个跨 DLL 结构体的第一个字段是 struct_size，第二个字段是 abi_version（或由入口参数单独传入）。
- 结构体只允许追加字段，已发布字段的顺序和含义保持不变。
- 跨 DLL 边界不使用 C++ STL 类型，不抛出 C++ 异常。
- SpindleModContext::adapter_api 目前是不透明指针；genshin 专用 API 后续放到独立头文件 spindle/genshin.h，由适配器负责填充。

## 7. 目标态启动顺序

1. Launcher（`SpindleLauncher.exe`）弹出无边框注入小窗，定位 `YuanShen.exe` 或 `GenshinImpact.exe` 并写入 launch.request.json，以 `CREATE_NO_WINDOW` 启动 SpindleInjector.exe；Injector 通过可选 `--progress <path>` 原子写出阶段进度，成功后 Launcher 显示 Ready 并淡出，失败时停留提供 Retry。
2. Injector 提权并创建挂起游戏进程。
3. Injector 在远程线程中 LoadLibraryW("SpindleRuntime.dll")，再调用 SpindleRuntimeInitialize。
4. Runtime Core 按主模块名选择映射命名空间（`YuanShen.exe` → `mappings/genshin`，`GenshinImpact.exe` → `mappings/genshin-os`）后加载映射：先加载 `core.json`（schemaVersion 2），解析 PE 可执行节，按 `scan.pattern` 唯一匹配并解析全部目标地址，再对带 prologue 的目标逐字节校验；精确版本文件缺失或校验失败时，按数字版本从新到旧回退同级映射目录并记录 `[WARN] mapping fallback`。若存在 `spindle.map`，则 mmap 并校验双通道校验和、gameId/gameVersion、模块名与 PE 身份，作为 `resolve_symbol` 的全量符号表；精确 map 失败时按“已加载 core 版本 → 请求版本 → 最新版本”回退并记录 `[WARN] spindle.map fallback`。随后按 game_id 加载 adapters/genshin/SpindleAdapter.Genshin.dll，校验 info 与 game_version，调用 SpindleAdapterInitialize。
5. Runtime Core 扫描 mods、解析依赖、加载 mod DLL、调用 mod 入口点，并建立 mod API 函数表。初始化时 Runtime 先根据编译进 `SpindleRuntime.dll` 的 RCDATA 200 模板，在 `config\loader_ui.txt` 缺失时创建默认配置；`fps_unlock` / `freecam` / `unlock` 的 `spindle_main` 也各自从本 DLL 的 RCDATA 200 模板补齐缺失的 `fps_unlock.txt` / `freecam.txt` / `unlock.txt`（目录缺失一并创建，已有文件不覆盖）。版本约束不满足只记 WARN 并继续加载；版本不匹配的 Mod 调用 `hook_attach` 时被拒绝（17），若发生在 `spindle_main` 则终止初始化。缺失 Mod 依赖、重复 ID、循环依赖等结构性错误仍会失败。Hook 引擎边界：`SpindleRuntime` 内部静态链接 MinHook 作为唯一物理 Hook 引擎，允许直接使用；随包第一方 Mod 与 Adapter 只链接 `spindle_mod_api`，经 Mod API 安装 Hook。第三方 Mod 可自带 MinHook，但不经过 Runtime 的映射/prologue 校验、冲突检测与统一生命周期管理。
6. SpindleRuntimeInitialize 返回成功；Injector 写结果并 ResumeThread。
7. 第一帧 GameManager.Update 由 genshin adapter 内置钩子接管，触发 mod 的 client 入口和 genshin 事件。
8. Runtime Core 初始化 Loader UI（`overlay::Initialize`）：读取并启动 GDI+、加载内嵌 Poppins 字体与中文字体、创建临时 D3D11 设备取得 Present/Present1 虚表，用 MinHook 安装钩子，并子类化游戏窗口；同一初始化流程调用 `uid_hide::Initialize`，为 `UnityEngine.UI.Text::OnPopulateMesh` / `OnDisable` 安装 MinHook 并读取 `loader_ui.txt` 的 `hide_uid`。此后每一帧在 Present 前按需绘制界面，默认 **PAUSE** 打开/关闭（Ctrl + Home 兜底强制打开），`Esc` 关闭；`genshin:frame_end` 调用 `overlay::OnGameFrame()` 应用 UID 隐藏，`genshin:game_ready` 调用 `overlay::OnGameReady()` 触发 5.2 秒 Bind Indicator。

当前实现已完成第 1–8 步：Injector 注入、Runtime 初始化（含 schemaVersion 2 特征扫描映射与 `spindle.map` 全量符号索引）、Genshin Adapter 的 `GameManager.Update` 钩子、Mod 拓扑加载、事件分发、Mod API 与内置 Loader UI 均已接通；四个随包 Mod（`fps_unlock`、`team_switch_skip`、`freecam`、`unlock`）与 Loader UI 已在原神 7.3.0 上跑通，`spindle.map` 含 1,316,303 条方法记录并通过 runtime 集成测试。Spindle Launcher 初版 `SpindleLauncher.exe` 已实现原生注入小窗（无 WebView、无控制台黑框）：自动寻找游戏/文件选择框、包完整性检查、请求生成、8 阶段进度显示、成功淡出、错误提示与 Retry；完整启动器（Profiles、在线更新等）留待后续。运行方式见 [RUNBOOK.md](RUNBOOK.md)，Mod 接口与 `spindle.ui.json` 见 [MODDING.md](MODDING.md)，`spindle.map` 见 [SPINDLE_MAP.md](SPINDLE_MAP.md)。

Loader UI 的数据流：

~~~text
spindle.ui.json（Mod 目录） ──读取──▶ Runtime overlay_ui（内存页模型）
      │                                      │ 滑杆/开关/按键变化
      │                                      ├─ 原子写 <configDir>\mods\<modId>\<configFile>
      │                                      └─ event_emit("spindle:config_changed")
      │                                                │ Present 线程同步派发
      ▼                                                ▼
 页面展示（D3D11 后台缓冲 + GDI+）          Mod 记录待重载 ──游戏线程下一帧──▶ 读取配置并应用
打开/关闭 UI ──▶ event_emit("spindle:overlay_visibility") ──▶ Freecam 退出并让出 WndProc
~~~

渲染实现：第一帧在游戏线程用临时 D3D11 设备/交换链读取虚表，MinHook `Present`（索引 8）与 `Present1`（索引 22）；UI 打开时用 GDI+ 把 1120×720 设计空间面板画进预乘 ARGB 位图（每次重绘前清零复用缓冲，保证圆角外透明），再上传为 D3D11 纹理，通过自有着色器与预乘 alpha 混合叠加到交换链后台缓冲；同时保存/恢复完整的 D3D11 管线状态。根据后台缓冲格式选择纹理格式：sRGB 交换链（原神 format=29 = `R8G8B8A8_UNORM_SRGB`）使用 `B8G8R8A8_UNORM_SRGB`，普通 UNORM 使用 `B8G8R8A8_UNORM`，避免 GDI+ 的 sRGB 颜色被二次 gamma 编码；主面板与 Bind Indicator 底色不透明，圆角由路径抗锯齿保证。后台缓冲不跨帧缓存：每个可见帧在 OnBeforePresent 内 `GetBuffer(0)` 建立临时 RTV，画完立即释放，确保原始 Present/ResizeBuffers 运行时没有叠加层持有的后台缓冲引用；界面关闭时释放全部 D3D 缓存。Present 钩子以原子单入口守卫包住 OnBeforePresent 与原始 Present，NVIDIA Smooth Motion（`NvPresent64.dll`）的额外或跨线程 Present 争用时直接透传，不并发绘制同一个后台缓冲。Bind Indicator 在界面隐藏时复用同一纹理/渲染管线绘制到画面顶部居中，到期后释放临时 D3D 缓存。系统光标被游戏隐藏时，界面绘制自己的软件箭头。实测原神每渲染帧会连续调用两次 `Present`（间隔约 0.5–1.0 ms），FPS 统计以 1.5 ms 窗口去重；启用 Smooth Motion 时的额外 Present 由单入口守卫透传。

界面与交互（2026-12-27 重设计）：头栏为矢量 Spindle 图标 + 字标 + LOADER 胶囊、FPS 状态和呼出键提示；侧栏为 MODULES 计数 + 三页签（实色 `#006466` 激活行左右各浮出 6px，45° 菱形标记按页面着色）；内容区由页眉、字段行（`#141114` + 1px 发丝描边）、统计卡与左侧深青竖线说明组成；页脚显示保存/绑键/数值编辑状态与 TAB/ESC 键帽。字体方面，Poppins 四档以 RCDATA 嵌入 `SpindleRuntime.dll`（`assets/fonts/fonts.rc`），中文优先 HarmonyOS Sans SC、回退 Microsoft YaHei UI。交互方面，WndProc 额外路由右键与 `WM_CHAR`：数值读数可点击直输精确值（Enter 提交、Esc 取消、Tab 提交并翻页、失焦提交、右键清空），按键字段可右键恢复默认，`holdMode` 字段 Shift + 点击切换 `<key>_mode=TOGGLE|HOLD`（Freecam 实时生效），Tab/Shift+Tab 正反向切页，Ctrl+Home 兜底打开并提示；因此 `overlay::Host` 之外的 Mod 协议不需要变更，仅新增可选 schema 属性与约定配置键。

内置 UID 隐藏（`core/uid_hide.cpp`）与叠加界面解耦：`OnPopulateMesh` 钩子读取 `Text.m_Text`（+0xE0）并按 `UID: <6–12 位数字>` 形状识别右下角 HUD 文本；登记该 `Text` 后，若开关开启就在原函数返回后调用 `VertexHelper::Clear()` 清空本次网格，从而只隐藏 UID 而不改布局或其它 HUD；`OnDisable` 钩子移除禁用/销毁的文本指针。`loader_ui.txt` 的 `hide_uid` 变化仅写原子标志，下一帧 `genshin:frame_end` 在主线程对已跟踪的 `Text` 调用 `Graphic::SetVerticesDirty()` 触发重建：关闭时正常生成网格、开启时再次清空。日志记录对象名 `TxtUID` 与脱敏后的 `UID: *********`，不写入真实 UID。该功能新增两个 core 目标（`UnityEngine.UI.Text::OnPopulateMesh`、`OnDisable`），辅助调用 `VertexHelper::Clear()` / `Graphic::SetVerticesDirty()` 由 `spindle.map` 解析。

## 8. 文件对应关系

| 子组件 | 文件 |
|---|---|
| 模块说明 | src/Spindle.Runtime/README.md |
| 构建入口 | src/Spindle.Runtime/CMakeLists.txt |
| Runtime Core | src/Spindle.Runtime/core/runtime.cpp、core/overlay_ui.cpp/.hpp、core/uid_hide.cpp/.hpp、core/symbol_map.cpp/.hpp、core/dllmain.cpp、core/include/spindle_runtime.h |
| Loader UI 字体资源 | src/Spindle.Runtime/assets/fonts/（Poppins Regular/Medium/SemiBold/Bold TTF、fonts.rc、OFL.txt） |
| Adapter ABI | src/Spindle.Runtime/core/include/spindle_adapter.h |
| Launcher UI | src/Spindle.Runtime/launcher/main.cpp、launcher_ui.cpp/.hpp |
| Injector | src/Spindle.Runtime/injector/main.cpp |
| Genshin Adapter | src/Spindle.Runtime/adapters/genshin/adapter.cpp |
| Mod API | src/Spindle.Runtime/mod-api/include/spindle/spindle.h（含配置/界面事件）、mod-api/README.md |
| Mod 配置 UI schema | src/Spindle.Runtime/mods/fps_unlock/spindle.ui.json、mods/freecam/spindle.ui.json、mods/unlock/spindle.ui.json（`scroll: true`，支持 string 字段与滚轮浏览） |
| unlock Mod 功能移植 | src/Spindle.Runtime/mods/unlock/（`unlock.dll` / `unlock.txt`，`spindle.unlock`）：7.3.0 unlock 扩展功能集（画面/镜头/HUD/自动化/树脂）统一打包在 unlock Mod；`EnableAntiCensor` 反和谐属于模型/立绘资源替换，也放在 unlock.dll 内，不放进 SpindleRuntime 核心；unlock 的 38 个逻辑 hook 全部通过 Spindle API 安装（含 3 个指令上下文 hook 与 1 个 API hook），无本地 MinHook/汇编链接；映射含 96 个 Game73 TargetRef（90 个冻结 `unlock.Game73.*` + 6 个规范化 `unlock.genshin.*`）与 2 个 `unlock.Unity.*` 目标；字段值优先从 14 个映射锚点指令解码，剩余结构化偏移见 [UNLOCK_PORT.md](UNLOCK_PORT.md) §2.6 |

## 9. 原神 7.3.0 开发参考资料（私有，仅本地/私下分发）

面向 Runtime Core、Genshin Adapter 和 mapping 工具的研究资料放在本地私有目录 `research/`。**`research/` 绝不上传 GitHub**（已由 `.gitignore`、`.githooks/pre-commit`、`tests/repo-hygiene.test.mjs` 与打包脚本排除），可本地保存或私下分发；公开仓库的构建、测试、发布不依赖该目录。公开维护入口见 [MAINTAINERS.md](MAINTAINERS.md)。

私有工作区内可用的资料路径（不在 Git 中）：

- `research/genshin-7.3.0/targets.json`：已从当前 exe 字节复核的目标表（当前 131 个目标、92 个带 prologue；其中 96 个 Game73 目标（90 个冻结 `unlock.Game73.*` + 6 个规范化 `unlock.genshin.*`）与 2 个 `unlock.Unity.*` 目标），包含帧入口/帧主体、`Application` 帧率原生访问器与全局、游戏内部 FPS setter 与 VSync、帧间隔状态、队伍页面/读条协程、UI 探测目标、Loader UID 隐藏使用的 `UnityEngine.UI.Text::OnPopulateMesh` / `OnDisable`，以及 Freecam 使用的 `HHIKNMLNICD::IBJPNNMGNEE(System.Single)` 相机更新、`fps_unlock` / Freecam 共用的 `miHoYoCamera.CameraStateMgr::FlushStateData(miHoYoCamera.CameraStateData)` 最终相机数据应用，以及 `fps_unlock` 取消大招动画使用的 `HHIKNMLNICD::CHEEDMDFIIA(AIHHBHKMLCC)` EventCamera 事件处理入口；每个目标附有运行时 `scan.pattern`，RVA 仅作为分析参考。
- `research/genshin-7.3.0/analysis/HOOK_PLAN.md`、`analysis/FRAME_ANALYSIS.md`、`analysis/WORKFLOW_SUMMARY.md`：Hook 点、帧逻辑与阶段 0–8 重建记录。
- `research/genshin-7.3.0/analysis/rebuild_v5/README.md`：v5 metadata 与泛型实例化的最终说明；同目录的 `dump/script.json`、`dump/dump.cs`、`generic_rvas.tsv/json` 是 `spindle.map` 生成输入。

公开仓库只保存由这些分析生成的 `mappings/genshin/7.3.0/`（CN/Bilibili，`YuanShen.exe`）与 `mappings/genshin-os/7.3.0/`（国际服，`GenshinImpact.exe`）的 `core.json`、`spindle.map` 及公开测试/文档；不要把 `targets.json`、dump 或私有分析脚本复制到公开目录。

Adapter 实现时必须遵守：

1. 目标模块是 `YuanShen.exe`（CN/Bilibili）或 `GenshinImpact.exe`（国际服），7.3.0 没有独立 `GameAssembly.dll`。Runtime 不写死模块基址或目标 RVA：启动时解析主模块 PE 头与可执行节，按 `core.json` 的 `scan.pattern` 扫描并解析目标；schemaVersion 2 映射中出现 `rva` 字段会直接报错。
2. `UnityEngine.Application::set_targetFrameRate(System.Int32)` / `get_targetFrameRate()` 在 v5 dump 的条目指向 IL2CPP wrapper 与 thunk；`core.json` 使用原生访问器的特征模式定位。wrapper/thunk 的 RVA 关系只保留在 `targets.json` 和研究文档中。
3. `HOOK_PLAN.md` 表里的 thunk RVA `0x4EBD71` / `0x4D24D1` 是 jmp 操作数位置，实际 jmp 起点是 `0x4EBD70` / `0x4D24D0`；目标表已按实际字节修正。
4. 特征由固定字节与 `??` 通配组成：相对分支/调用立即数、RIP 相对位移与重定位字节使用通配。每个模式必须在可执行节中唯一匹配；解析固定地址后，再对带 prologue 的方法逐字节校验。0 处/多处匹配返回映射错误码 11，prologue 不匹配返回 12，均不安装 hook。
5. 相机目标不得回退到固定 RVA：`HHIKNMLNICD::IBJPNNMGNEE` 负责每帧相机更新前的键鼠输入/开关计时；`CameraStateMgr::FlushStateData` 在 Unity 应用相机前被 `fps_unlock`（覆写 `CameraStateData.fov +0x00`，配置范围 20–120°）与 Freecam（替换 `Position +0x30` 与 `Orientation +0x48`）共同 Hook，Runtime 按 priority / 安装顺序成链执行，Freecam 激活时沿用同一 FOV。`HHIKNMLNICD::CHEEDMDFIIA(AIHHBHKMLCC)` 是 EventCamera timeline event 的处理入口（`fps_unlock` 在 `disable_burst_anim=1` 时返回 `true` 跳过特写镜头，`0` 时转发原函数）；该开关跳过全部 EventCamera 事件，因此也会跳过部分剧情/首领强制镜头。CameraStateData 前缀布局（Fov +0x00、NearClipPlane +0x08、Dutch +0x10、Up +0x18、Position +0x30、Orientation +0x48、大小 0x168）是 7.3.0 结构偏移，游戏更新后需要随映射一起复核。

## 10. Spindle.GameServer（换服领域模块）

换服功能是**独立 Rust 库** `src/Spindle.GameServer/`（crate `spindle-game-server`，MIT），由 Spindle Launcher 的 Tauri 后端引用；它不进入 `Spindle.Runtime`，也不是可安装的 Mod。

### 10.1 为什么不作为 Runtime Mod

- 换服发生在游戏启动前，且必须在游戏进程退出时执行；Runtime Mod 只在游戏进程内运行。
- 需要 HTTP 访问官方 Hyp/Sophon 接口、下载并校验渠道包/分块、修改游戏目录文件、检查进程占用；Runtime 没有网络与安装管理职责。
- 切换失败需要跨文件事务回滚，不能依赖游戏进程内的 Hook 生命周期。
- B 服与官服的 `YuanShen.exe` 完全一致，Runtime 注入不受换服影响；国际服 `GenshinImpact.exe` 使用独立 `mappings/genshin-os`，换服模块只负责把文件切到对应分支，不修改映射选择逻辑。

### 10.2 模块边界

~~~text
Spindle.Launcher (Tauri v2)
   ├─ React views/ServerView.tsx         服务器页：状态、差量预览、确认、进度/取消
   ├─ server_switch.rs                   Tauri 命令、进程检查、任务锁、进度事件、prefs 更新
   └─ spindle-game-server (Rust library) 独立领域库（无 Tauri 依赖）
        ├─ scheme.rs     三套服务器常量与分支映射
        ├─ detect.rs     config.ini / exe / 数据目录检测
        ├─ config.rs     保留 BOM/注释/重复段落的 config.ini 更新
        ├─ net.rs        getGameBranches / getBuild / getGameChannelSDKs / deprecated
        ├─ manifest.rs   Sophon zstd + protobuf 清单解析与缓存
        ├─ plan.rs       清单归一化、MD5 对比、分块复用与下载计划
        ├─ sdk.rs        B 服 sdk_pkg_version 校验、ZIP 安全解包
        ├─ workflow.rs   预览与切换准备（分支/分类/版本/阻塞条件）
        ├─ switch.rs     分块下载、文件重建、SDK 安装、事务应用
        └─ transaction.rs 操作日志、备份、回滚与崩溃恢复
~~~

### 10.3 切换模型

| 源 → 目标 | 行为 |
|---|---|
| 国服官服 ⇄ B 服 | 不改分支文件；安装/移除官方 B 服渠道 SDK（72 个文件、约 81 MiB），写 `channel=14/sub_channel=0/cps=bilibili/plugin_sdk_version=5.0.4` |
| 国服官服 ⇄ 国际服 | 获取两侧同版本 Sophon 清单，按去数据目录前缀后的路径比较；复用 MD5 相同的本地分块，只下载缺失分块，重建 57+ 个差异文件，重命名 exe 与 Data 目录 |
| B 服 ⇄ 国际服 | 先移除 B 服 SDK，再执行 CN 分支 ⇄ 国际服转换；反向则转换后再安装 B 服 SDK |

关键安全约束：

- 所有下载 URL 必须在官方 HTTPS 域名白名单内；manifest、分块和渠道 ZIP 逐项校验大小与 MD5。
- 清单/渠道 ZIP 路径拒绝绝对路径、`..`、盘符与 ADS；渠道 ZIP 不得覆盖 `config.ini`。
- 切换前检查 `YuanShen.exe` / `GenshinImpact.exe` 进程占用；需要游戏已退出。
- 变更前写入 `<gameDir>/.spindle-server-switch/journal.json`；崩溃或失败时下一次预览/切换自动回滚。
- 只修改客户端分支和渠道文件，不迁移账号、角色存档或祈愿记录。

### 10.4 启动与登录联动

- `launcher.rs` 在启动前检测游戏目录的当前服务器：国服官服才应用米游社 ADL 登录快照；B 服交给 `PCGameSDK.dll` 登录，国际服交给 HoYoVerse 登录。
- 切换成功后更新 `LauncherPrefs.game_exe` 为当前分支可执行文件；`discovery::find_game_exe` 也会在保存路径失效时尝试同目录另一个 exe。
- 国际服使用 `mappings/genshin-os/7.3.0`（`GenshinImpact.exe`），国服/B 服使用 `mappings/genshin/7.3.0`（`YuanShen.exe`）。
