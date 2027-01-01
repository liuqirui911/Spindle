# Spindle 维护与更新手册

> 最后更新：2026-12-27（默认配置内嵌 DLL、启动自动初始化、真机验证与重新打包）  
> 适用基线：Spindle 0.1.0 / Genshin Impact 7.3.0 x64 / 四个随包 Mod  
> 面向读者：后续维护者、贡献者、发布打包人员

本文是仓库的公共维护入口：记录**当前进度、具体实现方法、验证方法、版本更新流程、协作边界**。  
私有研究资料（游戏拆解、dump、分析脚本、特征推导过程）只放在本地 `research/`，**绝不上传 GitHub**；规则与执行方式见第 2 节。更细的模块文档见 [ARCHITECTURE.md](ARCHITECTURE.md)、[RUNBOOK.md](RUNBOOK.md)、[MODDING.md](MODDING.md)、[SPINDLE_MAP.md](SPINDLE_MAP.md)、[UNLOCK_PORT.md](UNLOCK_PORT.md)。

## 1. 当前进度（2026-12-27 验收）

### 1.1 已交付能力

| 模块 | 当前状态 | 入口 |
|---|---|---|
| Spindle Launcher | 原生 Win32/GDI+ 无边框注入小窗：定位游戏/手选 exe、完整包检查、`launch.request.json`、8 阶段进度、成功淡出、失败 Retry；Profiles / 在线更新留待后续 | [launcher/main.cpp](../src/Spindle.Runtime/launcher/main.cpp) |
| Spindle Injector | 提权、`CREATE_SUSPENDED`、远程 `LoadLibraryW` + `SpindleRuntimeInitialize`、可选 `--progress`；失败/超时终止挂起进程 | [injector/main.cpp](../src/Spindle.Runtime/injector/main.cpp) |
| Spindle Runtime Core | Adapter/Mod 生命周期、依赖拓扑、事件总线、Mod API、schemaVersion 2 特征映射、`spindle.map` mmap 符号索引、Hook 链、D3D11/GDI+ Loader UI、多消息 Toast 堆栈、UID 隐藏 | [core/runtime.cpp](../src/Spindle.Runtime/core/runtime.cpp) |
| Genshin Adapter | 7.3.0 映射加载/校验、`GameManager.Update` 帧钩子、`genshin:*` 事件、`genshin.fps_setting.target` 等宿主服务 | [adapters/genshin/adapter.cpp](../src/Spindle.Runtime/adapters/genshin/adapter.cpp) |
| Mod API | C ABI 函数表；包含 `hook_attach` / `hook_attach_instruction` / `hook_attach_api`、符号解析、事件、日志、Toast 事件、Loader UI schema 事件 | [mod-api/include/spindle/spindle.h](../src/Spindle.Runtime/mod-api/include/spindle/spindle.h) |
| `fps_unlock` | 目标帧率解锁（Application/Genshin/VSync 三层）、FOV 覆写（`fov_limit_check`）、取消大招 EventCamera 特写（默认关） | [mods/fps_unlock](../src/Spindle.Runtime/mods/fps_unlock/fps_unlock.cpp) |
| `freecam` | 类 MC 自由相机：END 开关（Toggle/Hold）、WASD/Space/Shift/Ctrl、鼠标/方向键、输入隔离、退出恢复相机 | [mods/freecam](../src/Spindle.Runtime/mods/freecam/freecam.cpp) |
| `team_switch_skip` | 跳过“正在读取队伍信息…”读条，直接进入队伍配置页 | [mods/team_switch_skip](../src/Spindle.Runtime/mods/team_switch_skip/team_switch_skip.cpp) |
| `unlock` | 7.3.0 unlock 扩展功能集（46 项配置，含反和谐/资源替换）；**38 个逻辑 Hook 全部经 Spindle API**，无本地 MinHook、无汇编源、无代码页补丁、无本地特征扫描；字段值优先从已映射锚点指令解码，剩余结构化偏移保留于 `Patterns.h`（见 UNLOCK_PORT §2.6） | [mods/unlock/unlock_main.cpp](../src/Spindle.Runtime/mods/unlock/unlock_main.cpp) |
| Loader UI | 四页（帧率·视野·大招 / 解锁·扩展 / 自由相机 / 加载器）；默认 PAUSE，Ctrl+Home 兜底；缩放 65–100%；Toast 右下角最多 4 张，自下而上展开、逐条滑出、重复计数 | [core/overlay_ui.cpp](../src/Spindle.Runtime/core/overlay_ui.cpp) |
| 默认配置内嵌/初始化 | `loader_ui.txt` 与三个带配置页 Mod 的默认配置在构建期以 RCDATA 200 编入 Runtime/Mod DLL；启动时仅当文件缺失才创建目录并写出模板，已有文件逐字节保留；Launcher / Start-Spindle 预检不再要求配置文件存在 | [common/default_config.hpp](../src/Spindle.Runtime/common/default_config.hpp) |
| 映射与符号索引 | `core.json`：131 个目标唯一特征匹配、92 个 prologue 校验；`spindle.map`：1,316,303 条记录、85,717,464 字节；unlock 目标 ID 规范与 6 组兼容别名见 §4.2 | [mappings/genshin/7.3.0](../mappings/genshin/7.3.0/core.json) |

### 1.2 Hook 引擎边界（固定约定）

- **MinHook 允许使用**，但只由 `SpindleRuntime` 内部静态链接 `third_party/minhook`（CMake 目标 `spindle_minhook`）统一持有；MinHook 是唯一物理 Hook 引擎。
- **随包第一方 Mod**（`fps_unlock` / `team_switch_skip` / `freecam` / `unlock`）只链接 `spindle_mod_api`，不链接、不 include、不直接调用 MinHook。所有 Hook 经 Mod API，由 Runtime 做映射/prologue 校验、目标冲突检测、链式转发、启停和卸载。
- **第三方 Mod** 可以自带 MinHook；这不在静态门禁范围内，但不会获得 Runtime 的映射校验、冲突检测和统一 Hook 生命周期管理。
- 详细规则与 API 示例见 [MODDING.md](MODDING.md) §Hook 与 [UNLOCK_PORT.md](UNLOCK_PORT.md)。

### 1.3 验收记录

> 本节记录 2026-12-27 **默认配置内嵌 DLL、启动自动初始化、真机验证与重新打包**的验收实际输出（`tests/*`、`tools/verify-core-signatures.mjs`、`tools/query-spindle-map.mjs --verify`、`tools/package-release.ps1`）。离线验收后另做 17:59–18:02 真机注入（pid 43620 / 11836 / 39048）；表末保留 16:03–16:04 的历史真机记录。后续改代码/映射后重新运行并更新本节与发布包 SHA-256。

| 检查 | 命令 | 结果 |
|---|---|---|
| Release 构建 | `cmake --build build\runtime --config Release --parallel` | 通过；生成内嵌资源（RCDATA 200）并更新 `dist`（SpindleRuntime.dll 1,278,464 字节；fps_unlock.dll 210,432；freecam.dll 250,880；unlock.dll 408,576；SpindleLauncher.exe 374,272） |
| Dummy 注入/M2/M5 smoke | `powershell.exe -NoProfile -ExecutionPolicy Bypass -File tests\smoke.ps1` | `CONFIG DEFAULTS TEST PASS: 4 embedded resources match templates; 3 mods create missing configs and preserve existing files`；`SMOKE PASS: ... mod version warning/passive load/hook rejection/missing dependency, embedded default config seeding`；覆盖 M1 `loader_ui.txt` 缺失自动生成/已有哨兵保留、四个 DLL 内嵌模板逐字节一致、三个 Mod `spindle_main` 建目录写默认与不覆盖已有配置、映射回退等既有路径 |
| Launcher UI | `powershell.exe -NoProfile -ExecutionPolicy Bypass -File tests\launcher-ui.test.ps1` | `LAUNCHER UI TEST PASS` |
| 符号索引生成/查询 | `node tests\spindle-map.test.mjs` | `SPINDLE MAP TEST PASS` |
| UI schema | `node tests\ui-schema.test.mjs` | `UI SCHEMA TEST PASS: 3 mod schemas, 56 fields (fps_unlock + freecam + unlock), defaults, release-template configs and staged dist copies verified` |
| unlock API 静态门禁 | `node tests\unlock-api.test.mjs` | `UNLOCK API TEST PASS: 48 unlock sources, 51 bundled mod sources, 37 mapped hook/instruction targets with prologues, 98 Game73/Unity TargetRefs ...`；含 98 个 unlock 目标 ID 规范、legacy 清单、`note`、6 组旧 ID alias 及 alias 冲突校验 |
| 仓库卫生/研究资料隔离 | `node tests\repo-hygiene.test.mjs` | `REPO HYGIENE TEST PASS` |
| 偏移抽取 | `node tests\unlock-offset-extractor.test.mjs`；`python tools\extract-unlock-offsets.py --check --json out\unlock-offsets-report.json` | `UNLOCK OFFSET EXTRACTOR TEST PASS ... full extraction verified`；`SELF TEST PASS: 131 targets, 92 prologues, 21/21 anchor fields, 11/11 required binary rules, 18/18 dump-layout rules, 2 needs-anchor` |
| 7.3.0 特征扫描 | `node tools\verify-core-signatures.mjs` | `SIGNATURE VERIFY PASS: 131 targets unique, 92 prologues verified` |
| 全量符号索引校验 | `node tools\query-spindle-map.mjs --verify` | `VERIFY PASS`（1,316,303 records, sha256 `5b4700b7...3babea19a6c`）；map 因 targets.json 更新已重新生成 |
| 便携包 | `powershell.exe -NoProfile -ExecutionPolicy Bypass -File tools\package-release.ps1 -GameDir "<游戏目录>"` | **32,448,253 字节（30.95 MiB）**；SHA-256 `5a722d7d4d3fec671a01cfbe2394546ea42c949f24fd3e300ded3f9975661743`；29/29 解压逐文件 SHA-256 校验通过；`Start-Spindle.ps1 -CheckOnly` **18** 个必需文件 OK（配置不再列为必需）；另以删除 `config\` 的解压副本验证 `-CheckOnly` 仍返回 `CHECK OK` |
| 真机注入（默认配置缺失/保留，2026-12-27 17:59–18:02，pid 43620 / 11836 / 39048） | 删除 `dist\config` 后运行 `tools\launch-genshin.ps1`；写入哨兵后再次注入；再次删除 `config` 后用 `dist\SpindleLauncher.exe -GameDir "<游戏目录>"` 走完整 GUI 路径 | 三次均 `ok=true`、4 Mod、131 targets/92 prologues；43620 与 39048 各输出 4 条 `created default config`，4 份文件与 `tools\release-template\config` 模板逐字节一致，`overlay` 采用 `scale=85%` / `hide_uid=0`、`fps_unlock` 采用 `target=120` / `fov=45.00`；11836 无创建日志，带 `# live-preserve-sentinel` 的 4 份文件 SHA-256、mtime 与哨兵逐字节保留；三次会话日志均 0 WARN / 0 ERROR / 0 FAILED，Launcher pid 15324 exit 0；测试后关闭游戏并恢复测试前 `dist\config` 备份，无残留进程 |
| 历史真机注入（字段锚点改造复核，2026-12-27 16:03–16:04，pid 16624） | `powershell.exe -NoProfile -File tools\launch-genshin.ps1` | 当轮 135 targets/95 prologues、4 Mod、`unlock: enabled 38 hooks through Spindle API`、`Hooks::Init=ok`；该会话 319 行日志 0 WARN/0 ERROR/0 FAILED；标题页启动/初始化验证通过，世界内功能沿用 `UNLOCK_PORT.md` §5.2 历史记录 |

**本次发布包**：`build/share/Spindle-Genshin-7.3.0.zip`（32,448,253 字节，SHA-256 `5a722d7d4d3fec671a01cfbe2394546ea42c949f24fd3e300ded3f9975661743`；与 `.zip.sha256` 一致）。本轮把 `tools/release-template/config` 的 4 份默认配置通过 CMake `spindle_embed_default_config` 以 RCDATA 200 编入 `SpindleRuntime.dll` / `fps_unlock.dll` / `freecam.dll` / `unlock.dll`，并在 Runtime 初始化与各 Mod `spindle_main` 中增加“缺失才创建”的种子逻辑；已有文件（含哨兵/用户内容）逐字节保留。Launcher 与 `Start-Spindle.ps1` 预检移除 `config\**` 必需项；`tests/smoke.ps1` 增加内嵌资源与自动初始化回归、`tests/ui-schema.test.mjs` 增加 release-template 配置与 UI 默认值一致性校验。发布包仍附干净配置副本供直接查看/编辑，包内文件数保持 29。17:59–18:02 已真机验证 config 缺失自动创建、已有配置逐字节保留及 Launcher GUI 完整路径（详见 [RUNBOOK.md](RUNBOOK.md) 的 Loader UI 实测记录）；历史世界内截图与记录见 `UNLOCK_PORT.md` §5.2。

### 1.4 当前已知边界与下一步

1. **映射跨版本回退（已实现）**：Runtime 先使用 `<gameId>/<gameVersion>` 的精确映射；精确 `core.json` 或 `spindle.map` 缺失/校验失败时，按数字版本号从新到旧尝试同级版本目录并记录 `[WARN] mapping fallback` / `[WARN] spindle.map fallback`。`core.json` 回退仍必须通过目标特征扫描与 prologue 校验，map 回退仍必须通过版本/模块名/PE 身份校验；官方包保持精确 7.3.0 路径，不依赖回退。
2. **Mod 跨版本依赖契约**：随包 Mod 仍声明 `genshin 7.3.*`；后续应改为稳定 Adapter API/能力版本，Adapter 用映射吸收游戏版本差异。
3. **映射裁剪/分层**：`core.json` 目前 131 个目标，包含 unlock/诊断目标；后续可拆分为“启动必需目标”和“按 Mod 需求目标”，减少游戏更新时的失败面。
4. **更多负路径测试**：manifest 非法/循环依赖、Hook 启停/移除恢复、Injector 超时、结果文件写入失败等。
5. **Mod 生命周期**：可选卸载回调与 shutdown 顺序约定；当前卸载前统一移除全部 Hook。
6. **Injector 进阶能力**：attach 已运行进程、阶段级超时、结果文件失败处理。
7. **Spindle Launcher 完整版**：Profiles、界面设置持久化、在线更新、诊断页。
8. **unlock 移植边界**：`unlock.txt` 仍由模块自行解析（Mod API 暂无配置读写接口）；已有映射锚点指令内的字段已改为运行时解码（14 个字段锚点模式保持 `??` 通配），剩余结构化常量已用 7.3.0 `dump.cs` 的字段布局核对：`layoutRules` 18/18 验证 `MaximumFields`、相机输入/输出字段、`DomainMap` 的 scene/transition/dungeon 对象字段与 `UpdateInnerTarget` 的 0x88/0x94/0x9C（详见 [UNLOCK_PORT.md](UNLOCK_PORT.md) §2.6）；仅 `CameraTweaks.InputModeField` 与 `DomainMap.ModuleTransitionSlot` 两个原生容器槽位仍为 `needsAnchor`。上下文阈值 Hook 保存 GPR/RFLAGS/XMM0–5/MXCSR，未保存 AVX/YMM 高位（当前 3 个目标已核对为纯 GPR/SSE 路径）；40+ 项功能与反和谐渲染效果仍以逐项真机操作为准。离线工具 `tools/extract-unlock-offsets.py` 可自动校验 21 个锚点字段、11 项必需二进制规则和 18 项 dump 布局规则（[UNLOCK_PORT.md](UNLOCK_PORT.md) §2.7）。
9. **fps_unlock 动态切换**：当前配置文件热重载已支持 target/FOV/disable_burst_anim；如需更细的运行时策略再扩展。

更完整的历史验证记录见 [RUNBOOK.md](RUNBOOK.md) 与 [UNLOCK_PORT.md](UNLOCK_PORT.md)。

## 2. 目录与资产边界

| 路径 | 是否进 Git/GitHub | 说明 |
|---|---|---|
| `src/`、`mappings/`、`docs/`、`tests/`、`tools/`、`third_party/`、`README.md` | 是 | 可公开的源码、映射、文档、测试、工具和第三方许可 |
| `build/`、`out/`、`dist/` | 否（已忽略） | 可重建产物、运行日志、截图、临时验证文件 |
| `research/` 及 AI 指导文件 | **绝对否** | **私有研究资料与本地 AI 指导文件**：游戏拆解、dump、分析脚本、特征推导、`targets.json` 源表，以及 `AGENTS.md`、`CLAUDE.md`、`GEMINI.md` 等 AI 指导文件。只允许本地保存或**私下分发**，绝不上传 GitHub（包括公开/私有仓库、Gist、Issue、PR、Release 附件） |
| `*.obj`、`*.pdb`、`*.ilk`、`_report_inspect/` | 否（已忽略） | 本地中间文件/诊断报告 |
| `D:\Spindle-Mods`（仓库外） | 否 | 只保存可部署 Mod 二进制包（`mods\<id>\`）、第三方 Mod 转换/清单/索引生成脚本（`scripts\*.ps1`）与启动器索引 `index.json`；源码与构建系统留在主仓库 |

### 2.1 research 隔离的强制手段

1. [`.gitignore`](../.gitignore) 使用整目录规则 `/research/`（旧的仅忽略 `research/genshin-7.3.0/` 已删除）。
2. [`.githooks/pre-commit`](../.githooks/pre-commit) 阻止提交 `research/`、`out/`、`build/`、`dist/` 及 `.obj/.pdb/.ilk`；即使执行了 `git add -f research/...`，提交也会被拒绝。
3. [`tests/repo-hygiene.test.mjs`](../tests/repo-hygiene.test.mjs) 检查忽略规则、已跟踪路径、pre-commit 与打包脚本，并作为回归测试运行。
4. [`tools/package-release.ps1`](../tools/package-release.ps1) 在发布暂存目录和最终 zip 中检查 `research/` 路径，发现即中止打包并删除泄漏 zip。
5. 发布包只从 `dist/`（当前构建产物）与 `tools/release-template/` 组装，不读取 `research/`。

首次检出后启用钩子：

```powershell
git config core.hooksPath .githooks
```

注意：

- 不要用 `git add -f research`；不要把 `research/` 的任何文件复制进 `docs/`、`tools/release-template/`、`dist/` 或 issue/PR 文本。
- 私下分发研究资料时，单独打包 `research/`（或其中子集）走可信私密渠道，不要通过 GitHub 的任何功能分发。
- 公开维护所需的信息写进 `docs/` 与源码注释；私有 `research/` 仅作为本地辅助，GitHub 上的维护者不应依赖它才能构建/测试/发布。
- 本文档是公开协作入口；面向 AI 的指导文件统一放在本地 `research/` 下并由 `.gitignore` 与提交前钩子隔离，不作为公开交付物。

## 3. 常用命令

> 下方命令统一使用 Windows 自带的 `powershell.exe`（Windows PowerShell 5.1）；如已安装 PowerShell 7，可以把 `powershell.exe -NoProfile -ExecutionPolicy Bypass` 换成 `pwsh`。Node.js 用于映射生成、查询和静态测试。

### 3.1 构建

```powershell
$cmake = 'C:\Program Files (x86)\Microsoft Visual Studio\18\BuildTools\Common7\IDE\CommonExtensions\Microsoft\CMake\CMake\bin\cmake.exe'
& $cmake -S D:\Spindle\src\Spindle.Runtime -B D:\Spindle\build\runtime -A x64
& $cmake --build D:\Spindle\build\runtime --config Release --parallel
```

构建会自动整理 `dist/`：`SpindleLauncher.exe`、`bin/`、`adapters/genshin/`、四个 `mods`、`mappings/genshin/7.3.0/`、默认 `config/` 与 `logs/`。不要手工修改 `dist/` 里的二进制来“修 bug”；改 `src/` 后重新构建。

### 3.2 回归测试（无需启动游戏）

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File tests\smoke.ps1
powershell.exe -NoProfile -ExecutionPolicy Bypass -File tests\launcher-ui.test.ps1
node tests\spindle-map.test.mjs
node tests\ui-schema.test.mjs
node tests\unlock-api.test.mjs
node tests\repo-hygiene.test.mjs
node tests\unlock-offset-extractor.test.mjs
node tools\verify-core-signatures.mjs
node tools\query-spindle-map.mjs --verify
# 偏移抽取自测：需要 Python 3.10+、pefile、capstone 和 YuanShen.exe
python tools\extract-unlock-offsets.py --check --json out\unlock-offsets-report.json
```

期望末行/关键输出：

```text
CONFIG DEFAULTS TEST PASS: 4 embedded resources match templates; 3 mods create missing configs and preserve existing files
SMOKE PASS: M1 injection, M2 signature-scanned hook chain, ..., embedded default config seeding
LAUNCHER UI TEST PASS: GUI subsystem window, four GDI+ render states, Retry button
SPINDLE MAP TEST PASS: deterministic generation, checksum, ...
UI SCHEMA TEST PASS: 3 mod schemas, 56 fields (fps_unlock + freecam + unlock), defaults, release-template configs and staged dist copies verified
UNLOCK API TEST PASS: 48 unlock sources, 51 bundled mod sources, ...
REPO HYGIENE TEST PASS: research/ ignored and guarded ...
UNLOCK OFFSET EXTRACTOR TEST PASS: spec and Patterns.h coverage verified; full extraction verified
SELF TEST PASS: 131 targets, 92 prologues, 21/21 anchor fields, 11/11 required binary rules, 18/18 dump-layout rules, 2 needs-anchor
SIGNATURE VERIFY PASS: 131 targets unique, 92 prologues verified
VERIFY PASS: { ... "records": 1316303, "coreTargets": 131 ... }
```

`ui-schema.test.mjs` 与 `launcher-ui.test.ps1` 依赖刚构建的 `dist/`；改完 `spindle.ui.json`、发布模板配置或 UI 代码后先重新构建。`smoke.ps1` 内置的 `SpindleTestConfigDefaults.exe` 直接检查四个 DLL 的 RCDATA 200 与 `tools\release-template\config` 模板逐字节一致，并调用三个配置 Mod 的 `spindle_main` 验证自动创建与不覆盖已有文件。`unlock-api.test.mjs` 是静态门禁，不要求先构建；改 Hook/映射/Mod 链接必须跑它。

`unlock-offset-extractor.test.mjs` 在没有 Python、`pefile`/`capstone` 或 `YuanShen.exe` 时只跳过二进制抽取段，仍执行规则/映射/`Patterns.h` 覆盖检查；`extract-unlock-offsets.py --validate-spec` 同样不依赖二进制或第三方 Python 包。完整 `--check` 和 `--json` 用法、状态定义及 7.3.0 实测结果见 [UNLOCK_PORT.md](UNLOCK_PORT.md) §2.7。

### 3.3 打包与校验

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File tools\package-release.ps1 `
  -GameDir "D:\Program Files\miHoYo Launcher\games\Genshin Impact Game"
```

输出：

- `build\share\Spindle-Genshin-7.3.0\`（暂存目录，含 `VERSION.txt`、`SHA256SUMS.txt`）
- `build\share\Spindle-Genshin-7.3.0.zip` 与 `.sha256`
- 脚本会校验 `spindle.map` 旁路校验和、生成逐文件 `SHA256SUMS.txt`、解压 zip 逐文件复核 SHA-256、运行解压副本的 `Start-Spindle.ps1 -CheckOnly`，并检查暂存与 zip 中不含 `research/` 路径。

### 3.4 真机启动

```powershell
powershell.exe -NoProfile -ExecutionPolicy Bypass -File tools\launch-genshin.ps1
# 或双击 dist\SpindleLauncher.exe
```

运行证据位于 `dist\logs\launcher.log`、`dist\logs\spindle-loader.log`、`dist\out\launch.result.json`。真机测试后确认没有残留的 `YuanShen.exe` / `SpindleInjector.exe` 进程；测试用配置应恢复默认，避免把个人按键/开关状态带入发布包（发布包配置来自 `tools/release-template/config`，不复用 `dist\config` 的运行态）。

## 4. 具体实现方法（改哪里、为什么这样设计）

### 4.1 Runtime Hook 管理器

核心文件：[core/runtime.cpp](../src/Spindle.Runtime/core/runtime.cpp)、[core/context_thunk.hpp](../src/Spindle.Runtime/core/context_thunk.hpp)、[mod-api/include/spindle/spindle.h](../src/Spindle.Runtime/mod-api/include/spindle/spindle.h)。

- **两层 Hook 模型**：每个物理目标（目标地址或 API 函数）对应一个物理 Hook 与一个由 logic node 组成的链；`hook_attach` 追加节点，priority 降序转发，每个节点的 `out_original` 指向下一个节点/原 trampoline。Runtime 用 MinHook 只创建物理入口/跳板，逻辑节点通过 head stub 间接寻址，因此可动态启停和链式组合。
- **指令级上下文 Hook**：`hook_attach_instruction` 适用于函数入口或函数中间指令点，回调签名为 `uintptr_t(*)(SpindleCpuContext*)`。Runtime 在 MinHook 改写目标字节**之前**用 HDE 解码目标前 5 字节覆盖的完整指令长度，得到 `resume_address`，因此目标必须具有唯一映射与非空 prologue。生成的入口 thunk 保存 GPR、RFLAGS、XMM0–5、MXCSR 后调用回调；回调返回 `ctx->original`（继续原函数/下一节点）或 `ctx->resume_address` / 自定义地址。回调必须快速、无 C++ 异常；高频点不要日志或分配。当前仅保存 GPR/SSE 状态，未保存 AVX/YMM 高位；新增目标必须核对指令/ABI 只使用已保存状态。
- **API Hook**：`hook_attach_api(module, function, detour, &original, ...)` 在已加载模块中 `GetProcAddress` 后走同一物理 Hook 路径（如 `user32.dll!SetCursor`）。
- **生命周期**：`hook_enable` / `hook_disable` 切换节点；`hook_remove` 从链摘除后把节点 thunk/original stub 放入 retired 列表延迟释放，物理 Hook 与 trampoline 保留到 Runtime 关闭，避免并发线程仍在执行时 UAF。Shutdown 检查 MinHook 卸载返回码，失败保留映射并记录 ERROR。初始化阶段（进程仍挂起）完成链拓扑；运行期只切配置/原子开关，不在游戏线程重建链。
- **Mod 上下文与 API 版本**：Runtime 校验 `context == &ModRecord::context` 指针同一性以及 struct_size/ABI/API；`SpindleApi` 只能尾部追加字段。Mod 读取新 API 成员前用 `SPINDLE_API_HAS(api, member)` 按 `struct_size` 探测，旧 Runtime 安全返回 false。
- **Mod 版本约束**：版本不满足只记 WARN 并标记 `hook_attach disabled`，非 Hook API 可用；该 Mod 在 `spindle_main` 期间调用 `hook_attach` 返回 17 并终止初始化；缺失依赖/重复 ID/循环依赖/非法 manifest 仍为硬错误。
- **第一方 Mod 约束**：四个随包 Mod 只链接 `spindle_mod_api`，不直接链接 `spindle_minhook`；`unlock` 的全部 38 个逻辑 Hook 经 [unlock_bridge.h](../src/Spindle.Runtime/mods/unlock/unlock_bridge.h) 进入 Mod API，禁止在 Mod 内恢复本地 MinHook 或机器码补丁。

### 4.2 映射与符号索引（7.3.0）

- `mappings/genshin/7.3.0/core.json`：`schemaVersion 2`，每个目标只允许 `id`、`scan.pattern`（固定字节 + `??` 通配）、可选 `prologue`、语义元数据；**禁止硬编码 `rva`**。Runtime 扫描 `YuanShen.exe` 可执行节、要求唯一匹配、解析 `direct`/`rip` 地址、校验 pe 映像范围，再校验 prologue。失败码：11（0 处/多处匹配，或 schemaVersion 2 中带 rva）、12（prologue 不匹配）。当前 131 个目标 / 92 个 prologue；`unlock` 使用的 37 个游戏内 hook/instruction 目标全部有 prologue。另有 14 个字段锚点的 `scan.pattern` 将字段位移字节通配，由 unlock 在运行时通过 `Scanner::ReadU8/ReadU32` 解码并校验（见 UNLOCK_PORT §2.6）；`tests/unlock-api.test.mjs` 强制保持通配。
- 目标 ID 约定：新 Genshin unlock 目标使用 `unlock.genshin.<subsystem>.<snake_case>`，新 Unity 目标使用 `unlock.unity.<class>.<member>`；存量 92 个 ID 冻结在 `tools/unlock-id-legacy.json`（不得新增），6 个可读性改名的旧 ID 保留为 `aliases`，全部 `unlock.*` 目标必须带 `note`，由 `tests/unlock-api.test.mjs` 强制校验。
- `mappings/genshin/7.3.0/spindle.map`：v5 dump 的紧凑`resolve_symbol`索引（1,316,303 条方法记录，1,316,303 scripts，584,280 泛型挂接，85,717,464 字节；当前 SHA-256 `5b4700b79d1aa40c31480cde5fdaeafd8168d80f4e09cdf3710335babea19a6c`）。运行时 mmap 并校验双通道校验和、gameId/gameVersion、模块名与 PE 身份；`core.json` 优先，map 仅用于非 Hook 的符号解析。`spindle.map` 是版本快照，游戏更新后须重新生成；**不参与 `hook_attach`**。格式见 [SPINDLE_MAP.md](SPINDLE_MAP.md)。
- 映射跨版本回退：`<mappingDir>/<gameId>/<gameVersion>/core.json` 或 `spindle.map` 缺失/失效时，Runtime 枚举同游戏目录下名称符合 `数字[.数字...]` 的版本目录，按数字版本从新到旧尝试（`10.0.0 > 2.0.0`；非数字目录只允许作为精确请求版本）。精确版本优先；选用非精确版本时记录 `[WARN] mapping fallback: ...` / `[WARN] spindle.map fallback: ...`，并打印实际加载版本。回退 `core.json` 的 `gameVersion` 必须等于目录名；精确 `core.json` 缺失且没有可用回退时沿用 WARN 并继续，精确 core 存在但所有候选失败时代码 10/11/12 返回原错误；map 按“已加载 core 版本 → 请求版本 → 最新版本”顺序尝试，精确 map 存在但全部失败时保留硬失败，精确 map 缺失且回退 map 不可用时 WARN 并继续禁用全量索引。Launcher 预检与 `Start-Spindle.ps1 -CheckOnly` 通过枚举数字版本目录发现回退映射，不再写死 7.3.0 路径。
- 字段偏移抽取：`tools/extract-unlock-offsets.py` + `tools/unlock-offset-rules.json` 根据已映射锚点函数恢复结构化偏移（锚点字段读取、寄存器来源跟踪、`displacement`/`candidate_set`/`max_access_extent`/`call_return_bias`/`shared_rip` 规则、link/byte 校验），并在 `--dump` 指向的 rebuild_v5 `dump.cs` 存在时按字段顺序/类型计算 `layoutRules` 偏移（当前 18 项）。二进制/锚点部分不依赖 `research/`；不参与运行时，只生成候选与证据报告；仅两个原生容器槽位列为 `needsAnchor`。`research/genshin-7.3.0/analysis/tools/` 已镜像原分析目录的 Il2CppDumper/巡检工具，`dump.cs` 位于 `research/genshin-7.3.0/analysis/rebuild_v5/dump/dump.cs`。详细说明见 [UNLOCK_PORT.md](UNLOCK_PORT.md) §2.7。
- 生成/验证链：
  1. 私有研究区维护 `targets.json` 与 `unlock-game73-targets.json` 目标源表；
  2. `node tools\sync-unlock-targets.mjs` 合并 unlock 目标；
  3. `node tools\generate-core-mapping.mjs` 生成 `core.json`；
  4. `node tools\verify-core-signatures.mjs [--exe <exe>] [--mapping <core.json>]` 校验唯一匹配/prologue；
  5. `node tools\query-spindle-map.mjs --verify` 校验 map；`node tools\query-spindle-map.mjs "Type::Method()"` 查询；
  6. 需要重建 map 时使用 `node tools\generate-spindle-map.mjs --exe <exe>`，输入来自 v5 dump 的 `script.json` / `generic_rvas.tsv`。
- 国际服映射：`mappings/genshin-os/7.3.0/core.json` 与 `spindle.map`，目标模块 `GenshinImpact.exe`（131 targets / 126 prologues；map 1,316,325 条、85,516,616 字节，SHA-256 `26adbe4fe304c25a5f20b3123352758df05ae00d25b7bf4181288efa2b34c0d2`）。Runtime 按主模块名选择 `genshin` / `genshin-os` 命名空间；Launcher 的 `MappingVersionInfo.module` 与 `select_active_mapping` 按当前 exe 选择映射。OS 目标表与生成脚本在私有 `research/genshin-7.3.0-os/`。
- 注意：`core.json` 已纳入版本库，`targets.json` 属于私有研究资料，**不要为了方便把 targets.json 或 dump 数据搬进公开目录**；更新映射时只提交生成的 `core.json`、`spindle.map` 及文档/测试。

### 4.3 各随包 Mod 的实现要点

- [fps_unlock.cpp](../src/Spindle.Runtime/mods/fps_unlock/fps_unlock.cpp)：经 Runtime 映射 Hook `Application.set_targetFrameRate`、`Genshin.SetTargetFrameRate`、`QualitySettings.set_vSyncCount`、`CameraStateMgr::FlushStateData`（FOV）、`EventCamera.HandleEvent`（跳过特写）；配置 `fps_unlock.txt` 热重载；`fov_limit_check` 在 FOV ≤ 30° 时不覆盖；每 2s 采样实际 FPS。
- [freecam.cpp](../src/Spindle.Runtime/mods/freecam/freecam.cpp)：Hook 相机更新与 `FlushStateData`，用四元数/向量驱动自由相机；输入隔离；Loader 打开时触发 `spindle:overlay_visibility` 自动退出并恢复游戏相机；配置 `freecam.txt`，支持 Toggle/Hold。
- [team_switch_skip.cpp](../src/Spindle.Runtime/mods/team_switch_skip/team_switch_skip.cpp)：hook 协程状态机 `MoveNext`，把 `elapsed` 推到 `total`，下一帧完成。
- [unlock_main.cpp](../src/Spindle.Runtime/mods/unlock/unlock_main.cpp)：`spindle_main` 保存上下文/配置目录 → `Config::Load` → `Hooks::Init` 以 disabled 安装全部逻辑 Hook → `EnableAllHooks` → 订阅 `spindle:config_changed` 与 `genshin:frame_end` → `Hooks::Uninit` 逐个 `hook_remove`。34 个 `hook_attach`、3 个 `hook_attach_instruction`（`RegionCompare`、`CheckCanOpenMap`、`CookEntity`）、1 个 `hook_attach_api`（`user32.dll!SetCursor`）。反和谐不再有 `AssetRegion.asm`，区域比较用 C++ `HookRegionCompare(SpindleCpuContext*)` 保留原 `test ecx,ecx` / `je` 语义；自动烹饪/合成/地图改用指令上下文 Hook，不写代码页。字段值从 14 个映射锚点的指令字节解码，死 `Team` 偏移与 6 个未使用映射目标已删除。具体 hook 清单、偏移审计与验证见 [UNLOCK_PORT.md](UNLOCK_PORT.md)。
- **Loader UI / Toast**：[overlay_ui.cpp](../src/Spindle.Runtime/core/overlay_ui.cpp) 在首帧后安装 `IDXGISwapChain::Present/Present1` 钩子，D3D11 + GDI+ 绘制；面板打开时叠加，关闭时走隐藏 D3D 纹理路径；每帧临时取后台缓冲、绘制前后恢复 D3D 状态，避免 `NvPresent64`/ResizeBuffers 冲突。Toast 堆栈：最多 4 张 318×60 卡片，8px 间距，自下而上展开，220ms 入/重排、180ms 出，重复 `title+severity` 刷新计时并显示 `×N`，不同 severity 独立卡片；`spindle:toast` 事件由 Mod 发出。schema 字段与验证见 [MODDING.md](MODDING.md) 与 [ui-schema.test.mjs](../tests/ui-schema.test.mjs)。
- **UID 隐藏**：[uid_hide.cpp](../src/Spindle.Runtime/core/uid_hide.cpp) Hook `UnityEngine.UI.Text::OnPopulateMesh` / `OnDisable`，识别 `TxtUID` 并清空网格；日志打码 UID。目标在 `core.json`，辅助函数 `VertexHelper::Clear` / `Graphic::SetVerticesDirty` 走 map 解析。
- **Injector / Launcher**：[injector/main.cpp](../src/Spindle.Runtime/injector/main.cpp) 负责挂起进程、远程 shellcode 加载、回传 `launch.result.json`；[launcher/main.cpp](../src/Spindle.Runtime/launcher/main.cpp) 只做桌面 UI 与请求文件，不接触 Hook/映射。启动协议、错误码和阶段事件见 [RUNBOOK.md](RUNBOOK.md) §4–§5。

### 4.4 发布与默认配置

- 发布模板在 [tools/release-template](../tools/release-template)；`config/` 下的默认配置由 [package-release.ps1](../tools/package-release.ps1) 复制进 zip 供用户直接编辑，**不使用 `dist\config` 的运行态**。
- 同一组模板在构建期由 [CMakeLists.txt](../src/Spindle.Runtime/CMakeLists.txt) 的 `spindle_embed_default_config` 以 **RCDATA 资源 200** 编译进 DLL：`loader_ui.txt` → `SpindleRuntime.dll`，`fps_unlock.txt` → `fps_unlock.dll`，`freecam.txt` → `freecam.dll`，`unlock.txt` → `unlock.dll`。生成的 `.rc` 位于 `build/runtime/generated/default_config/`，模板文件被登记为 `CMAKE_CONFIGURE_DEPENDS`。
- 运行时初始化：[common/default_config.hpp](../src/Spindle.Runtime/common/default_config.hpp) 的 `spindle::defaults::EnsureConfigFileFromResource` 先检查目标文件；父目录或文件缺失时 `create_directories` + `CREATE_NEW` 写入内嵌模板，已有文件（即使为空/含用户注释）逐字节保留，竞态 `ERROR_FILE_EXISTS` 视为已存在。Runtime 初始化阶段创建缺失的 `config/loader_ui.txt`；`fps_unlock` / `freecam` / `unlock` 在各自 `spindle_main` 进入时创建缺失的 mod 配置。成功写 `created default config <file>` INFO，失败写 WARN（含 Win32 错误码）。
- Launcher 的 `kRequiredFiles` 与 `Start-Spindle.ps1` 的 `$RequiredFiles` 不再包含 `config\**`；删除整个 `config\` 后仍可预检通过并在启动时重建。（`-Fps` 显式覆盖会先生成最小 `target=` 文件，其余字段仍按 Mod 内置默认值生效。）
- 当前默认：`loader_ui.txt`=`toggle=PAUSE, scale=85, hide_uid=0`；`fps_unlock.txt`=`target=120, fov=45, fov_limit_check=1, disable_burst_anim=0`；`unlock.txt` 安全默认（`PreventDetectionPopup=1`、`ResinItem*=1`，其余开关 0；`CameraOffsetKey=F7`/`CraftKey=F12`/`AutoCookKey=F10`/`AutoExpeditionKey=F9`）；`freecam.txt` END/TOGGLE/8.0/3.0/0.12/90/capture_input=1。
- 改默认值时要同时更新：`tools/release-template/config/**`（会重新生成 DLL 内嵌资源）、Mod 源码配置默认值（如 `Config.cpp`）、对应 `spindle.ui.json` 默认值、`tests/ui-schema.test.mjs`（校验模板值与 schema 一致）、`tests/smoke.ps1` 的内嵌配置回归、`README.md`/`RUNBOOK.md`。

### 4.5 换服领域模块（Spindle.GameServer）

- 源码：[src/Spindle.GameServer](../src/Spindle.GameServer/Cargo.toml)（独立 crate，无 Tauri 依赖）；Launcher 命令在 [server_switch.rs](../src/Spindle.Launcher/src-tauri/src/server_switch.rs)，界面在 [ServerView.tsx](../src/Spindle.Launcher/src/views/ServerView.tsx)。
- 边界：换服在游戏启动前由 Launcher 执行，不放进 Runtime、不作为 Mod。Runtime 的注入/映射选择只按主模块名（YuanShen.exe → genshin，GenshinImpact.exe → genshin-os）工作。
- B 服：从官方 getGameChannelSDKs 下载 ZIP，按包内 sdk_pkg_version 校验 72 个文件并写入 `plugin_sdk_version=5.0.4`；切回官服时按 sdk_pkg_version + 遗留路径清理。
- 国际服：getGameBranches + getBuild 取同版本清单，按去 Data 前缀路径比较，以 ChunkDecompressedHashMd5 复用分块，仅下载缺失分块；重建差异文件后重命名 exe/Data 目录并写 config.ini。
- 事务：`<gameDir>/.spindle-server-switch/journal.json` 记录撤销动作，失败或崩溃后下一次预览/切换自动回滚；不要在切换期间启动官方启动器。
- 缓存：`%LOCALAPPDATA%\Spindle\server-cache`（manifests / chunks / sdk），删除后可自动重建。
- 回归：`cargo test --manifest-path src\Spindle.GameServer\Cargo.toml`；联网 live 测试 `live_bili`（约 81 MiB）与 `live_os`（需 `SPINDLE_LIVE_GAME_DIR`，约 263 MiB、hardlink 到 out\ 后切换）默认 `#[ignore]`。
- 变更服务器配置或官方接口时同步 [ARCHITECTURE.md](ARCHITECTURE.md) §10、[RUNBOOK.md](RUNBOOK.md) 与 ServerView 的 i18n 文案。

## 5. 游戏版本更新 / 映射升级 SOP

游戏更新后按此顺序做，任何一步失败都不要带病进真机：

1. **隔离研究资料**：所有新 dump、反汇编、特征推导、对比实验只写进本地 `research/<new-version>/`；确认 `git status` 不出现 `research/` 路径。不要上传 GitHub。
2. **确定新目标与偏移**：以新版本 `YuanShen.exe` 验证每个 Hook 目标的特征唯一性、prologue、指令长度和寄存器/字段偏移；字段锚点模式中的 `??` 字节由运行时代码解码，但仍需逐项确认真实值。映射可解析后先运行 `python tools\extract-unlock-offsets.py --check --verbose --json out\unlock-offsets-report.json`，对照锚点字段、必需二进制规则、18 项 dump 布局规则与 `needsAnchor` 清单（dump 路径可用 `--dump` 覆盖，缺失时布局规则标记 `skipped_no_dump`）；出现 `changed`/`prior_guided` 新候选时按 [UNLOCK_PORT.md](UNLOCK_PORT.md) §2.7 补锚点或调整规则，再更新基线。保留旧版本映射作为对照，不覆盖历史私有资料。
3. **更新映射**：在私有 `targets.json` 增删/修订 `scan.pattern`、prologue、语义目标 ID；新 unlock 目标遵循 `unlock.genshin.<subsystem>.<snake_case>`（Unity 为 `unlock.unity.<class>.<member>`），旧 ID 只进 `aliases`、不扩充 `tools/unlock-id-legacy.json`，每个目标保留非空 `note`；同步 `mods/unlock/Patterns/Game73.h` 的 `TargetRef`（不要保留无引用目标）；生成新的 `mappings/genshin/<ver>/core.json`，确保无硬编码 `rva`；14 个字段锚点继续保留字段字节 `??`，并跑 `tests/unlock-api.test.mjs`。
4. **重建/更新 `spindle.map`**：用匹配版本 v5 dump 生成新 map，校验 header 中 gameVersion/module/PE 身份与旁路 SHA-256；新版本放入 `mappings/genshin/<new-version>/` 后，Runtime 在精确版本缺失/失效时自动回退最新数字版本并记 WARN，但发布前仍应让精确版本通过全部校验，不要依赖回退掩盖失效映射。
5. **调整 Mod/Adapter**：确认 Adapter 的 gameVersion、manifest 依赖、Loader UI schema、`unlock` 配置默认键、字段偏移（Freecam/EventCamera/team_switch_skip 与 unlock 剩余结构化偏移；unlock 的 14 个锚点字段在运行时解码）。涉及 Hook API 变更时只允许尾部追加字段，并更新 `SPINDLE_API_HAS` 使用点与契约测试。
6. **自动验证**：Release 构建 → 第 3.2 节全部测试 → `verify-core-signatures` → `query-spindle-map --verify` → 打包校验。
7. **真机分级验证**：
   - 标题页注入：日志出现 `mapping loaded ... N targets ... M prologues verified`、4 Mod 加载、`Hooks::Init=ok`，无 WARN/ERROR；
   - 进入游戏世界：帧率采样、FOV、Freecam、UID 隐藏、Toast、队伍读条、unlock 关键功能（地图/合成/自动烹饪等）逐项操作；
   - 对照验证配置开关与热重载；恢复默认配置、关闭 UI/Freecam/游戏。
8. **文档与发版**：更新本文档第 1 节、`README.md` 状态/表、`RUNBOOK.md`、`UNLOCK_PORT.md` 相关迁移说明、`VERSION.txt` 生成源（[package-release.ps1](../tools/package-release.ps1)）；重新打 zip 并记录大小/SHA-256。**任何情况下不要把 `research/` 或本地 `out/build/dist` 加进提交。**

## 6. 维护与协作约定

- **写作用域隔离**：Runtime、Adapter、四个 Mod、UI、映射、发布脚本分属不同目录；并行任务尽量不重叠文件。必须修改共享文件（如 `CMakeLists.txt`、`spindle.h`、`README.md`）时先说明预期写入范围，完成后复跑相关回归。
- **构建/打包独占**：同一时刻只允许一个任务运行 cmake 构建/打包/启动游戏；`dist/` 与 `build/share/` 属于共享输出，改完二进制后再跑 UI schema / 打包。
- **不自动提交/推送**：除非用户明确要求，不执行 `git commit` / `git push`；无论何时都不把 `research/` 推送到 GitHub。提交前确认：
  - `git config core.hooksPath .githooks` 已生效（至少 CI/本地运行 `tests/repo-hygiene.test.mjs`）；
  - `git status --short` 中没有 `research/`、`out/`、`build/`、`dist/`、`*.obj`。
- **改 Hook/ABI**：同步修改 `spindle.h`、`runtime.cpp`、必要测试（`tests/unlock-api.test.mjs` / smoke）、`docs/MODDING.md` 与本文档；第一方 Mod 继续只链接 `spindle_mod_api`，MinHook 只留在 Runtime。
- **改映射/目标**：必须提供新 `core.json`、prologue、`verify-core-signatures` 输出；若影响 `spindle.map` header 的 `coreTargets` 或生成输入，重新生成 map 并更新文档哈希。
- **改 UI/schema/默认配置**：同时更新 `spindle.ui.json`、`tests/ui-schema.test.mjs`、发布模板配置和 `README/RUNBOOK`。
- **完成定义（DoD）**：代码/映射/文档改动 + 对应回归通过 + 若影响发布则重新打包并记录 SHA-256 + 更新本文档第 1 节进度（或明确说明本次仅文档变更、无需重新打包）。
- **公开 vs 私有**：可以在公开 `docs/` 描述实现边界和验证结果，但不要把私有 dump 内容、完整特征推导、游戏二进制或 `research/` 文件搬进公开目录；公开仓库的构建/测试/发布不能依赖 `research/` 存在。

## 7. 相关文档索引

- [README.md](../README.md)：项目概览、快速开始、当前状态
- [ARCHITECTURE.md](ARCHITECTURE.md)：模块层级、ABI、启动顺序、渲染实现
- [RUNBOOK.md](RUNBOOK.md)：构建、回归测试、运行、请求契约、错误码、真机记录
- [MODDING.md](MODDING.md)：`spindle.mod.json`、生命周期、Mod API、Hook 规则、`spindle.ui.json`
- [SPINDLE_MAP.md](SPINDLE_MAP.md)：`spindle.map` 格式、生成、查询、校验
- [UNLOCK_PORT.md](UNLOCK_PORT.md)：unlock 38 个 Hook 的迁移方案、API 审计、汇编/补丁清理记录
