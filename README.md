# Spindle

Spindle 的最终形态是启动器 **Spindle Launcher**。当前仓库已经落地它唯一的游戏内模块：**Spindle Runtime**（副标题 **Native Mod Loader**），并在本地原神 7.3.0 上跑通注入、帧钩子、Mod 加载、四条随包 Mod 链路（帧率/视野/大招动画、取消队伍读条、Freecam、unlock 扩展功能）、游戏内 Loader 配置界面、多消息 Toast 堆栈以及全量 `spindle.map` 符号索引。

> 维护与更新先读 [docs/MAINTAINERS.md](docs/MAINTAINERS.md)（进度、实现方法、版本升级 SOP、research 私有规则）；Agent 接力先读 [AGENTS.md](AGENTS.md)。`research/` 为私有研究资料，**绝不上传 GitHub**（见 [docs/MAINTAINERS.md](docs/MAINTAINERS.md) §2）。

## 模块层级

~~~text
Spindle Runtime（Native Mod Loader）
├─ Runtime Core       SpindleRuntime.dll
├─ Injector           SpindleInjector.exe
├─ Adapter: Genshin   SpindleAdapter.Genshin.dll (adapter id = genshin)
└─ Mod API            mod-api/include/spindle/spindle.h + genshin.h
~~~

启动器只通过 `launch.request.json` / `launch.result.json` 与 Injector 交互；Runtime Core、Adapter 和 Mod 的依赖方向保持单向。详见 [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)。

## 当前状态

| 能力 | 状态 |
|---|---|
| Injector 挂起启动 + 远程 LoadLibrary + 初始化 + 成功才恢复 | 已完成，dummy target 集成测试通过 |
| Runtime Core adapter/mod 生命周期、依赖拓扑、事件总线、Mod API | 已完成；版本约束不匹配仅 WARN，不匹配 Mod 的直接 Hook 被拒绝/启动阶段终止，2 个带依赖关系的测试 Mod 按拓扑加载 |
| 核心映射 schemaVersion 2：无硬编码 RVA，可执行节特征扫描 | 已完成，131 个目标唯一匹配，92 个 prologue 二次校验（5 个全局走 RIP 解析） |
| Genshin Adapter 7.3.0 映射校验、`GameManager.Update` 帧钩子 | 已完成，真实游戏进程验证通过 |
| `spindle.mod.json` 清单与随包 Mod | 已完成：`fps_unlock`（帧率解锁 + 视野角度 + 取消大招动画 + 广角特殊视角修复）、`team_switch_skip`、`freecam`、`unlock`（7.3 扩展功能集：画面/镜头/HUD/自动化/树脂，含模型与立绘替换） |
| 取消队伍读条 | 已完成：`team_switch_skip` hook `DBAMOOKHKNE.MoveNext()`，实测直接进入队伍配置页 |
| 类 MC Freecam | 已完成：`freecam` hook 相机更新与 `CameraStateMgr.FlushStateData`，默认 END 开关（Loader UI 中 Shift + 点击「重新绑定」可切换 Toggle / Hold，写 `toggle_mode=TOGGLE|HOLD`）、WASD/Space/Shift/Ctrl 移动、原始鼠标/方向键视角、滚轮调速；输入隔离，退出恢复游戏相机；7.3.0 真机实测 |
| 游戏内 Loader UI | 已完成：Runtime Core 内置 D3D11 Present + GDI+ 暗黑风叠加界面（2026-12-27 重设计：偏紫深炭黑 `#0E0C0E` 面板、`#141114` 字段/卡片、深青 `#006466` 激活态、1px 发丝描边、内嵌 Poppins + HarmonyOS Sans SC 字体、矢量 Spindle 图标/字标）；默认 **PAUSE**（可重绑或改 `loader_ui.txt`），**Ctrl + Home** 兜底强制呼出；界面默认缩放 **85%**（可在「加载器」页调 65–100%）；「帧率 · 视野 · 大招 / 解锁 · 扩展 / 自由相机 / 加载器」四页（解锁页支持滚轮浏览与文本字段），改动写入 Mod 配置并触发 `spindle:config_changed` 热重载；支持数值直输（Enter/Esc/Tab、右键清空）、Tab/Shift+Tab 翻页、按键右键恢复默认、Freecam Toggle/Hold（Shift + 点击重新绑定）、注入后顶部 Bind Indicator；各 Mod 用 `spindle.ui.json` 声明配置页；自带软件光标；「加载器」页内置「隐藏游戏 UID」；Freecam 激活时打开 UI 自动恢复游戏相机；7.3.0 真机实测 |
| 多 Hook 逻辑链 / 启停 / 移除 | 已完成，底层使用 MinHook，按 priority 成链；额外提供指令上下文 hook（`hook_attach_instruction`，保存 GPR/RFLAGS/XMM0–5/MXCSR）与系统 API hook（`hook_attach_api`） |
| Hook 引擎边界 / unlock API 化 | 已完成：MinHook 只由 `SpindleRuntime` 内部持有；四个随包第一方 Mod 只链接 `spindle_mod_api`。`unlock` 的 38 个逻辑 Hook 全部经 Spindle API 安装（34 `hook_attach` + 3 `hook_attach_instruction` + 1 `hook_attach_api`），无本地 MinHook、无 `AssetRegion.asm`、无 5/9 字节代码页补丁、无本地特征扫描；`core.json` 131 个目标 / 92 个 prologue；14 个字段锚点保留 `??` 通配并由 unlock 运行时解码，死 `Team` 偏移与 10 个无引用目标已移除 |
| 多消息 Toast 堆栈 | 已完成：右下角最多 4 张卡片自下而上展开、220ms 入/重排、180ms 逐条滑出、`×N` 重复计数；Loader 面板打开与关闭（Present 隐藏路径）均显示 |
| `spindle.map` 全量符号索引（v5 dump 预生成，进程内 mmap 加载） | 已完成：1,316,303 条方法记录（137,692 类型前缀 / 367,141 方法后缀 / 111,676 参数列表），584,280 条泛型元数据挂接 + 839 条无体计数，85.7 MB；`resolve_symbol` 支持重载参数列表与 `@0xRVA` 消歧 |
| 映射跨版本回退 | 已完成：精确 `core.json` / `spindle.map` 缺失或校验失败时，自动按数字版本从新到旧回退同级目录，仍执行特征扫描/prologue/PE 身份校验，并写 `[WARN] mapping fallback` / `[WARN] spindle.map fallback`；Launcher 与 `Start-Spindle.ps1` 预检支持动态发现版本目录 |
| 默认配置内嵌与自动初始化 | 已完成：`loader_ui.txt`、`fps_unlock.txt`、`freecam.txt`、`unlock.txt` 以 RCDATA 200 编译进 `SpindleRuntime.dll` / 各随包 Mod DLL；启动时缺失文件或 `config\` 目录自动创建，已有文件原样保留；Launcher 与 `Start-Spindle.ps1` 预检不再把配置文件作为必需项；smoke 的 `SpindleTestConfigDefaults` 验证资源与模板一致、三个 Mod 自动生成且不覆盖用户配置；2026-12-27 真机验证删除整个 `config\` 后由 `SpindleLauncher.exe` / Runtime / 三 Mod 自动生成（4 份文件与模板逐字节一致），带哨兵配置重启不覆盖 |
| 注入窗口 / 启动器前端 | 已完成初版 `SpindleLauncher.exe`（原生 Win32 + GDI+ 无边框注入小窗，不使用 WebView、不弹控制台）：自动寻找 `YuanShen.exe`（找不到时弹出居中文件选择框）、检查完整包、生成 `launch.request.json`、显示实时注入阶段与平滑进度条、成功自动淡出、失败停留并支持 Retry / Esc / 右上角圆点关闭；支持 `-Fps`、位置参数或 `-GameDir` 指定游戏目录；完整 Launcher（Profiles、在线更新等）仍待后续 |

## 目录

~~~text
D:\Spindle
├─ README.md
├─ LICENSE                      # 启动器与仓库默认许可（MIT）
├─ AGENTS.md                    # 多 Agent 接力硬约束与快捷命令
├─ .gitignore                   # 忽略 build/out/dist 与整个 research/
├─ .githooks\pre-commit         # 阻止提交 research/ 与本地构建产物
├─ docs\
│  ├─ MAINTAINERS.md            # 当前进度、实现方法、版本升级 SOP、协作边界（维护入口）
│  ├─ ARCHITECTURE.md          # 模块边界、ABI、启动顺序
│  ├─ RUNBOOK.md               # 构建、测试、运行说明
│  ├─ MODDING.md               # manifest / 入口点 / Mod API
│  ├─ SPINDLE_MAP.md           # spindle.map 格式、生成、查询与查询语义
│  └─ UNLOCK_PORT.md           # unlock 模块实现方案、Spindle Hook API 迁移与汇编/机器码审计
├─ mappings\
│  ├─ LICENSE                   # mappings 单独许可（GNU AGPL v3.0）
│  └─ genshin\7.3.0\
│     ├─ core.json              # 7.3.0 核心映射（schemaVersion 2 特征扫描 + prologue 校验）
│     └─ spindle.map            # 7.3.0 全量方法符号索引（85,717,464 B；旁附 .sha256）
├─ tests\
│  ├─ smoke.ps1                # dummy 注入 / 进度事件 / Mod 拓扑 / 特征扫描 / prologue 拒绝 / spindle.map 集成测试
│  ├─ launcher-ui.test.ps1     # SpindleLauncher GUI 子系统、四态 GDI+ 渲染快照与 Retry 按钮回归
│  ├─ spindle-map.test.mjs     # 生成器确定性、校验和、重载/@RVA、泛型元数据测试
│  ├─ ui-schema.test.mjs       # Loader UI 的 spindle.ui.json 字段/范围/默认值与 dist 副本校验
│  ├─ unlock-api.test.mjs      # unlock/四个第一方 Mod 只用 Spindle Mod API、映射目标 prologue 静态门禁
│  └─ repo-hygiene.test.mjs    # research/ 忽略与防泄漏（gitignore + pre-commit + 打包脚本）门禁
├─ tools\
│  ├─ launch-genshin.ps1       # 生成请求并以管理员启动 Injector
│  ├─ package-release.ps1      # 组装并校验便携发布包（含 research/ 泄漏检查）
│  ├─ release-template\        # 发布包模板：启动 / 检查 / 报告脚本、默认配置、README、许可
│  ├─ generate-core-mapping.mjs
│  ├─ generate-spindle-map.mjs # 由 script.json + generic_rvas.tsv 生成 spindle.map
│  ├─ query-spindle-map.mjs    # 校验 / 查询 spindle.map 符号
│  └─ verify-core-signatures.mjs # 验证 131 个特征唯一匹配及 prologue
├─ third_party\minhook\        # 内联 hook 实现（BSD 2-Clause）
├─ research\                   # 私有研究资料：仅本地/私下分发，绝不上传 GitHub（已忽略）
└─ src\
   ├─ Spindle.Agent\            # AI Agent 与后台自动化 crate（MIT，纯 Rust）
   ├─ Spindle.Bridge.Mys\       # 米游社协议桥接 crate（MIT，纯 Rust）
   ├─ Spindle.Launcher\         # 顶层桌面启动器初版（MIT，Tauri v2 + React + TypeScript）
   └─ Spindle.Runtime\
      ├─ LICENSE                # Spindle Runtime 单独许可（GNU AGPL v3.0）
      ├─ CMakeLists.txt
      ├─ common\                # 内部 JSON / 路径 / 文件工具
      ├─ core\                  # SpindleRuntime.dll
      ├─ injector\              # SpindleInjector.exe
      ├─ launcher\              # SpindleLauncher.exe（原生无边框注入窗口，AGPL v3.0）
      ├─ adapters\genshin\      # SpindleAdapter.Genshin.dll
      ├─ mod-api\               # 编译期 ABI 头文件
      ├─ mods\                  # 随包 Mod 源码：fps_unlock / team_switch_skip / freecam / unlock
      └─ tests\                 # dummy target / mock adapter / 测试 Mod
~~~

## 快速开始

构建（需要 Windows x64、CMake 3.24+、MSVC v143+）：

~~~powershell
cmake -S D:\Spindle\src\Spindle.Runtime -B D:\Spindle\build\runtime -A x64
cmake --build D:\Spindle\build\runtime --config Release --parallel
~~~

构建会自动把可运行发布布局整理到 `D:\Spindle\dist`：

~~~text
dist\
├─ SpindleLauncher.exe
├─ bin\SpindleRuntime.dll
├─ bin\SpindleInjector.exe
├─ adapters\genshin\SpindleAdapter.Genshin.dll
├─ mappings\genshin\7.3.0\core.json
├─ mappings\genshin\7.3.0\spindle.map (+ .sha256)
├─ mods\fps_unlock\
├─ mods\team_switch_skip\
├─ mods\freecam\
├─ mods\unlock\
├─ config\              # 运行时配置（缺失时由 DLL 内嵌默认值自动生成）
└─ logs\
~~~

运行回归测试（不需要游戏）：

~~~powershell
git config core.hooksPath .githooks   # 首次检出：启用 research/ 防提交钩子
powershell.exe -NoProfile -ExecutionPolicy Bypass -File D:\Spindle\tests\smoke.ps1
powershell.exe -NoProfile -ExecutionPolicy Bypass -File D:\Spindle\tests\launcher-ui.test.ps1   # 需要先完成 Release 构建
node D:\Spindle\tests\spindle-map.test.mjs
node D:\Spindle\tests\ui-schema.test.mjs        # 需要先完成 Release 构建（校验 dist 中的 schema 副本）
node D:\Spindle\tests\unlock-api.test.mjs       # 四个第一方 Mod 只用 Spindle Mod API 的静态门禁
node D:\Spindle\tests\repo-hygiene.test.mjs     # research/ 私有隔离与防泄漏门禁
node D:\Spindle\tools\verify-core-signatures.mjs
node D:\Spindle\tools\query-spindle-map.mjs --verify
~~~

完整说明、预期输出和版本升级流程见 [docs/MAINTAINERS.md](docs/MAINTAINERS.md)。

生成便携发布包（`SpindleLauncher.exe` 注入窗口、默认配置、四个随包 Mod、131/92 映射与 `spindle.map`，输出 `D:\Spindle\build\share\Spindle-Genshin-7.3.0.zip`）：

~~~powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File D:\Spindle\tools\package-release.ps1 -GameDir "D:\Program Files\miHoYo Launcher\games\Genshin Impact Game"
~~~

脚本会校验 `spindle.map` 旁路校验和、按相对路径生成 `SHA256SUMS.txt`、压缩 zip，并解压到临时目录逐文件复核 SHA256 与 `Start-Spindle.ps1 -CheckOnly`。

校验原神 7.3.0 映射的全部特征（只读 `YuanShen.exe`，不启动游戏）：

~~~powershell
node D:\Spindle\tools\verify-core-signatures.mjs
~~~

重新生成并校验全量符号索引（约 10 s，输出 85.7 MB）：

~~~powershell
node D:\Spindle\tools\generate-spindle-map.mjs --exe "D:\Program Files\miHoYo Launcher\games\Genshin Impact Game\YuanShen.exe"
node D:\Spindle\tools\query-spindle-map.mjs --verify
node D:\Spindle\tools\query-spindle-map.mjs "MoleMole.GameManager::Update()"
~~~

`spindle.map` 的字段布局、查询语法、`resolve_symbol` 语义与限制见 [docs/SPINDLE_MAP.md](docs/SPINDLE_MAP.md)。

启动原神（目标目录默认 `D:\Program Files\miHoYo Launcher\games\Genshin Impact Game`，脚本只读取 exe 并启动注入，不改写游戏目录）：

~~~powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File D:\Spindle\tools\launch-genshin.ps1
~~~

日常使用可直接双击 `dist\SpindleLauncher.exe`（打包后位于包根目录）：原生 GDI+ 无边框小窗会显示「Locating target process…」→ 各注入阶段 → `Stage 08/08 · Ready` 并自动淡出，失败时停留显示原因并可点 Retry；找不到游戏时弹出居中文件选择框，`-Fps 165` 可临时覆盖目标帧率（保留 `fov` 与 `disable_burst_anim` 等其他设置）。注入器本身仍可用 `tools\launch-genshin.ps1` 以控制台方式启动；原神 exe 需要管理员权限，Injector 检测到 `ERROR_ELEVATION_REQUIRED` 后会自行通过 UAC 提升并继续（提权子进程使用 `SW_HIDE`，不显示控制台窗口）。运行结果在 `out\genshin\launch.result.json`，launcher 日志在 `dist\logs\launcher.log`，Runtime 日志在 `dist\logs\spindle-loader.log`。

进入游戏世界后按 **END** 开关 Freecam（默认；可在 `dist\config\mods\spindle.sample.freecam\freecam.txt` 用 `toggle=...` 改为 F9、INSERT、PAUSE 等未占用按键，或在 Loader UI 中重绑；`toggle_mode=TOGGLE` 按一下切换，`toggle_mode=HOLD` 按住生效、松开退出，也可在 UI 中 Shift + 点击「重新绑定」切换）：WASD 移动、Space 上升、Shift 下降、Ctrl 加速、鼠标或方向键转向、滚轮调整速度；再次按 END（或松开 Hold 键）返回角色视角。Freecam 激活时会隔离游戏键鼠输入，角色不会跟着移动。

任意界面（标题页或游戏世界）按 **PAUSE** 打开/关闭 **Spindle Loader** 配置界面；**PAUSE 为游戏本体未占用按键**，也可在「加载器」页重新绑定并保存到 `dist\config\loader_ui.txt`（该文件缺失时启动会自动由 `SpindleRuntime.dll` 内嵌默认值生成，已有配置不会被覆盖），`Esc` 同样可以关闭；**Ctrl + Home** 是不可覆盖的兜底组合键，主呼出键失效或被遗忘时仍可强制唤出界面。界面默认按 **85%** 显示（4K 下 1904×1224），可在「加载器」页用滑杆、滚轮或直接输入调为 65–100% 并立即生效；同一页还有「隐藏游戏 UID」开关（默认关闭，开启后隐藏右下角 HUD 的 `UID: …` 文本并写入 `hide_uid=1`）。界面由 Runtime Core 直接挂在 `IDXGISwapChain::Present` 上绘制（D3D11 + GDI+，自带软件光标，不依赖游戏 UI；鼠标指针与面板同比例缩放，100% 时 4K 下约 44 px，65% 时约 28.6 px）。

界面采用 2026-12-27 重设计的暗黑低侵入风格：`#0E0C0E` 主面板、`#141114` 字段/卡片、`#006466` 深青激活态与滑杆填充、1px 发丝描边、45° 菱形标记与 16px 面板圆角；Poppins（Regular / Medium / SemiBold / Bold）以 RCDATA 内嵌进 `SpindleRuntime.dll`（源文件在 `src\Spindle.Runtime\assets\fonts\`，OFL 许可见同目录 `OFL.txt`），中文使用 HarmonyOS Sans SC（缺失时回退 Microsoft YaHei UI）；Spindle 图标与字标按 Brand Kit SVG 坐标矢量绘制。当游戏交换链是 `*_UNORM_SRGB` 时，面板/光标纹理自动改用 sRGB 格式，避免深色 token 被二次 gamma 提亮。

- **Bind Indicator**：`genshin:game_ready` 后在游戏画面顶部居中显示约 5.2 秒的注入提示（Spindle 图标 + `SPINDLE READY` + 当前呼出键 + `CTRL + HOME` 兜底），自动消退并释放临时 D3D 缓存。
- **帧率 · 视野 · 大招**：同一页/同一 Mod（`fps_unlock`）内提供「目标帧率」（30–360 FPS，默认 120）、「视野角度」（垂直 FOV，20–120°，默认 45° 原生值）、「广角特殊视角修复」（`fov_limit_check`，默认开启，瞄准/特殊镜头 FOV ≤ 30° 时不覆盖）与「取消大招动画」开关（默认关闭）；拖动/滚轮步进或点击右侧数值读数直接输入（Enter 保存、Esc 取消、Tab 提交并翻页、右键清空），立即写入 `fps_unlock.txt` 并触发热重载。Mod 通过 `CameraStateMgr.FlushStateData` 钩子覆写 `CameraStateData.fov`（Freecam 沿用该 FOV）；开启「取消大招动画」后通过 `EventCamera.HandleEvent`（`HHIKNMLNICD::CHEEDMDFIIA(AIHHBHKMLCC)`）跳过 EventCamera 事件镜头，使五星角色霸屏大招的 EventCamera 特写动画不触发，并同时跳过部分剧情/首领强制镜头。卡片实时显示游戏实际目标帧率、界面呈现帧率与当前视野角度。
- **解锁 · 扩展**：`unlock` Mod（`mods\unlock\unlock.dll`，配置 `unlock.txt`，Loader UI 页「解锁 · 扩展」支持滚轮浏览 46 项）实现 7.3.0 unlock 扩展功能集：解帧防弹窗、低渲染精度、手机端 UI 模式、视角/镜头平滑与碰撞、镜头距离上限与偏移、伤害跳字开关与颜色、去雾、反角色虚化、隐藏草地、系统指针、自定义窗口标题（支持文本输入）、任务横幅、资料页 UID/生日、隐藏主界面 HUD、下水遮罩、合成台重定向与快捷键、秘境内地图、快速调整时间、自动烹饪/探索派遣与快捷键、5 种树脂领取选项、派蒙跟随，以及「反和谐（模型/立绘替换）」（`EnableAntiCensor`，替换区域资源索引与剧情服装资源，属于模型/立绘资源替换，不是反作弊绕过）。全部支持 `unlock.txt` 热重载。
- **自由相机**：调整开关按键、移动速度、加速倍率、鼠标灵敏度、方向键转向速度、输入隔离；Shift + 点击「重新绑定」在 Toggle / Hold 间切换（Hold 模式键帽底部带下划线，写 `freecam.txt` 的 `toggle_mode=HOLD`），右键「重新绑定」恢复默认键；同样即时写入 `freecam.txt` 并热重载。
- **加载器**：调整界面缩放（65–100%，滑杆步进 5%，也支持滚轮与直输精确值）、开关「隐藏游戏 UID」（清除右下角 HUD UID 文本网格，保留原布局，立即生效并持久化为 `hide_uid=1/0`）、重绑界面开关（右键恢复默认 PAUSE）、查看已加载 Mod 数量、交换链分辨率与呈现帧率。
- **键盘交互**：未编辑/未绑键时 `Tab` / `Shift + Tab` 正向/反向循环页面；数值编辑中 `Enter` 保存、`Esc` 取消、`Backspace` 删除、右键一次性清空；绑键中按任意普通键生效、`Esc` 取消。

Freecam 激活时按 PAUSE 会先自动退出 Freecam 并恢复游戏相机，再显示界面；关闭界面后 END 仍可继续使用。界面开关、鼠标与键盘在打开期间被隔离，不会触发游戏操作。

叠加层不会跨帧持有交换链或后台缓冲：每个可见帧在 Present 内用 `GetBuffer(0)` 取得当前后台缓冲并在调用原始 Present 前释放 RTV，隐藏时释放全部 D3D 缓存；同时 Present 钩子单入口串行，NVIDIA Smooth Motion（`NvPresent64.dll`）的额外/跨线程 Present 直接透传。这样切换窗口/全屏模式（Alt+Enter / `ResizeBuffers`）时，叠加层不会阻止交换链重建而触发 `NvPresent64.dll` 崩溃。真机 1920×1080 窗口 ↔ 3840×2160 全屏往返切换与反复打开界面均已通过。

## 原神 7.3.0 资料（仅本地私有工作区）

`research/` 是**私有研究资料**，包含游戏拆解、dump、分析脚本与 Agent 进度记录；已由 `.gitignore`、`.githooks/pre-commit`、`tests/repo-hygiene.test.mjs` 与打包脚本排除。它可以本地保存或**私下分发**，但**绝不上传 GitHub**（仓库、Gist、Issue、PR、Release 均不包含）。公开仓库的构建、测试、发布不依赖 `research/`。

仅在私有工作区可查阅（不在 Git 中）：

- `research/genshin-7.3.0/targets.json`：已复核的特征 pattern、prologue，以及分析用的 RVA 参考。
- `research/genshin-7.3.0/analysis/HOOK_PLAN.md`：Hook 点与调用链分析。
- `research/IMPLEMENTATION_STATUS.md`：本地 Agent 进度记录。
- 公开维护与进度请看 [docs/MAINTAINERS.md](docs/MAINTAINERS.md)、[docs/UNLOCK_PORT.md](docs/UNLOCK_PORT.md) 与 [docs/RUNBOOK.md](docs/RUNBOOK.md)。

关键修正：`Application.set_targetFrameRate` 的 v5 dump 项指向 IL2CPP wrapper；实际 hook 目标是原生访问器。`core.json` schemaVersion 2 只保存 `scan.pattern`，运行时通过特征扫描定位全部 131 个目标（92 个目标带 prologue 校验，其余为指令站点/全局，按需走直接或 RIP 解析），不写死地址。其中 `UnityEngine.UI.Text::OnPopulateMesh` / `OnDisable` 供 Loader 内置 UID 隐藏使用。Freecam 使用的相机目标为 `HHIKNMLNICD::IBJPNNMGNEE(System.Single)`（每帧相机更新/输入计时）与 `miHoYoCamera.CameraStateMgr::FlushStateData(miHoYoCamera.CameraStateData)`（最终相机数据应用）；取消大招动画使用同一相机管理类的 `HHIKNMLNICD::CHEEDMDFIIA(AIHHBHKMLCC)`（EventCamera 事件处理入口），两者均在 `core.json` 中，不写死 RVA。`spindle.map` 则是 v5 dump 的 1,316,303 条 RVA 符号索引，两者分工：**hook/扫描目标走 core.json，全量方法查询走 spindle.map**。

## 许可证（License）

本仓库采用分层许可协议：

| 范围 | 许可证 | 许可文件 |
|---|---|---|
| **Spindle Launcher / Agent / Bridge / 仓库整体**（`src/Spindle.Launcher/`、`src/Spindle.Agent/`、`src/Spindle.Bridge.Mys/` 及非 Runtime 部分） | **MIT License** | [LICENSE](LICENSE) |
| **Spindle Runtime**（`src/Spindle.Runtime/`，含 `launcher/` 注入小窗） | **GNU AGPL v3.0** | [src/Spindle.Runtime/LICENSE](src/Spindle.Runtime/LICENSE) |
| **映射数据**（`mappings/`，含 `core.json`、`spindle.map`） | **GNU AGPL v3.0** | [mappings/LICENSE](mappings/LICENSE) |
| **第三方：MinHook / HDE32 / HDE64**（`third_party/minhook/`） | **BSD 2-Clause** | [third_party/minhook/LICENSE.txt](third_party/minhook/LICENSE.txt) |
| **第三方：Poppins 字体**（`src/Spindle.Runtime/assets/fonts/`） | **SIL OFL 1.1** | [src/Spindle.Runtime/assets/fonts/OFL.txt](src/Spindle.Runtime/assets/fonts/OFL.txt) |

> 注：`src/Spindle.Launcher/` 为新建的顶层桌面启动器初版（Tauri v2 + React + TypeScript，MIT），通过外部进程（`SpindleInjector.exe`）与 JSON/配置文件和 AGPL v3.0 的 Runtime 解耦；构建命令：`cd src/Spindle.Launcher && pnpm install && pnpm tauri build --no-bundle`。`src/Spindle.Runtime/launcher/` 属于 `Spindle Runtime` 的注入小窗组件，适用 **GNU AGPL v3.0**。
