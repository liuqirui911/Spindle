# Spindle Runtime 运行手册

## 1. 构建产物

`cmake --build build\runtime --config Release` 会生成并整理以下目录：

| 路径 | 内容 |
|---|---|
| `build\runtime\bin\Release\SpindleInjector.exe` | 注入器（从挂起进程到 Runtime 初始化；可选 `--progress <json>` 输出阶段） |
| `build\runtime\bin\Release\SpindleLauncher.exe` | 原生 Win32/GDI+ 无边框注入窗口（GUI 子系统，不创建控制台） |
| `build\runtime\bin\Release\SpindleRuntime.dll` | 进程内 Runtime Core |
| `build\runtime\bin\Release\SpindleAdapter.Genshin.dll` | 原神 7.3.0 Adapter |
| `dist\SpindleLauncher.exe` | 发布布局中的注入窗口（根目录，双击使用） |
| `dist\bin\` | 发布布局中的 Injector + Runtime |
| `dist\adapters\genshin\` | 发布布局中的 Adapter |
| `dist\mappings\genshin\7.3.0\core.json` | 7.3.0 核心映射（特征扫描目标） |
| `dist\mappings\genshin\7.3.0\spindle.map` | 7.3.0 全量方法符号索引（85.7 MB，旁附 `.sha256`） |
| `dist\mods\fps_unlock\` | 随包 Mod：锁定 Application/Genshin 帧率设置、强制 VSync=0、覆写相机 FOV（含 `fov_limit_check`）、可选跳过 EventCamera 大招特写镜头，并输出实际帧率采样；`spindle.ui.json` 提供 Loader UI「帧率 · 视野 · 大招」页 |
| `dist\mods\unlock\` | 随包 Mod：7.3.0 unlock 扩展功能集（画面/镜头/HUD/自动化/树脂/模型与立绘替换）；`spindle.ui.json` 提供「解锁 · 扩展」长页（46 项，滚轮浏览） |
| `dist\mods\team_switch_skip\` | 随包 Mod：跳过“正在读取队伍信息…”读条，直接进入队伍配置页 |
| `dist\mods\freecam\` | 随包 Mod：类 MC 自由相机（END 开关、WASD/原始鼠标、输入隔离）；`spindle.ui.json` 提供 Loader UI 配置页 |
| `dist\config\` | 运行时配置目录；Mod 子目录自动创建，缺失的 `loader_ui.txt` / `fps_unlock.txt` / `freecam.txt` / `unlock.txt` 在启动时从 DLL 内嵌 RCDATA 200 默认模板生成，已有文件不覆盖 |
| `dist\logs\` | `spindle-loader.log` 与请求结果 |

构建需要 Windows x64、CMake 3.24+、MSVC v143+。本机可直接使用 Visual Studio Build Tools 自带 CMake：

~~~powershell
$cmake = 'C:\Program Files (x86)\Microsoft Visual Studio\18\BuildTools\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin\cmake.exe'
& $cmake -S D:\Spindle\src\Spindle.Runtime -B D:\Spindle\build\runtime -A x64
& $cmake --build D:\Spindle\build\runtime --config Release --parallel
~~~

## 2. 回归测试

~~~powershell
git config core.hooksPath .githooks
powershell.exe -NoProfile -ExecutionPolicy Bypass -File D:\Spindle\tests\smoke.ps1
powershell.exe -NoProfile -ExecutionPolicy Bypass -File D:\Spindle\tests\launcher-ui.test.ps1
node D:\Spindle\tests\spindle-map.test.mjs
node D:\Spindle\tests\ui-schema.test.mjs
node D:\Spindle\tests\unlock-api.test.mjs
node D:\Spindle\tests\repo-hygiene.test.mjs
node D:\Spindle\tools\verify-core-signatures.mjs
node D:\Spindle\tools\query-spindle-map.mjs --verify
node D:\Spindle\tools\verify-core-signatures.mjs --exe <GenshinImpact.exe> --mapping D:\Spindle\mappings\genshin-os\7.3.0\core.json
node D:\Spindle\tools\query-spindle-map.mjs --map D:\Spindle\mappings\genshin-os\7.3.0\spindle.map --verify
~~~

完整命令、预期输出与版本升级 SOP 见 [MAINTAINERS.md](MAINTAINERS.md)。

脚本把 `build\runtime\fixtures\SpindleTestTarget.exe` 作为 dummy target，自动覆盖：

1. **M1**：Injector 挂起启动 → 远程加载 Runtime → Adapter 初始化 → 恢复目标；检查 `launch.result.json`。
2. **M2**：加载 schemaVersion 2 mock 映射，按可执行节特征扫描定位 `Mock.Tick`，再逐字节校验 prologue；Mock Adapter 安装 `Mock.Tick` 钩子；两个带依赖关系的 Mod 按 `test.mods.dep` → `test.mods.base` 加载，钩子事件 `mock:tick` 送达 Mod。
3. **失败路径**：写错 prologue 返回状态码 `12`；特征匹配 0 处、匹配多处（歧义）或 schemaVersion 2 目标里仍带 `rva` 字段返回状态码 `11`。这些情况都在映射阶段失败，目标保持挂起并被终止，不会安装任何 hook。
4. **spindle.map 集成**：用生成器为 dummy target 生成一个 2 条记录的 `spindle.map`（无参/带 `int32_t` 参数两个重载，RVA 分别指向 `MockTick` 和 `MockTick+8`），Mock Adapter 通过 `resolve_symbol` 验证：
   - `Mock::MapProbe()` 解析到 `MockTick`（与 core 映射地址一致），`signature=''`；
   - `Mock::MapProbe(int32_t)` 解析到 `MockTick+8`，`signature='int32_t'`；
   - `Mock::MapProbe` 不带参数时因多个 RVA 返回 `4`（冲突），日志记录 `symbol resolution ambiguous`；
   - 把 map header 的 module 改为 `Other.exe` 后重新注入，返回 `10`、`stage=mapping`、`resumed=false`、`targetTerminated=true`，message 为 `spindle.map module 'Other.exe' does not match...`。
   - **跨版本回退**：请求版本 `test` 缺失时，同级目录 `2.0.0` 与 `10.0.0` 中选择数字版本最新的 `10.0.0`，日志出现 `[WARN] mapping fallback` / `[WARN] spindle.map fallback`，map 探针仍解析成功；精确 core 或精确 map 校验失败时同样回退到 `10.0.0` 并记录候选拒绝与回退 WARN。
5. **Mod 版本约束容错**：被动 Mod 链同时包含不满足的 `spindle`、游戏和 Mod→Mod 版本约束时，仅输出 `mod version mismatch` WARN 并继续按依赖顺序加载、执行 `spindle_main`；版本不匹配的 Hook Mod 在 `spindle_main` 调用 `hook_attach` 时返回 `17`，初始化失败并终止目标；缺失 Mod 依赖仍返回 `17`。
6. **内嵌默认配置**：M1 先删除 `test\config\loader_ui.txt`，验证 Runtime 初始化从内嵌资源生成与模板逐字节一致的文件并记录 `created default config loader_ui.txt`；随后写入哨兵配置再次注入，验证已有文件保持不变。`SpindleTestConfigDefaults.exe` 验证 `SpindleRuntime.dll` 与三个随包 Mod DLL 的 RCDATA 200 与 `tools\release-template\config` 模板一致；依次调用 `fps_unlock.dll` / `freecam.dll` / `unlock.dll` 的 `spindle_main`（配置目录与文件均不存在），验证自动创建目录并生成默认文件，再以已有哨兵文件重跑验证不覆盖。

测试成功输出：

~~~text
CONFIG DEFAULTS TEST PASS: 4 embedded resources match templates; 3 mods create missing configs and preserve existing files
SMOKE PASS: M1 injection, M2 signature-scanned hook chain, spindle.map lookup/identity rejection, newest-version mapping/map fallback warning, not-found/ambiguous/prologue/rva-field rejection, mod version warning/passive load/hook rejection/missing dependency, embedded default config seeding
LAUNCHER UI TEST PASS: GUI subsystem window, four GDI+ render states, Retry button
SPINDLE MAP TEST PASS: deterministic generation, checksum, lookup, overload/@rva disambiguation, generic metadata
UI SCHEMA TEST PASS: 3 mod schemas, 56 fields (fps_unlock + freecam + unlock), defaults, release-template configs and staged dist copies verified
UNLOCK API TEST PASS: 48 unlock sources, 51 bundled mod sources, 37 mapped hook/instruction targets with prologues, 98 Game73/Unity TargetRefs; bundled mods use Spindle Mod API only (MinHook allowed inside SpindleRuntime); no unlock asm/code patches/local signature scans
REPO HYGIENE TEST PASS: research/ ignored and guarded (gitignore + pre-commit + package staging/zip); public docs present
~~~

### Mod 版本约束加载策略

- Mod 的 `spindle`、游戏/Adapter、其他 Mod 版本约束不满足时，日志记录 `mod version mismatch` WARN，Mod 继续加载；`mod loaded` 行带 `(version mismatch; hook_attach disabled)`。
- 被标记的 Mod 允许日志、事件、`resolve_symbol` 等非 Hook 调用，但 `hook_attach` 返回 `17` 并记录 `hook rejected` ERROR。
- 在 `spindle_main` 期间尝试 Hook 会让 `LoadMods` 以 `17` 失败，Injector 不恢复目标并终止进程；在 `spindle_client`/事件回调期间才尝试则只拒绝本次 Hook，已有帧循环继续。
- 缺失 Mod 依赖、重复 ID、循环依赖、非法 manifest、入口 DLL 缺失仍是硬错误。

### 映射特征校验

不启动游戏、只读 `YuanShen.exe`，验证 131 个目标的特征均唯一匹配、RIP 解析结果落在映像内，并复核 92 个 prologue：

~~~powershell
node D:\Spindle\tools\verify-core-signatures.mjs
~~~

成功时最后一行：`SIGNATURE VERIFY PASS: 131 targets unique, 92 prologues verified`。可用 `--exe` / `--mapping` 指向其他样本；也可用于检查新版本 `YuanShen.exe` 的特征失效情况。

### 便携发布包

~~~powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File D:\Spindle\tools\package-release.ps1 -GameDir "D:\Program Files\miHoYo Launcher\games\Genshin Impact Game"
~~~

- 输入：当前 `dist`（`SpindleLauncher.exe` 注入窗口 / Injector / Runtime / Adapter / CN 与 OS 7.3.0 映射与 `spindle.map`），以及 `tools\release-template` 中的启动脚本、README、默认 `loader_ui.txt` 和 AGPL v3.0 许可。**不包含任何模组**（`mods\` 为空目录，模组通过模组市场 / `Spindle-Genshin/Spindle-Mods` 独立分发；不再分发离线整合包）。
- 输出：`build\share\Spindle-Genshin-7.3.0\`（暂存目录）、`build\share\Spindle-Genshin-7.3.0.zip` 与同名 `.sha256`（工作流中传 `-PackageName "Spindle-Runtime-<ver>"`）。
- 包内默认配置仅含干净的 `config\loader_ui.txt`（`toggle=PAUSE / scale=85 / hide_uid=0`），不复用本机 `dist\config` 的运行状态，也不包含日志、报告或模组配置。`loader_ui.txt` 在构建期已以 RCDATA 200 编入 `SpindleRuntime.dll`，运行时缺失会自动重建。
- 校验：`spindle.map`（CN 与 OS）与旁路 SHA256 比对；包内全部文件写入 `SHA256SUMS.txt`；zip 解压到临时目录后逐文件比对通过，并可运行解压副本的 `Start-Spindle.ps1 -CheckOnly` 检查运行期必需文件；暂存目录与 zip 中如出现 `research/`、AI 指导文件、任何 `mods\` 内文件、`config\mods\` 或 `spindle.(mod|ui).json` 会中止打包并删除 zip。

### 换服模块（Spindle.GameServer）

纯 Rust 领域库，独立于 Runtime；Launcher 的「服务器」页负责调用。开发验证：

~~~powershell
cargo test --manifest-path D:\Spindle\src\Spindle.GameServer\Cargo.toml
# 联网 live 测试（默认 ignored）：
cargo test --manifest-path D:\Spindle\src\Spindle.GameServer\Cargo.toml --test live_bili -- --ignored --nocapture
$env:SPINDLE_LIVE_GAME_DIR = "D:\Program Files\miHoYo Launcher\games\Genshin Impact Game"
cargo test --manifest-path D:\Spindle\src\Spindle.GameServer\Cargo.toml --test live_os -- --ignored --nocapture
# 只读差量预览（不写入游戏目录）：
cargo run --manifest-path D:\Spindle\src\Spindle.GameServer\Cargo.toml --example preview -- "D:\Program Files\miHoYo Launcher\games\Genshin Impact Game" os
~~~

- B 服：切换只改 config.ini 并安装/移除官方渠道包（约 81 MiB）；首次安装会写 `plugin_sdk_version=5.0.4`。
- 国际服：按 Sophon 清单做分块级差量转换，7.3.0 中文语音环境约下载 263 MiB（共享分块去重后），暂存约 914 MiB；缓存位于 `%LOCALAPPDATA%\Spindle\server-cache`。
- 事务与回滚：游戏目录下 `.spindle-server-switch/` 为暂存/事务目录，正常结束自动删除；若上次异常中断，下一次预览/切换会自动回滚。切换前请关闭游戏与官方启动器。
- 账号与存档不随服务器切换迁移；B 服与国服共用 `YuanShen.exe`，国际服使用 `GenshinImpact.exe` + `mappings/genshin-os/7.3.0`。

## 3. 运行原神 7.3.0

目标目录默认：`D:\Program Files\miHoYo Launcher\games\Genshin Impact Game`。

日常推荐直接双击 `dist\SpindleLauncher.exe`（发布包根目录为 `SpindleLauncher.exe`）：它自动查找游戏（`--game-dir`、位置参数或 `SPINDLE_GAME_DIR` 优先；找不到时弹出居中文件选择框），检查包完整性，生成 `out\launch.request.json`，隐藏启动 Injector 并读取 `out\launch.progress.json` 驱动无边框 GDI+ 小窗。成功时显示 `Stage 08/08 · Ready` 后淡出，失败时显示原因并提供 Retry，Esc 或右上角最右侧圆点关闭。界面分 8 个阶段：Preparing launch → Locating runtime → Starting game process → Mapping modules → Initializing bridge → Attaching hooks → Resuming game → Ready。

~~~powershell
.\dist\SpindleLauncher.exe
.\dist\SpindleLauncher.exe -Fps 165
.\dist\SpindleLauncher.exe "D:\Program Files\miHoYo Launcher\games\Genshin Impact Game"
.\dist\SpindleLauncher.exe --ui-preview error   # 仅预览错误态（不启动游戏）
~~~

开发/控制台路径仍保留：

~~~powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File D:\Spindle\tools\launch-genshin.ps1
~~~

脚本行为：

1. 生成 `out\genshin\launch.request.json`。
2. 直接运行 `dist\bin\SpindleInjector.exe --request ... [--progress ...]`。原神 exe 的 manifest 要求提升，普通权限调用 `CreateProcessW` 会返回错误 740；Injector 检测到 `ERROR_ELEVATION_REQUIRED` 后通过 `ShellExecuteExW(L"runas")` 以管理员重新启动自身并等待，批准 UAC 即可（GUI 启动时子进程使用 `CREATE_NO_WINDOW`，提权重启使用 `SW_HIDE`，不显示黑框）。`--progress` 可选，按阶段原子写入 `{state,stage,index,total,percent,message,timestampMs}`，`SpindleLauncher` 用它驱动小窗进度。
3. Injector 以 `CREATE_SUSPENDED` 创建 `YuanShen.exe`，远程加载 `SpindleRuntime.dll`，调用 `SpindleRuntimeInitialize`，成功后才 `ResumeThread`。
4. 结果写入 `out\genshin\launch.result.json`，Runtime 日志写入 `dist\logs\spindle-loader.log`。

只生成请求而不启动：

~~~powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File D:\Spindle\tools\launch-genshin.ps1 -PrepareOnly
~~~

### 7.3.0 上的实测现象

- 映射加载日志：`mapping loaded: ... (131 targets resolved by signature scan, 92 prologues verified)`；此前每个目标有一行 `signature resolved: target='...' address=... rva=... pattern=N bytes`，本机实测全量扫描约 2 s。若精确版本缺失/失效而改用其他版本目录，会额外输出 `[WARN] mapping fallback: requested ... using <version> ...` 和/或 `[WARN] spindle.map fallback: ...`。
- Adapter 安装 `GameManager.Update` 钩子；当前四个随包 Mod（`fps_unlock` / `freecam` / `team_switch_skip` / `unlock`）加载后进入 `ready`；除 Adapter 1、FPS 5（含 FOV 覆写与 EventCamera）、Freecam 2、读条 1 外，unlock Mod 额外安装画面/镜头/HUD/自动化/树脂/反和谐等一组钩子（见下文 unlock 章节）；Loader UI 另外用 MinHook 钩住 `IDXGISwapChain::Present` / `Present1`，内置 UID 隐藏再钩住 `UnityEngine.UI.Text::OnPopulateMesh` / `OnDisable`（共 2 个，默认安装，开关只控制是否清空 UID 网格）。
- 第一帧时按顺序触发：`spindle_client` → Loader UI 初始化（`overlay: present hooks installed`）→ `genshin:game_ready` → 原 `GameManager.Update` → `genshin:frame_end`。

### 7.3.0 解帧的多个限制

`fps_unlock` 同时处理三层软件限制：

| 层 | 目标 | 处理 |
|---|---|---|
| Unity 引擎帧率 | `UnityEngine.Application::set_targetFrameRate`（24 字节特征扫描解析） | 忽略游戏传入值，强制写入配置目标 |
| 原神画质项 TargetFrameRate | `ODLENDHPHLL::JCFEBDKCMGD(int)`（23 字节特征扫描解析） | 强制目标值；该函数会写游戏内部 FPS 全局（RIP 特征解析）并调用引擎 setter |
| Unity VSync | `UnityEngine.QualitySettings::set_vSyncCount`（72 字节特征扫描解析） | 游戏应用画质时会把 VSync 设为 1；这里强制写 0，避免 VSync 覆盖 targetFrameRate |

目标帧率、视野角度与大招动画开关由 Mod 配置目录中的 `fps_unlock.txt` 控制（同一个 Mod，同一页配置；文件缺失时由 `fps_unlock.dll` 内嵌的默认模板自动创建，已有文件不覆盖）：

```text
D:\Spindle\dist\config\mods\spindle.sample.fps_unlock\fps_unlock.txt
target=120
fov=45
fov_limit_check=1
disable_burst_anim=0
```

- `target` 范围 30–1000，缺省 120；`fov` 为垂直视野角度（度），范围 20–120，缺省 45（与游戏原生 FOV 一致）；`fov_limit_check` 缺省 `1`（当原生 FOV ≤ 30° 的瞄准/特殊视角时不覆写自定义 FOV；设为 `0` 则所有视角强制覆写）；`disable_burst_anim` 为 `1` / `0`（也接受 `true/false`、`on/off`、`yes/no`），缺省 `0`（保留原生大招动画）。启动时读取；Loader UI 改动后通过 `spindle:config_changed` 在下一帧热重载（无需重启游戏），仅改 `fov` 或 `disable_burst_anim` 也会触发热重载并即时生效。
- **视野角度（FOV）**：Mod 追加 hook `miHoYoCamera.CameraStateMgr::FlushStateData(CameraStateData)`（与 Freecam 共用同一目标，按 priority 成链），在原函数应用相机前将 `CameraStateData.fov`（+0x00，double）覆写为配置值；每次变更后首帧输出 `fps_unlock: fov override applied target=... native=... (frame #N)`。Freecam 激活时也会沿用该 FOV（捕获日志中 `fov=` 为覆写后的值）。该字段与 Freecam 一样属于 7.3.0 CameraStateData 布局，游戏更新后需复核。
- **取消五星大招霸屏动画（EventCamera）**：Mod 追加 hook `HHIKNMLNICD::CHEEDMDFIIA(AIHHBHKMLCC)`（`EventCamera.HandleEvent`，priority 100）。该方法是相机管理器处理 `AIHHBHKMLCC`（EventCamera timeline event）的入口：正常路径会排队特写镜头并返回 `true`。`disable_burst_anim=1` 时 detour 直接返回 `true` 跳过原函数，从而不触发五星角色霸屏大招的 EventCamera 特写镜头；角色动作与技能特效照常播放。该行为按 vovotool 的 EventCamera 方案实现，会跳过所有 EventCamera 事件，因此也会跳过部分剧情/首领强制镜头。日志：前 5 次跳过输出 `fps_unlock: EventCamera event skipped (disable_burst_anim=1, #N)`，关闭时前 5 次转发输出 `fps_unlock: EventCamera event forwarded (disable_burst_anim=0, #N)`；每 2 秒采样行附带 `disable_burst_anim=`、`event_calls=`、`burst_forwards=` 与 `burst_skips=`。
- Mod 每 2 秒按 `genshin:frame_end` 统计一次实际帧率，并输出 `actual_fps`、`target`、`fov`、`disable_burst_anim`、`burst_forwards`、`burst_skips`、`app_target`、`game_target`、`vsync`、各 setter 调用次数。
- 2026-12-26 真机实测（3840×2160，RTX 4060）：
  - 游戏应用画质前：目标 120，实测 **119.6–121.5 fps**，`vsync=0`。
  - 游戏应用画质时日志出现 `Genshin.SetTargetFrameRate(60) -> 120` 3 次、`QualitySettings.set_vSyncCount(1) -> 0` 3 次；状态为 `app_target=120 game_target=120 vsync=0`。
  - 应用画质后：GPU 利用率 99%，实测 **66–69 fps**。60 帧软件上限已解除，但 4K 场景已经 GPU 满载，继续提高帧率需要降低分辨率/画质。
  - 对照运行 `target=60`：应用画质后稳定在 **59.7–60.3 fps**，说明目标值确实生效。
- 若整段稳定在 60.00 fps 且 `app_target/game_target=120`、`vsync=0`，优先检查显卡驱动里的“最大帧速率 / Max Frame Rate”与显示器刷新率；驱动级上限不在 Mod 的三层处理范围内。
- `genshin.frame_interval.*`（`0x56F3910/14/18`，由 RIP 特征解析）只是帧间隔异常检测状态，不承担限帧功能。

### 7.3.0 unlock 扩展模块

`unlock`（`spindle.unlock`，`mods\unlock\unlock.dll`，配置 `unlock.txt`）把 7.3.0 除 fps/FOV/EventCamera/freecam/读条之外的解锁扩展功能统一打包。它不链接 `SpindleRuntime.lib`，也不再链接插件侧本地 MinHook/汇编（MinHook 仍由 `SpindleRuntime` 内部使用）：38 个逻辑 hook 全部通过 Spindle Mod API（34 个 `hook_attach`、3 个 `hook_attach_instruction`、1 个 `hook_attach_api`）安装，`core.json` 现有 131 个目标/92 个 prologue（含 `unlock.Game73.RegionCompare` 和两个 `unlock.Unity.*` 草恢复目标）。配置只控制行为并支持热切换；配置改动由 `spindle:config_changed` 标记，下一帧 `genshin:frame_end` 在游戏线程 `Config::Load()` 热重载；`hk_ChangeFov` 每帧同步反和谐开关、镜头偏移/热键/自动烹饪等 tick。

配置文件：`dist\config\mods\spindle.unlock\unlock.txt`。默认值全部安全（`PreventDetectionPopup=1`、`ResinItem*=1`，其余开关 0；镜头 12m、渲染精度 1.00、自定义标题文本 `原神`、键位 `CameraOffsetKey=F7` / `CraftKey=F12` / `AutoCookKey=F10` / `AutoExpeditionKey=F9`）。

| 分组 | 配置键 | 实现要点 |
|---|---|---|
| 帧率/渲染 | `PreventDetectionPopup`、`LowRenderScale`、`RenderScaleValue` | Hook `GetFrameCount` thunk，把帧率查询钳到 60/45/30 档；Hook `UpdateInnerTarget`，按配置写 `pThis+0x88` 渲染缩放并清 `+0x94/+0x9C` |
| 输入/镜头 | `TouchScreen`、`DisableCameraSmooth`、`DisableCameraBlend`、`DisableCameraCollision`、`EnableCameraDistance`、`CameraMaxDistance`、`EnableCameraOffset`、`CameraOffsetKey`、`CameraOffsetX/Y/Z`、`CameraHeightTransitionSpeed` | `InputRoot`+`SwitchInput` 切触屏输入（并 Hook user32 `SetCursor`）；`ViewInput`/`ViewDispatch` 保留微小输入并关闭平滑；`BlenderTick` 直接把 blend elapsed 推到 duration；`CollisionTick` 做镜头偏移/碰撞跳过（`SkipProtection=1` 后恢复）；`DistanceCollect`/`InitializeRadius` 写 PipelineCameraGlobalConfig 距离上限（6–100m）。字段值优先从 14 个映射锚点的指令字节解码，剩余结构偏移见 [UNLOCK_PORT.md](UNLOCK_PORT.md) §2.6 |
| 视觉/HUD | `DisableDamageText`、`DisableFog`、`DisableCharFade`、`HideGrass`、`HideGrassIndiscriminate`、`UseSystemCursor`、`EnableCustomTitle`、`CustomTitleText`、`HideQuestBanner`、`HideProfileUID`、`HideProfileBirthday`、`HideMainUI`、`EnableRainbowDamage`、`RainbowDamageMode`、`RainbowFixedColorIdx`、`DisableUnderwaterMask` | 分别 Hook `DamageText`、`DisplayFog`（清首字节零雾）、`PlayerPerspective`（透明度 1.0）、`SetActive`（隐藏草/跟踪地图页）、`SetCursor`（强制系统箭头）、`SetupQuestBanner`、`SetupPlayerProfilePage`（资料页 UID/生日对象 SetActive(false)）、`UpdateTitleWatermark`（500ms 写窗口标题）、6 个伤害颜色 getter（固定/2 秒循环调色板）、`UnderwaterPre/Main/Post`（调用 `UnderwaterClear` 清遮罩）。`HideUI` 的 `HideUID` 不在此重复（Loader 核心已有 `hide_uid`） |
| 玩法/自动化 | `RedirectCraft`、`CraftKey`、`EnableDomainMap`、`ClockSpeedup`、`AutoCook`、`AutoCookKey`、`AutoExpedition`、`AutoExpeditionKey` | `RedirectCraft` 通过 `hook_attach_instruction` 在 `CheckCanOpenMap` helper 调用点令结果返回 false，并 Hook `CraftEntry`；`AutoCook` 通过 `hook_attach_instruction` 在 `CookEntity` 设置 RBP 并跳到 `CookPage`（无代码页改写）；`DomainMap` Hook `SourceEntry`/`DungeonTypeCheck`（调用者过滤）；`ClockPageOk` 强制走 finish/back/close；`CookHandler`/`Expedition` 用原生 handler + `ShowPage` Hook 实现快捷键打开烹饪/派遣 |
| 树脂选项 | `ResinItem000106`、`ResinItem000201`、`ResinItem107009`、`ResinItem107012`、`ResinItem220007` | Hook `SetupResinList` 过滤 5 种树脂选项，Hook `RefreshResinList`/`ResinContextShow`/`ResinContextDisable`/`InventoryChanged`，通过 UI 线程消息刷新可用性 |
| 派蒙/反和谐 | `EnablePaimonFollow`、`EnableAntiCensor` | `AvatarPaimonAppear` + 三个派蒙路径检测，3 秒一次重新召唤；`EnableAntiCensor` 通过 `hook_attach_instruction` 在 `unlock.Game73.RegionCompare`（原 `AssetRegion.asm` 位置）用 C++ 上下文回调替换区域资源比较（替换 4 角色立绘/模型与 NPC 剧情服装资源），并用 `hook_attach` Hook `ResourceIdentifier`（把 9 组 story costume 资源 ID 替换为原版）——这是资源/模型替换，不是反作弊绕过 |

Loader UI「解锁 · 扩展」页（`spindle.ui.json` 声明 `scroll: true`，46 个字段）支持鼠标滚轮在内容区上下滚动；`CustomTitleText` 是唯一的 `string` 字段，点击文本框直接编辑（Enter 保存 / Esc 取消 / 右键清空 / Backspace 按 UTF-8 码点退格）。页面字段修改仍走通用流程：原子写回 `unlock.txt` → `spindle:config_changed` → 下一帧 `unlock: config reloaded ...`。

已知边界：`fps_unlock` 的 `disable_burst_anim` 只 Hook EventCamera 0x1d 分支；丝柯克 70 点「蛇之狡谋」全屏立绘层仍未定位到独立入口，不属于 unlock 模块范围。

实现方案、38 个 hook 的 API 使用、已删除的汇编/机器码补丁与迁移后的真机验证见 [UNLOCK_PORT.md](UNLOCK_PORT.md)。

### 7.3.0 取消队伍读条

`team_switch_skip`（`spindle.sample.team_switch_skip`，默认启用、无需配置）负责跳过“正在读取队伍信息…”读条：

| 项 | 内容 |
|---|---|
| 目标 | 嵌套协程状态机 `DBAMOOKHKNE.MoveNext()`（`bool(void*)`，特征扫描解析） |
| 状态机字段 | `+0x10` 外层对象、`+0x20` state |
| 外层字段 | `+0x670` 总时长、`+0x768` 已过时间（`+0x4a0` 为进度条引用，仅分析用） |
| 行为 | `state == 1` 且 `0 < elapsed < total` 时把 elapsed 写成 total，再调用原 `MoveNext`；读条下一帧完成并进入队伍配置页 |
| 日志 | `team_switch: team reading bar skip active`；跳过时输出 `team_switch: skipped team reading bar (elapsed ..., #N)`（前 5 次） |

结构体偏移是针对 7.3.0 的布局固定下来的，游戏更新后需要重新核对；特征扫描只负责定位 `MoveNext`，不负责推导字段偏移。

### 7.3.0 Freecam（类 MC 自由相机）

`freecam`（`spindle.sample.freecam`，默认启用、无需配置即可用）通过相机状态管线把渲染相机从角色视角解耦：

| 项 | 内容 |
|---|---|
| 开关 | 默认 **END**（`VK_END`）；可在 `<configDir>\mods\spindle.sample.freecam\freecam.txt` 中改 `toggle=`；`toggle_mode=TOGGLE`（默认，按一下切换）/ `HOLD`（按住生效、松开退出），Loader UI 中 Shift + 点击「重新绑定」可切换 |
| 相机更新 hook | `HHIKNMLNICD::IBJPNNMGNEE(System.Single)`（`void(void*, float)`，特征扫描定位）：每帧读取开关/键鼠并更新自由相机位姿 |
| 相机数据 hook | `miHoYoCamera.CameraStateMgr::FlushStateData(miHoYoCamera.CameraStateData)`（`void(void*, void*)`，特征扫描定位）：在 Unity 应用相机前把 `CameraStateData` 的 `Position +0x30`、`Orientation +0x48` 替换为自由相机位姿 |
| CameraStateData 布局（7.3.0） | Fov +0x00、NearClipPlane +0x08、Dutch +0x10、Up +0x18、Position +0x30（Vector3d）、Orientation +0x48（Quaterniond x/y/z/w double），大小 0x168 |
| 控制 | WASD 前后/左右、Space 上升、Shift 下降、Ctrl 加速（默认 ×3）、鼠标/方向键转向、滚轮调整速度 |
| 输入隔离 | `capture_input=1`（默认）时在激活期间子类化游戏窗口 WndProc，消费 `WM_INPUT` 与键鼠消息；原始鼠标增量用于转向，角色不会随 WASD/Space/Shift 移动。`capture_input=0` 时不拦截游戏输入，按光标增量转向 |
| 退出 | Toggle 模式再次按 END，Hold 模式松开 END，均立即停止覆盖并返回角色视角；角色仍停在原位置 |
| 日志 | 启用时输出 `freecam: captured camera pos=... yaw=... pitch=... fov=...`；每 300 个应用帧输出一次 `freecam: active frame=... pos=... yaw=... pitch=... speed=...`；退出输出 `freecam: disabled; game camera restored (freecam applied N frame(s))` |

可选配置 `dist\config\mods\spindle.sample.freecam\freecam.txt`（缺省值）：

```text
toggle=END
toggle_mode=TOGGLE
speed=8.0
boost=3.0
sensitivity=0.12
key_look_speed=90
capture_input=1
```

- `toggle` 支持 `F1`–`F12`、`HOME/END/INSERT/DELETE/PAGEUP/PAGEDOWN/PAUSE/SCROLLLOCK/TAB/CAPSLOCK/BACKSPACE`、单字符或 `0xVV`；也可在 Loader UI「自由相机」页重新绑定（右键「重新绑定」恢复默认 END）。**不要用 F8**：F8 在游戏内已被占用，会拉起游戏界面；默认改为 END。
- `toggle_mode` 取 `TOGGLE`（缺省）或 `HOLD`：前者按一下切换、再按退出；后者按住键时生效、松开立即退出。该键缺省可省略，Loader UI 的 `holdMode` 字段会把它写为 `<key>_mode=TOGGLE|HOLD`；修改后与其它字段一样热重载。
- `speed` 0.5–100（m/s）、`boost` 1–10、`sensitivity` 0.01–2.0（度/鼠标计数）、`key_look_speed` 10–360（度/秒）；Loader UI 滑杆的可视范围为 `speed` 0.5–50、`sensitivity` 0.02–1.0，其余范围与解析器一致，手改配置文件仍可超出滑杆范围。
- 相机位姿由 `Orientation` 四元数驱动：鼠标右移增大 yaw，鼠标上移抬头，俯仰限制 ±89°；W/S 沿当前视线方向移动，A/D 沿当前右方向平移，Space/Shift 沿世界 Y 轴升降。

2026-12-27 真机 7.3.0 实测（pid 22128，4 个 Mod 加载）：

- 启动日志（当时 30/25；现为 33/28）：`mapping loaded ... (33 targets resolved by signature scan, 28 prologues verified)`；`freecam` 两个 hook 安装成功，`loadedMods=4`。
- 首次按 END：捕获游戏相机 `pos=(-330.53, 251.36, 2751.72) yaw=-40.2 pitch=-6.5 fov=45.0 near=0.250`；未操作时帧计数增长而位姿保持不变。
- 按住 W 1000 ms：位置变为 `(-335.74, 250.44, 2757.87)`，位移约 8.0 m，方向与 yaw=-40.2°、pitch=-6.5° 的 forward 一致；角色未移动。
- 注入鼠标相对位移 (300, -150)：yaw 增加 36.0°、pitch 增加 18.0°，与 `sensitivity=0.12` 一致。
- Space/Shift 交替升降后回到原高度；再次按 END 后游戏相机回到角色背后视角，角色仍在原位。
- CameraStateData 偏移是 7.3.0 结构布局，游戏更新后需随 `core.json` 的相机目标一起复核；`FlushStateData` 签名只负责定位，不推导字段偏移。
- Hold 模式实测（2026-12-27 08:48，pid 20276，世界内）：在 Loader UI「自由相机」页 Shift + 点击「重新绑定」写入 `toggle_mode=HOLD` 并关闭界面，日志 `freecam: config hot-reloaded (toggle=END mode=HOLD ...)`；按住 END 850 ms 进入 `freecam: enabled (hold END to fly, release to exit; ...)`，期间应用 94 帧，松开后 `freecam: disabled; game camera restored`；切回 `toggle_mode=TOGGLE` 后按 END 切换（128 帧）同样正常。

### 7.3.0 Loader UI（游戏内模组配置）

Runtime Core 内置的游戏内叠加界面（`core/overlay_ui.cpp`），在首帧 `spindle_client` 之后初始化；界面本身不新增 `core.json` 目标，也不依赖游戏 UI/IL2CPP。内置「隐藏游戏 UID」由 `core/uid_hide.cpp` 实现：`core.json` 新增 `UnityEngine.UI.Text::OnPopulateMesh(UnityEngine.UI.VertexHelper)` 与 `UnityEngine.UI.Text::OnDisable()` 两个 core 目标，配合 `spindle.map` 解析的 `VertexHelper::Clear()` / `Graphic::SetVerticesDirty()` 清除并重建 UID 文本网格（不读取/改写 UID 数值，不改变布局）。

| 项 | 内容 |
|---|---|
| 开关与缩放 | 开关默认 **PAUSE**（`VK_PAUSE`，游戏本体未占用）；标题页与游戏世界都可打开。再次按 PAUSE 或按 `Esc` 关闭；`Tab` / `Shift + Tab` 正向/反向翻页；**Ctrl + Home** 为硬编码兜底组合键（界面隐藏时强制打开并提示「兜底热键 CTRL + HOME 生效」，编辑/绑键中不触发）。尺寸默认 **85%**（在 1080p 适配系数上再乘 0.85；4K 下 1904×1224），可在「加载器」页拖滑杆（步进 5%）、滚轮或点击数值盒直接输入 65–100% 的精确值（直输不强制吸附步进，仍限制在 65–100）；开关、缩放与 UID 隐藏保存到 `dist\config\loader_ui.txt`（`toggle=PAUSE`、`scale=85`、`hide_uid=0`，当前本机配置为 `scale=65`、`hide_uid=1`） |
| 渲染 | 首帧用临时 D3D11 设备/交换链取得 `IDXGISwapChain::Present`（虚表槽 8）与 `Present1`（槽 22），MinHook 安装；UI 打开时用 GDI+ 绘制面板到预乘 ARGB 位图，上传为 D3D11 纹理后经自带 VS/PS 叠加到交换链后台缓冲，并在绘制前后完整保存/恢复 D3D11 状态。后台缓冲若为 `*_UNORM_SRGB`（原神实测 format=29），面板/光标/白纹理自动使用 `B8G8R8A8_UNORM_SRGB`，避免 GDI+ 的 sRGB 颜色被二次编码导致深灰变亮、`#006466` 泛白；面板与 Bind Indicator 背景均为不透明 `#0E0C0E`（圆角外仍透明）。Poppins Regular/Medium/SemiBold/Bold 通过 `assets/fonts/fonts.rc` 以 RCDATA 内嵌进 DLL，中文优先 HarmonyOS Sans SC、回退 Microsoft YaHei UI；Spindle 图标与字标按 Brand Kit SVG 坐标矢量绘制。每个可见帧在 Present 内现取 `GetBuffer(0)` 并创建临时 RTV，绘制后、调用原始 Present 前释放，不跨帧缓存 swapchain/后台缓冲；关闭界面时释放全部 D3D 缓存。Present/Present1 钩子用单入口守卫串行（覆盖原始 Present 调用），NVIDIA Smooth Motion 的额外/跨线程 Present 直接透传，避免与 NvPresent64 在 ResizeBuffers/后台缓冲轮换时冲突。面板位图复用同一块预乘 ARGB 缓冲，每次重绘前整体清零，避免界面尺寸变化后圆角外的透明像素残留上一尺寸的旧行。系统光标被游戏隐藏时由界面绘制软件箭头；箭头按 22 设计像素绘制并直接乘界面 `layout.scale`，随缩放滑杆同比例变化（4K 100% 约 44 px、85% 约 37 px、65% 约 29 px），热点取纹理尖端 (4,4)/64。**Bind Indicator** 在 `genshin:game_ready`（`overlay::OnGameReady`）后 5.2 秒内、界面隐藏时于画面顶部居中绘制（高 50 设计像素，按 `fb_h/1080` 缩放），到期后释放临时 D3D 缓存；布局改动沿用 1120×720 设计空间（头栏 84、侧栏 284、页脚 44、内容 x=312、行宽 780） |
| 输入 | 子类化游戏窗口 WndProc；UI 打开期间消费 `WM_INPUT`、键鼠消息、`WM_CHAR`、`WM_SETCURSOR`（`SetCursor(nullptr)` 隐藏系统光标）并释放 `ClipCursor`；通过队列把鼠标/键盘事件交给 Present 线程处理。重绑按键时下一次非修饰键生效，`Esc` 取消；右键「重新绑定」恢复字段默认键（支持 Hold 的字段同时重置为 TOGGLE）。点击数值读数进入编辑：`WM_CHAR` 输入数字/小数点，`Enter` 提交（夹取 min–max、整型取整、浮点保留 3 位，不强制吸附滑块 step），`Esc` 取消，`Backspace` 删除，`Tab` 提交并翻页，点击其他控件失焦时有效值提交/空值或非法值恢复原值，右键一次性清空。支持 Hold 的键位字段 Shift + 点击「重新绑定」切换 Toggle/Hold，Hold 键帽底部绘制下划线 |
| 页签 | **帧率 · 视野 · 大招**：目标帧率滑杆 30–360（松手生效）、视野角度滑杆 20–120°（默认 45°，松手生效）、取消大招动画开关（默认关闭，跳过 EventCamera 大招特写镜头）、数值直输、`游戏实际目标帧率` / `界面呈现帧率` / `视野角度` 三张卡片；**自由相机**：`toggle / speed / boost / sensitivity / key_look_speed / capture_input`（toggle 支持 Toggle/Hold）；**加载器**：界面缩放滑杆/直输、界面开关、「隐藏游戏 UID」开关（默认关闭）、已加载 Mod 数、交换链分辨率、呈现帧率 |
| 配置写入 | 启动时 `loader_ui.txt` 由 Runtime 内嵌 RCDATA 200 模板、各 Mod 配置由对应 DLL 模板按需创建（仅文件缺失时；已有文件逐字节保留）。运行期改动立即原子写回 `<configDir>\mods\<mod id>\<configFile>`（保留未知键与注释），随后 `event_emit("spindle:config_changed")`。`fps_unlock` 在下一帧 `genshin:frame_end` 读取并热重载目标帧率、FOV 与 `disable_burst_anim`（目标值变更时调用 `Application.set_targetFrameRate`，FOV 下一帧由 `FlushStateData` 钩子自动生效，EventCamera 开关在下一个 EventCamera 事件生效）；`freecam` 在 `UpdateFreecamInput` 顶部读取并更新配置（界面打开期间延迟到关闭后的下一帧重载）；声明 `holdMode: true` 的 key 字段还会维护 `<field.key>_mode=TOGGLE|HOLD`（`freecam` 为 `toggle_mode`）。Loader 自身字段写 `loader_ui.txt`（开关、缩放、`hide_uid`）。缩放改变后下一帧按新尺寸重排并重绘；`hide_uid` 立即更新原子目标，下一帧 `genshin:frame_end` 在主线程对已跟踪的 UID `Text` 调用 `SetVerticesDirty`，`OnPopulateMesh` 钩子在开关开启时于原函数返回后清空 VertexHelper（关闭时正常生成），`OnDisable` 钩子移除失效对象 |
| Freecam 协作 | UI 打开/关闭触发 `spindle:overlay_visibility`；Freecam 收到 `visible=1` 后自动退出、恢复游戏相机，并在自己的 WndProc 中把输入转发给 Loader。关闭 UI 后 END 可再次进入 Freecam |
| 日志 | `overlay: toggle key=PAUSE (loader_ui.txt), ui scale=85% (loader_ui.txt)`、`overlay: fonts cjk=HarmonyOS Sans SC poppins=regular+medium+semibold+bold`、`overlay: window subclass installed hwnd=...`、`overlay: present hooks installed (Present=yes Present1=yes)`、`overlay: initialized (toggle=PAUSE, scale=85%, renderer=D3D11 Present + GDI+, ...)`、`overlay: bind indicator armed (toggle=PAUSE, fallback=CTRL+HOME)`、`overlay: fallback hotkey CTRL+HOME activated`、`overlay: opened/closed`、`overlay: loader ui scale saved scale=80%`、`overlay: applied <mod id> <key>=<value> (<file>)`（含 `toggle_mode=HOLD|TOGGLE`）、`uid_hide: hooks installed (... enabled=0|1)`、`uid_hide: matched UID text object=... name='TxtUID' text='UID: *********' hidden=0|1`（日志中的 UID 数字已脱敏）、`overlay: uid hide saved enabled=0|1`、`uid_hide: hidden/shown (N tracked text object(s))` |

通过配置页声明的 schema 位于各 Mod 目录的 `spindle.ui.json`，格式见 [MODDING.md](MODDING.md) §6。

2026-12-27 真机 7.3.0 实测（pid 14152，3840×2160 交换链，4 个 Mod）：

- 界面正常打开/关闭：`overlay: opened (toggle=PAUSE, pages=3)` / `overlay: closed`；开启时截图可见三页与软件光标，背景游戏画面正常。
- **帧率解锁页**：点击目标帧率滑杆设为 30 后，日志依次出现 `overlay: applied spindle.sample.fps_unlock target=30 (fps_unlock.txt)` → `fps_unlock: config hot-reloaded target=165 -> 30; applying to game` → `fps_unlock: client applied target=30 app_target=30 game_target=30 vsync=0`；随后帧率采样稳定在 `actual_fps=30.09`，关闭 UI 后保持 30；滑杆拖回 165 后热重载为 165，帧率回到约 49（当前 4K 场景 GPU 受限；标题页约 60）。界面卡片同步显示 `游戏实际目标帧率 30 FPS / 界面呈现帧率 32 FPS`（0.5 s 均值）。
- **自由相机页**：速度滑杆、加速倍率、灵敏度、方向键速度、输入隔离开关和 `toggle` 重新绑定（END→F9→END）均写入 `freecam.txt` 并触发热重载；世界内改回默认 `toggle=END, speed=8, capture_input=1`。
- **加载器页**：点击「重新绑定」后按 F9，日志 `overlay: loader toggle saved key=F9`，`loader_ui.txt` 写入 `toggle=F9`；随后 F9 可关闭与重新打开界面（`opened (toggle=F9)`）；再次重绑回 PAUSE 并写回 `toggle=PAUSE`；`Esc` 关闭。
- **界面缩放（2026-12-27 06:51，pid 33132）**：默认 85% 打开后点「加载器」页减号，日志 `overlay: loader ui scale saved scale=80%`，面板由 1904×1224 立即缩到 1792×1152；点加号回到 85%（同日志 `scale=85%`），`loader_ui.txt` 写入 `toggle=PAUSE` 与 `scale=85`。标题页与游戏世界截图均确认无裁切、无控件重叠；缩放后点击/滑杆坐标仍命中。
- **光标随界面缩放（2026-12-27 06:57，pid 41884，3840×2160）**：标题页从 65% 打开「加载器」页，依次点 `+` 到 70/75/80/85/90/95/100% 再点 `-` 回 65%，每次点击均命中且 `loader_ui.txt` 同步写入；同一设计坐标 (1040,620) 处截图测得白色箭头可见高度为 **23 / 29 / 35 px**（65% / 85% / 100%，比例 1 : 1.26 : 1.52，与 0.65 : 0.85 : 1.00 一致），65% 恢复后回到 23 px。指针已由旧的 32 设计像素基准缩小到 22，在 4K 100% 下由约 64 px 降到 44 px；截图见 [out/cursor-scale-compare.png](../out/cursor-scale-compare.png) 与 `out/cursor-scale-{65,85,100}.png`。
- **缩放圆角回归（2026-12-27 07:06，pid 8592，3840×2160）**：修复前从 65% 递增到 85%/100% 时，复用位图缓冲未清零，新行步幅把上一次尺寸的旧行像素映射进左上圆角外，出现青色/面板色块与弧线错位（对比图左列）。`RenderPanelBitmap` 每次重绘前 `memset` 清零缓冲后，按 65→70→75→80→85→90→95→100→95→…→65% 往返切换并逐档截图：65/85/100% 与恢复后的 65% 四个圆角均干净透明，圆角外采样为游戏背景色，无旧帧残留。截图见 [out/corner-fix-compare.png](../out/corner-fix-compare.png)、[out/corner-fix-all-corners.png](../out/corner-fix-all-corners.png) 与 `out/corner-fix-{65,85,100,65-restored}.png`。
- **内置 UID 隐藏（2026-12-27 07:42，pid 22376，1920×1080 窗口 + 65% 界面，`core/uid_hide.cpp`）**：启动配置 `hide_uid=1` 时日志 `uid_hide: hooks installed (Text.OnPopulateMesh + Text.OnDisable, enabled=1)`，进入世界后匹配到右下角 HUD 的 `UnityEngine.UI.Text`（对象名 `TxtUID`），日志仅输出脱敏后的 `text='UID: *********'`，真实 UID 不落入日志；打开 Loader「加载器」页点击「隐藏游戏 UID」关闭后日志 `uid_hide: shown (1 tracked text object(s))`，右下角 `UID: …` 立即恢复；再次开启后 `uid_hide: hidden (1 tracked text object(s))`，文本消失且 E/Q 图标、布局、点击命中均保持不变；`loader_ui.txt` 依次写入 `hide_uid=0` → `hide_uid=1`。启动时 `hide_uid=1` 直接隐藏（无需打开界面）也已验证；Paimon 菜单开合后 HUD UID 仍保持隐藏（菜单内资料页 UID 不在此功能范围，见 [out/uid-paimon-closed-crop.png](../out/uid-paimon-closed-crop.png)）。证据见 [out/uid-final-ui-on-panel.png](../out/uid-final-ui-on-panel.png)、[out/uid-final-ui-off-panel.png](../out/uid-final-ui-off-panel.png)、[out/uid-final-world-hidden-crop.png](../out/uid-final-world-hidden-crop.png)、[out/uid-final-world-shown-crop.png](../out/uid-final-world-shown-crop.png)、[out/uid-before-crop.png](../out/uid-before-crop.png)、[out/uid-after-hide-crop.png](../out/uid-after-hide-crop.png) 与 `out/uid-final-flow.log`。
- **Loader UI 暗黑重设计与新交互（2026-12-27 08:45–08:50，pid 20276）**：界面按暗黑规范重做（`#0E0C0E` 主面板、`#141114` 字段/卡片、深青 `#006466` 激活态、内嵌 Poppins + HarmonyOS Sans SC、矢量 Spindle 图标/字标）；sRGB 交换链下自动使用 sRGB 纹理，修复旧实现深色发灰、激活态泛白的问题；面板与 Bind Indicator 改为不透明底，避免线性 alpha 混合透出游戏画面。验证内容：
  - 1920×1080 窗口 + 65%：三页布局与说明区无溢出/裁切，`ui-final-open-panel.png`、`ui-final-freecam-hold-65-2x.png`、`ui-final-loader-65-crop.png`；「加载器」页直输 `80` 后面板按 80% 重排（`ui-loader-scale80-crop.png`），再直输 `65` 恢复。
  - Bind Indicator：`genshin:game_ready` 后日志 `overlay: bind indicator armed (toggle=PAUSE, fallback=CTRL+HOME)`，加载画面顶部出现图标 + `SPINDLE READY` + `PAUSE` + `CTRL + HOME` 提示（`ui-final-indicator-1-crop.png`），约 5.2 秒后自动消失并释放 D3D 缓存。
  - 数值直输/右键清空：FPS 目标 165 → 直输 222 保存成功；直输 999 夹取为 360；右键读数盒清空后输入 123 并按 Tab，提交 `target=123` 且切换到「自由相机」页；Freecam 速度直输非步进值 `12.25` 成功，拖滑杆后吸附步进为 `16`；隐藏 UID 开关写入 `hide_uid=0/1`；Shift+Tab 反向切页与 Esc 关闭正常。
  - Freecam Toggle/Hold：Shift + 点击「重新绑定」写入 `toggle_mode=HOLD`，关闭 UI 后世界内日志 `config hot-reloaded (toggle=END mode=HOLD ...)`；按住 END 进入 `freecam: enabled (hold END to fly, release to exit; ...)`（94 帧），松开后 `freecam: disabled`；切回 TOGGLE 后按 END 切换（128 帧）正常（见上方 Freecam 实测）。
  - 兜底与窗口模式：Esc 关闭后按 Ctrl + Home，日志 `overlay: fallback hotkey CTRL+HOME activated` 并出现 `overlay: opened` 与页脚 toast「兜底热键 CTRL + HOME 生效」；Alt+Enter 切到 3840×2160 全屏后重新打开界面，日志 `rendering overlay 3840x2160 (format=29)` 且截图颜色/布局正常（`ui-final-fullscreen-overlay.png`），再切回 1920×1080 窗口化，进程始终保持响应、无崩溃。
  - 回归：Release 无警告；`tests\smoke.ps1` SMOKE PASS；`ui-schema.test.mjs` PASS；`spindle-map.test.mjs` PASS；`verify-core-signatures.mjs` 33 targets / 28 prologues PASS；`query-spindle-map.mjs --verify` PASS。退出前状态：UI 关闭、Freecam 关闭、`fps_unlock.txt target=165`、`freecam.txt` 默认六项、`loader_ui.txt toggle=PAUSE, scale=65, hide_uid=1`。
- **帧率与视野 FOV（2026-12-27 10:20，pid 31952，1920×1080 窗口 + 65% 界面）**：FPS 页新增「视野角度」滑杆/数值（20–120°，默认 45°）与第三张 `视野角度` 卡片。直输 90 后 `fps_unlock.txt` 写入 `target=165 / fov=90`，日志 `config hot-reloaded target=165 -> 165, fov=45.00 -> 90.00` → `fov override applied target=90.00 native=45.00`，随后采样为 `fov=90.00`；直输 999 / 5 分别夹取为 120 / 20，拖动滑杆吸附到 75；恢复 45 后日志回到 `fov=45.00`。关闭界面后 45° 与 90° 画面同机位对比可见视野明显变宽；Freecam 激活时日志 `captured camera ... fov=90.0`，证明 Freecam 沿用覆写后的 FOV。证据：[out/fov-ui-open-crop.png](../out/fov-ui-open-crop.png)、[out/fov-ui-90-crop.png](../out/fov-ui-90-crop.png)、[out/fov-compare-45-90.png](../out/fov-compare-45-90.png)、[out/fov-world-freecam90.png](../out/fov-world-freecam90.png)；退出前状态：UI 关闭、Freecam 关闭、`fps_unlock.txt target=165 / fov=45`。
- **取消大招动画（EventCamera，2026-12-27 10:41，pid 14164，1920×1080 窗口 + 75% 界面）**：同一 `fps_unlock` Mod 新增 `disable_burst_anim` 开关与 `HHIKNMLNICD::CHEEDMDFIIA(AIHHBHKMLCC)` hook（EventCamera.HandleEvent，日志 `hook EventCamera.HandleEvent installed handle=6`）。Loader 页标题改为「帧率 · 视野 · 大招」，新增第三行「取消大招动画」开关（默认关闭，捕获 [out/burst-ui-open-2x.png](../out/burst-ui-open-2x.png)）；点击后 `fps_unlock.txt` 写入 `disable_burst_anim=1`，日志 `overlay: applied spindle.sample.fps_unlock disable_burst_anim=1 (fps_unlock.txt)` → `config hot-reloaded ... disable_burst_anim=0 -> 1`（[out/burst-ui-on-2x.png](../out/burst-ui-on-2x.png)）。关闭开关时凝光元素爆发：日志 `EventCamera event forwarded (disable_burst_anim=0, #1)`，逐帧截图可见镜头拉近/转场的大招特写（[out/burst-off-sheet.png](../out/burst-off-sheet.png)）；开启开关后切换旅行者释放元素爆发：日志 `EventCamera event skipped (disable_burst_anim=1, #1)`、`#2`，`burst_skips=2`，整段镜头保持在角色背后第三人称视角、元素爆发特效正常播放（[out/burst-on-sheet.png](../out/burst-on-sheet.png)）。再次点击开关恢复 `disable_burst_anim=0`，日志 `config hot-reloaded ... disable_burst_anim=1 -> 0`，游戏进程持续响应；退出前状态：UI 关闭、Freecam 关闭、`fps_unlock.txt target=165 / fov=45 / disable_burst_anim=0`。
- **unlock 扩展模块与新版核心（2026-12-27 12:28–12:35，pid 44464，1920×1080 窗口 + 75% 界面；当轮旧映射基线）**：重新注入后日志 `mapping loaded ... (138 targets resolved by signature scan, 91 prologues verified)`、105 个 `unlock.Game73.*` 全部解析成功、`mods=4`、`unlock: Hooks::Init=ok`；409 行日志无 WARN/ERROR/FAILED，AntiCensor 两个 hook、ResinChoices（list field 0x238）、CameraTweaks/Distance/Collision 均 ready。Loader 侧栏 4 页，「解锁 · 扩展」页 46 项滚轮可浏览到底（末项「派蒙跟随」）且无重叠；加载器页没有反和谐开关；fps 页新增「广角特殊视角修复」。热重载逐项通过：`DisableCharFade 0→1→0`、`EnableAntiCensor 0→1→0`、`UseSystemCursor 0→1→0`、`LowRenderScale + RenderScaleValue 0.80/1.00`、`fps_unlock.fov_limit_check 1→0→1`，均出现 `overlay: applied` + `unlock: config reloaded frame=1..10` 且游戏不崩；退出前配置恢复默认、UI 关闭。证据见 [out/team/live-test/REPORT.md](../out/team/live-test/REPORT.md) 第 9 节与 `out/team/live-test/unlock-*.png`。
- **开关右侧 Toast（2026-12-27 13:48，pid 39648，1920×1080 窗口 + 75% 界面）**：Loader UI 任意布尔开关切换时在游戏右侧居中弹出 340×72 SVG 风格卡片（#0E0C0E 圆角底、左侧状态条、Spindle 图标徽章、标题/状态键帽/页面名、底部 2.6 s 生命周期进度条；开启为青色 #07C2C5 + ON，关闭为橙色 #FF6B00 + OFF，写入失败为红色 #FA2A67 + ERR）。实测「取消大招动画」OFF→ON→OFF：每次点击立即弹出对应卡片并播放进度衰减，`disable_burst_anim` 写回 0；关闭 Loader 后卡片仍在标题页右侧继续显示（覆盖层隐藏时的独立 D3D 纹理路径），约 2.6 秒后消失，无残留/崩溃。证据：[out/toast-on-game.png](../out/toast-on-game.png)、[out/toast-off-game.png](../out/toast-off-game.png)、[out/toast-on-crop2.png](../out/toast-on-crop2.png)、[out/toast-world-after-close-game.png](../out/toast-world-after-close-game.png)、[out/toast-world-after-expire-crop2.png](../out/toast-world-after-expire-crop2.png)。
- **热键开关右侧 Toast（2026-12-27 14:02，pid 12436，1920×1080 窗口 + 75% 界面）**：新增 `spindle:toast` 事件（`SpindleToastEvent`）与 `overlay::ShowToast`；`unlock` 的 F7 镜头偏移与 `freecam` 的 END 热键切换现在会像 UI 开关一样弹出右侧卡片。世界内实测：F7 日志 `overlay: toast title='镜头偏移' message='解锁 · 镜头' keycap='ON'` → 再按 F7 输出 `keycap='OFF' severity=1`；END 日志 `overlay: toast title='自由相机' message='相机 · 自由视角' keycap='ON'` 并伴随 `freecam: enabled`，再按 END 输出 `keycap='OFF'` 与 `freecam: disabled; game camera restored (freecam applied 177 frame(s))`；截图确认卡片位于游戏右侧、Loader 面板关闭时正常显示，无 WARN/ERROR/崩溃。证据：[out/hk2-f7-on.png](../out/hk2-f7-on.png)、[out/hk2-f7-off.png](../out/hk2-f7-off.png)、[out/hk2-end-on.png](../out/hk2-end-on.png)、[out/hk2-end-off.png](../out/hk2-end-off.png)；退出前 UI 与 Freecam 均关闭，未写回配置。
- **多消息 Toast 堆栈（2026-12-27 14:20–14:27，pid 30292 / 3496 / 33532，1920×1080 窗口 + 75% 界面）**：右侧 Toast 改为 `spindle-multi-toast-demo.html` 的右下角堆栈布局：318×60 卡片、8 px 间距、最多 4 张、自下而上展开；新卡片从右滑入（36 px / 0.96→1 / 220 ms），剩余卡片以 cubic-bezier(0.22,1,0.36,1) 平滑重排；每张卡片保留独立生命周期进度条，到期后依次向右滑出（40 px / 1→0.95 / 180 ms ease-in），互不影响。卡面采用不透明 `#0E0C0E`：demo 的 `rgba(14,12,14,.94)` 在游戏 sRGB 交换链的线性混合下会让亮背景 HUD 图标明显透出，改不透明后在天空/雪地等亮场景仍保持暗色品牌卡效果。相同标题与 severity 的消息不新增卡片，而是刷新计时、`count+1` 并以 `×N` 徽标显示，同时移动到堆栈底部。实测：世界内连续按 F7/END 生成 4 条（镜头偏移 ON/OFF、自由相机 ON/OFF），日志依次 `visible=1..4 count=1`，4 张卡片完整展开（[out/mtA-4stack-crop.png](../out/mtA-4stack-crop.png)、[out/mtA-4stack-full.png](../out/mtA-4stack-full.png)）；到期日志按 `visible=3 → 2 → 1 → 0` 逐条输出，连拍帧可见顶部卡片右滑淡出、其余卡片下移补位（[out/mtA-f07.png](../out/mtA-f07.png)、[out/mtA-f08.png](../out/mtA-f08.png)、[out/mtA-f10.png](../out/mtA-f10.png)、[out/mtA-f13.png](../out/mtA-f13.png)）。重复消息：`镜头偏移 ON → OFF → ON` 时 `count=2 visible=2`，卡片显示 `×2` 并移到最底部；连续点击「广角特殊视角修复」验证 `×2` / `×3` 与两张卡片各自计数（[out/mtB-dedupe-crop.png](../out/mtB-dedupe-crop.png)、[out/mtC-dedupeboth-crop.png](../out/mtC-dedupeboth-crop.png)、[out/mtC-dedupe3-crop.png](../out/mtC-dedupe3-crop.png)）。Loader 面板打开时同样可叠加显示 4 条（[out/mtD-4-open-crop.png](../out/mtD-4-open-crop.png)、[out/mtD-4-open-full.png](../out/mtD-4-open-full.png)），关闭面板后切换到隐藏 D3D 路径继续显示与逐条关闭（[out/mtD-4-hidden-crop.png](../out/mtD-4-hidden-crop.png)），全部到期后无残留（[out/mtD-after-crop.png](../out/mtD-after-crop.png)）；期间无 WARN/ERROR/崩溃，测试后 `fps_unlock.txt` 恢复 `target=165 / fov=45 / disable_burst_anim=0 / fov_limit_check=1`、UI 关闭。说明：Toast 属于被动 HUD，不实现 demo 中的鼠标悬停暂停与点击关闭，避免在游戏内拦截按键/射击输入。
- **unlock 迁移 Spindle Hook API（2026-12-27 15:13–15:23，pid 40712 / 2792 / 14856，3840×2160 界面 75%）**：unlock 的 38 个逻辑 hook 全部改为 `hook_attach`（34）/ `hook_attach_instruction`（3：RegionCompare、CheckCanOpenMap、CookEntity）/ `hook_attach_api`（SetCursor），不再链接本地 MinHook 或 `AssetRegion.asm`。日志 `mapping loaded ... 141 targets ... 98 prologues verified`、`unlock: enabled 38 hooks through Spindle API`、`Hooks::Init=ok`，无 WARN/ERROR。默认配置下进入世界 F7 镜头偏移 Toast ON/OFF 正常、M 地图打开正常；启用 `EnableAntiCensor=1` / `HideGrass=1` / `RedirectCraft=1` / `AutoCook=1` 启动后，区域比较指令 hook 在资源加载期间运行无崩溃，F10 自动烹饪打开烹饪页面（[out/mig-active-cook.png](../out/mig-active-cook.png)）、F12 合成快捷键打开合成页面（[out/mig-active-craft.png](../out/mig-active-craft.png)）、M 地图正常（[out/mig-active-map.png](../out/mig-active-map.png)），帧率采样稳定约 165 fps。独立 thunk 状态测试覆盖 GPR/RFLAGS/XMM0–5 与 original/resume 两条路径；`tests\unlock-api.test.mjs` 静态门禁通过。测试后配置恢复默认并关闭游戏。
- **字段偏移审计与锚点解码（2026-12-27 16:03–16:04，pid 16624，默认配置，标题页初始化；当轮旧映射基线）**：`mapping loaded ... 135 targets ... 95 prologues verified`（移除 6 个死目标后）、`unlock: enabled 38 hooks through Spindle API`、`Hooks::Init=ok`；319 行会话日志 0 WARN / 0 ERROR / 0 FAILED。初始化日志确认新解码路径全部生效：`Resin availability events ready.`、`Camera view-input filter and small-input dispatch hooks ready (Spindle API).`、`CameraStateBlender Tick Hook Ready (Spindle API).`、`Third-person camera distance hooks ready (experimental, Spindle API).`、`Native third-person camera offset/collision hook ready (experimental).`，以及 `CookShowPage`/`CookEntity` 挂接。本轮只验证启动/初始化，世界内按键沿用此前记录。
- **默认配置缺失自动初始化（2026-12-27 17:59–18:02，pid 43620 / 11836 / 39048，4 Mod）**：
  - 删除整个 `dist\config\` 后用 `tools\launch-genshin.ps1` 注入（pid 43620）：日志依次出现 `created default config loader_ui.txt (embedded in SpindleRuntime.dll)`、`fps_unlock: created default config fps_unlock.txt (embedded)`、`freecam: created default config freecam.txt (embedded)`、`unlock: created default config unlock.txt (embedded)`；4 份文件与 `tools\release-template\config\**` 逐字节一致。会话采用干净默认值：`overlay: toggle key=PAUSE (loader_ui.txt), ui scale=85% (loader_ui.txt), hide_uid=0 (loader_ui.txt)`、`fps_unlock: game_ready target=120 fov=45.00 disable_burst_anim=0 fov_limit_check=1`；`mapping loaded ... 131 targets ... 92 prologues verified`、`Spindle Runtime ready: adapter=genshin mods=4`、`fps_unlock: first_frame ... target=120 ...`；该会话 357 行日志 0 WARN / 0 ERROR / 0 FAILED。
  - 在 4 份配置尾部写入 `# live-preserve-sentinel 2026-12-27T18:05` 后再次用 `tools\launch-genshin.ps1` 注入（pid 11836）：日志 0 条 `created default config`，`Spindle Runtime ready: adapter=genshin mods=4`、`fps_unlock: first_frame ... target=120 ...`，325 行会话日志 0 WARN / 0 ERROR / 0 FAILED；4 份文件的 SHA-256、mtime 与哨兵内容均与注入前完全一致，未被覆盖。
  - 再次删除整个 `dist\config\` 后运行 `dist\SpindleLauncher.exe -GameDir "D:\Program Files\miHoYo Launcher\games\Genshin Impact Game"`（Launcher pid 15324，exit 0；游戏 pid 39048）：预检通过并完成注入，日志 4 条 `created default config`、`overlay ... scale=85% ... hide_uid=0`、`fps_unlock: game_ready target=120 fov=45.00 disable_burst_anim=0 fov_limit_check=1`、首帧与 319 行会话日志 0 WARN / 0 ERROR / 0 FAILED；4 份文件与模板逐字节一致。
  - 测试后已关闭 `YuanShen.exe` 并恢复测试前 `dist\config` 备份（5 个文件，含本机运行态），确认无 `YuanShen.exe` / `SpindleLauncher.exe` / `SpindleInjector.exe` 残留；未改动发布包。
- **Freecam × UI**：世界内 END 启动 Freecam → PAUSE 打开界面时日志同时出现 `overlay: opened` 与 `freecam: disabled; game camera restored (freecam applied 126 frame(s))`；关闭 UI 后 END 可再次启动/退出 Freecam，PAUSE 仍可再次打开界面，WndProc 链未损坏。
- **窗口模式切换 / NvPresent64 崩溃修复（2026-12-27 07:17，pid 26060）**：旧版在关闭界面后仍缓存着 swapchain 与后台缓冲 RTV；切换窗口/全屏模式触发 `ResizeBuffers` 时，叠加层的未释放 RTV 使交换链重建失败，随后在 NVIDIA Smooth Motion 的 `NvPresent64.dll`（驱动 610.88）内触发 `0xC0000409`。崩溃转储确认异常线程在 `NvPresent64+0x197301` 的 `int 29` fail-fast，调用源于游戏 `IDXGISwapChain::Present` 虚调用。改为逐帧获取/释放后台缓冲 RTV、界面关闭时清空 D3D 缓存并对 Present 钩子加单入口守卫后：窗口化 1920×1080 打开/关闭界面 → Alt+Enter 切到 3840×2160 全屏存活 13 s → 全屏打开/关闭界面（`rendering overlay 3840x2160`）→ Alt+Enter 回窗口化存活 13 s → 再次切全屏存活 8 s，全程 `YuanShen.exe` 响应正常、无 WARN/ERROR，帧率恢复正常（约 160–165 FPS）。截图见 `out/wm-01-windowed-overlay.png`、`out/wm-03-fullscreen-after.png`、`out/wm-04-fullscreen-overlay.png`、`out/wm-05-windowed-again.png`。
- **输入与光标**：`GetCursorInfo` 显示游戏中系统光标处于隐藏状态（`flags=0`），界面仍能接收鼠标点击/拖动并绘制软件光标；UI 操作不会传给游戏。原神每渲染帧会连续调用两次 `ID3D11` Present（间隔约 0.5–1.0 ms），FPS 以 1.5 ms 去重窗口计数，界面呈现帧率与实际一致。启用 NVIDIA Smooth Motion 时 NvPresent64 会产生额外 Present，这些调用由单入口守卫透传。
- 退出前状态已复位：UI 关闭、Freecam 关闭、`fps_unlock.txt` 为 `target=165`、`freecam.txt` 恢复默认值、`loader_ui.txt` 为 `toggle=PAUSE`、`scale=85`。

证据截图（暗黑重设计，2026-12-27）：[out/ui-final-open-panel.png](../out/ui-final-open-panel.png)、[out/ui-final-freecam-hold-65-2x.png](../out/ui-final-freecam-hold-65-2x.png)、[out/ui-final-loader-65-crop.png](../out/ui-final-loader-65-crop.png)、[out/ui-final-fps-editing-crop.png](../out/ui-final-fps-editing-crop.png)、[out/ui-final-indicator-1-crop.png](../out/ui-final-indicator-1-crop.png)、[out/ui-final-world-overlay-crop.png](../out/ui-final-world-overlay-crop.png)、[out/ui-final-fullscreen-overlay.png](../out/ui-final-fullscreen-overlay.png)、[out/ui-native-final-pages.png](../out/ui-native-final-pages.png)；旧版：[out/final-overlay-fps30.png](../out/final-overlay-fps30.png)（旧版 100% 世界内调为 30 FPS）、[out/scale-world-loader85-clean.png](../out/scale-world-loader85-clean.png)（85% 世界内加载器页）、[out/scale-title-loader85.png](../out/scale-title-loader85.png)（85% 标题页）、[out/scale-title-loader80.png](../out/scale-title-loader80.png)（80% 缩放与 toast）、[out/final-cursor-test.png](../out/final-cursor-test.png)（标题页软件光标）、[out/overlay-freecam-key-f9.png](../out/overlay-freecam-key-f9.png)（Freecam 配置页与 F9 重绑）、[out/final-overlay-over-freecam.png](../out/final-overlay-over-freecam.png)（Freecam 激活时打开 UI 自动恢复相机）、[out/cursor-scale-compare.png](../out/cursor-scale-compare.png)（65/85/100% 光标尺寸对比）、[out/corner-fix-compare.png](../out/corner-fix-compare.png)（缩放圆角修复前后对比）、[out/corner-fix-all-corners.png](../out/corner-fix-all-corners.png)（65/85/100% 四角检查）、[out/uid-final-ui-on-panel.png](../out/uid-final-ui-on-panel.png)（加载器页 UID 隐藏开启）、[out/uid-final-world-hidden-crop.png](../out/uid-final-world-hidden-crop.png)（右下角 UID 已隐藏）、[out/uid-final-world-shown-crop.png](../out/uid-final-world-shown-crop.png)（开关关闭后 UID 恢复）。

### 映射 schemaVersion 2（特征扫描）

`core.json` 的 `schemaVersion` 固定为 `2`，每个 target 必须有 `scan` 对象：

| 字段 | 说明 |
|---|---|
| `scan.pattern` | 十六进制字节与 `??` 通配组成的特征，如 `56 48 83 EC 20 ... ?? ...`；至少 4 个固定字节且至少 2 个连续固定字节作为搜索锚点 |
| `scan.resolve` | `direct`（默认）：匹配起点就是目标；`rip`：读取指令内的 RIP 相对位移计算全局地址 |
| `scan.dispOffset` / `scan.instrSize` | 仅 `rip` 模式：位移在特征中的偏移（通常为指令操作数前 1 字节）与指令长度 |
| `scan.addend` | 可选有符号修正值，默认 0（用于结构体成员等） |

规则：

- 运行时只扫描主模块 PE 的 `IMAGE_SCN_MEM_EXECUTE` 节（本机 7.3.0 为 `.text`、`il2cpp`、`.upx0`）；相对分支/调用立即数、RIP 相对位移用 `??` 屏蔽，避免地址变化导致失配。
- 每个特征必须唯一匹配：0 处或多处都返回映射错误码 `11`；成功解析后再校验 prologue，失败返回 `12`。
- target 条目禁止出现 `rva` 字段；任何地址都不写死在运行时映射里。

### spindle.map 全量符号索引

`spindle.map` 与 `core.json` 同目录（`<mappingDir>\<gameId>\<gameVersion>\spindle.map`），是 v5 dump 的 1,316,303 条方法 RVA 索引；运行时只读 mmap 加载，供 `resolve_symbol` 在 core targets 之后查询。格式、字段布局、校验和与生成方法见 [SPINDLE_MAP.md](SPINDLE_MAP.md)。

- 生成：`node D:\Spindle\tools\generate-spindle-map.mjs --exe "D:\Program Files\miHoYo Launcher\games\Genshin Impact Game\YuanShen.exe"`（约 10 s，确定性输出 + `.sha256`）。
- 校验：`node D:\Spindle\tools\query-spindle-map.mjs --verify`。
- 查询：`node D:\Spindle\tools\query-spindle-map.mjs "MoleMole.GameManager::Update()"`；支持 `Type$$Method`、`Type::Method`、`Type::Method(paramTypes...)`、`...@0xRVA`。
- 同名匹配到多个不同 RVA 且未限定参数/RVA 时，`resolve_symbol` 返回 `4`（冲突）；map 条目不能用于 `hook_attach` / `validate_target`（仍只接受带 prologue 的 core targets）。
- 映射解析先取精确版本；精确 `core.json` 或 `spindle.map` 缺失/校验失败时，Runtime 会在 `<mappingDir>\<gameId>\` 下枚举 `数字[.数字...]` 版本目录，按数字版本从新到旧回退，并写 `[WARN] mapping fallback` / `[WARN] spindle.map fallback` 到 `spindle-loader.log`。精确 map 存在但所有候选失败仍返回 `11`（格式/校验和/排序）或 `10`（gameId/gameVersion/模块名/PE 身份）；精确 map 缺失且回退不可用时 WARN 并继续禁用全量索引。

## 4. 请求契约

`launch.request.json` 字段：

| 字段 | 必填 | 说明 |
|---|---|---|
| `schemaVersion` | 是 | 固定为 `1` |
| `targetExe` | 是 | 目标 exe 完整路径 |
| `gameId` / `gameVersion` | 是 | 例如 `genshin` / `7.3.0` |
| `arguments` | 否 | 传给目标的参数数组 |
| `workingDirectory` | 否 | 默认目标 exe 所在目录 |
| `runtimeDir` | 否 | `SpindleRuntime.dll` 所在目录；默认 Injector 所在目录 |
| `adapterDir` | 否 | Adapter DLL 所在目录 |
| `adapterModule` | 否 | Adapter 文件名；genshin 默认 `SpindleAdapter.Genshin.dll` |
| `modsDir` | 否 | 默认 `runtimeDir\mods` |
| `configDir` | 否 | 默认 `runtimeDir\config` |
| `logDir` | 否 | 默认 `runtimeDir\logs` |
| `mappingDir` | 否 | 映射根目录；Runtime 先找 `mappingDir\<gameId>\<gameVersion>\` 精确版本，缺失/失效时按数字版本从新到旧回退同级目录，并加载 `core.json` 及可选 `spindle.map` |
| `resultPath` | 否 | 默认与请求同目录的 `launch.result.json` |
| `timeoutMs` | 否 | 注入与初始化总超时，默认 30000 ms，范围 1000–300000 |

相对路径按请求文件所在目录解析。

`launch.result.json` 关键字段：`ok`、`status`、`stage`、`statusCode`、`message`、`pid`、`adapter`、`mods`（加载顺序）、`loadedMods`、`resumed`、`targetTerminated`。

## 5. 错误码速查

| 码 | 含义 | 常见阶段 |
|---|---|---|
| 0 | 成功 | `ready` |
| 1 | 参数错误 | `parse_request` |
| 2 | 状态错误 | `runtime_init` |
| 3 | 未找到 | 目标 exe / Runtime DLL / 导出 / 映射目标 |
| 4 | 冲突 | 保留目标被 Mod 尝试 hook |
| 5 | 不支持 | 不支持的 ABI 或操作 |
| 6 | 未实现 | 尚未接入的可选能力 |
| 7 | IO 错误 | 请求、Adapter、Mod、清单读取或加载失败 |
| 8 | JSON 解析错误 | 请求、映射、清单或结果解析失败 |
| 9 | ABI 不匹配 | Adapter/Mod ABI 校验失败 |
| 10 | 游戏版本不匹配 | 精确映射/回退候选均未通过 `gameId/gameVersion`/模块/PE 身份校验，或 Adapter 与请求的 `gameId/gameVersion` 不一致 |
| 11 | 映射错误 | 精确映射及回退候选均无效、schemaVersion 非 2、含 `rva`，或特征匹配 0 处/多处（歧义） |
| 12 | prologue 不匹配 | 特征已唯一定位，但起始字节与 prologue 不一致；目标未恢复并终止 |
| 13 | Hook 失败 | MinHook 创建/启用失败 |
| 14 | 注入失败 | 进程创建、远程线程、远程加载或参数写入失败 |
| 15 | 超时 | 远程加载或初始化超过 `timeoutMs` |
| 16 | Mod 清单错误 | `spindle.mod.json` 非法 |
| 17 | 依赖错误 | 缺失 Mod 依赖、循环依赖，或版本不匹配的 Mod 尝试 `hook_attach`；单纯的版本约束不满足只记 WARN |

## 6. 目录隔离原则

- `D:\Program Files\miHoYo Launcher\games\Genshin Impact Game` 下不写入任何文件；Injector 只读该目录的 `YuanShen.exe` 并启动它。
- 所有 hook 在进程内由 `SpindleRuntime` 内部的 MinHook 临时改写代码页，不落盘、不修改 exe/dll 文件；随包 Mod 只通过 Spindle Mod API 安装 Hook，不自行链接 MinHook 或改写代码页。
- Runtime、映射、Mod 和日志全部来自 `dist` 或请求指定目录。
- `research/` 是私有研究资料，绝不上传 GitHub；`.gitignore`、`.githooks/pre-commit`、`tests/repo-hygiene.test.mjs` 与打包脚本共同阻止其进入提交/发布包。

## 7. 清理运行状态

Injector 在初始化失败或超时时会调用 `TerminateProcess`，不会恢复挂起的游戏进程。正常启动后退出游戏即可；进程退出时操作系统回收注入的 DLL 与代码页修改，磁盘文件保持不变。
