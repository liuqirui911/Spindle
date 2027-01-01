# AGENTS.md — Spindle 协作约束

本仓库有多个维护者和多个 Agent 接力开发。开始工作前先读：

1. [docs/MAINTAINERS.md](docs/MAINTAINERS.md)（当前进度、实现方法、版本升级 SOP、协作边界）
2. [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)（模块层级/ABI/启动顺序）
3. [docs/RUNBOOK.md](docs/RUNBOOK.md)（构建/测试/运行/错误码）与 [docs/MODDING.md](docs/MODDING.md)（Mod API/UI schema）
4. 涉及 unlock 时读 [docs/UNLOCK_PORT.md](docs/UNLOCK_PORT.md)

## 硬约束

- **research/ 绝对不上传 GitHub**：只能本地保存或私下分发，不提交、不推送、不放进 Release/Issue/PR/Gist。不要执行 `git add -f research`；提交前启用 `git config core.hooksPath .githooks`。公开维护所需内容写进 `docs/` 和源码。
- `build/`、`out/`、`dist/`、`*.obj/*.pdb/*.ilk` 是本地产物，已忽略；不要提交。发布包只由 `tools/package-release.ps1` 从 `dist/` + `tools/release-template/` 组装，脚本会阻断 `research/` 泄漏。
- **`D:\Spindle-Mods` 是仓库外的二进制/转换脚本目录**：只放可直接部署的 Mod 二进制包（目录形如 `mods\<id>\`，含 DLL、manifest、必要运行时资源和许可证）和第三方 Mod 转换脚本（`scripts\*.ps1`）。`.c/.cpp/.h`、`CMakeLists.txt`、SDK 头、`build/`、`dist/` 等源码或构建产物放主仓库；第一方 Mod 源码在 `src/Spindle.Runtime/mods`，FSR Bridge 宿主源码在 `tools/fsr-bridge-host`。不要从该目录构建或把它当源码仓库。
- **MinHook 边界**：`SpindleRuntime` 内部允许并继续使用 MinHook（唯一物理 Hook 引擎）；四个随包第一方 Mod 只链接 `spindle_mod_api`，必须经 `hook_attach` / `hook_attach_instruction` / `hook_attach_api` 安装 Hook，不直接 include/调用 MinHook。第三方 Mod 不受此限。
- **映射边界**：`core.json`（schemaVersion 2）只保存 `scan.pattern` / prologue / 语义信息，不写死 RVA；`spindle.map` 只用于 `resolve_symbol`，不参与 `hook_attach`。游戏更新后同步更新映射、prologue、测试与文档，不把私有 `targets.json`/dump 搬进公开目录。
- **不自动提交/推送**：除非用户明确要求，不执行 `git commit` / `git push`。提交前确认 `git status --short` 无 `research/`、`out/`、`build/`、`dist/`、`*.obj`。
- **构建/打包/真机互斥**：同一时间只让一个任务占用 `build/`、`dist/` 或启动游戏；共同文件修改后复跑相关回归。真机测试后关闭游戏/注入器并恢复默认配置。
- **修改 Hook/ABI/映射/UI schema/默认配置**：同步更新源码、测试、`docs/MODDING.md`/`docs/RUNBOOK.md`/`docs/MAINTAINERS.md` 及发布模板（如适用）。API 只能在 `SpindleApi` 尾部追加；读取新成员前用 `SPINDLE_API_HAS`。Hook 链拓扑在 Mod 初始化阶段完成，运行期只切配置/原子开关。

## 当前基线快照（2026-12-27）

- Genshin 7.3.0 x64；四个随包 Mod：`fps_unlock`、`freecam`、`team_switch_skip`、`unlock`。
- `core.json`：131 targets / 92 prologues；`spindle.map`：1,316,303 records / 85,717,464 bytes。
- `unlock`：38 个逻辑 Hook（34 `hook_attach` + 3 `hook_attach_instruction` + 1 `hook_attach_api`），无本地 MinHook/汇编/代码页补丁/本地特征扫描。
- 映射回退：精确 `core.json` / `spindle.map` 缺失或校验失败时，Runtime 按数字版本从新到旧回退同级目录并写 `[WARN] mapping fallback` / `[WARN] spindle.map fallback`；回退仍执行特征扫描、prologue 与 PE 身份校验；Launcher 与 `Start-Spindle.ps1` 预检动态发现版本目录，`tests/smoke.ps1` 覆盖缺失与失效回退。
- 默认配置内嵌/播种：`tools/release-template/config` 的 `loader_ui.txt`、`fps_unlock.txt`、`freecam.txt`、`unlock.txt` 由 CMake 以 RCDATA 200 编进 `SpindleRuntime.dll` 与对应 Mod DLL；启动时缺失才创建目录并写出模板，已有文件逐字节保留；Launcher/`Start-Spindle.ps1` 不要求 `config\**` 存在；`tests/smoke.ps1` + `SpindleTestConfigDefaults.exe` 验证 4 个资源与模板一致、3 个 Mod 自动生成且不覆盖用户配置，`tests/ui-schema.test.mjs` 校验模板值与 schema 默认值一致。
- `unlock` 目标 ID：96 个 Game73 目标 = 90 个冻结 `unlock.Game73.*` + 6 个规范 `unlock.genshin.*`（旧 ID 保留在 `aliases`），另有 2 个 `unlock.Unity.*`；98 个 unlock 目标全部带 `note`，冻结清单与命名门禁见 `tools/unlock-id-legacy.json`、`tests/unlock-api.test.mjs` 与 `docs/MAINTAINERS.md` §4.2。
- 每次里程碑更新 `docs/MAINTAINERS.md` 第 1 节，并在最终验收中记录实际测试输出与发布包 SHA-256。

## 常用验证（完整命令与预期输出见 docs/MAINTAINERS.md §3）

```powershell
# Release 构建（CMake 路径见 docs/MAINTAINERS.md）
cmake --build D:\Spindle\build\runtime --config Release --parallel
# 回归（smoke 内含 SpindleTestConfigDefaults 内嵌配置测试）
powershell.exe -NoProfile -ExecutionPolicy Bypass -File tests\smoke.ps1
powershell.exe -NoProfile -ExecutionPolicy Bypass -File tests\launcher-ui.test.ps1
node tests\spindle-map.test.mjs
node tests\ui-schema.test.mjs
node tests\unlock-api.test.mjs
node tests\repo-hygiene.test.mjs
node tests\unlock-offset-extractor.test.mjs
python tools\extract-unlock-offsets.py --check --json out\unlock-offsets-report.json
node tools\verify-core-signatures.mjs
node tools\query-spindle-map.mjs --verify
# 打包（输出 build\share\Spindle-Genshin-7.3.0.zip 与 .sha256）
powershell.exe -NoProfile -ExecutionPolicy Bypass -File tools\package-release.ps1 `
  -GameDir "D:\Program Files\miHoYo Launcher\games\Genshin Impact Game"
```
