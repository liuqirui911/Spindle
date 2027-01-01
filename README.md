<div align="center">
  <img src="assets/logo.png" alt="Spindle" width="112" height="112" />
  <h1>Spindle</h1>
  <p>面向《原神》PC（当前适配 7.3.0 x64）的桌面启动器与原生模组加载器</p>
</div>

启动器本体（`Spindle.Launcher`）、安装器（`Spindle.Installer`）、米游社桥接库（`Spindle.Bridge.Mys`）、换服库（`Spindle.GameServer`）和助手库（`Spindle.Agent`）采用 **MIT** 许可，游戏内运行时（`Spindle.Runtime`）与映射数据（`mappings/`）采用 **GNU AGPL v3.0** 许可，二者通过外部进程与 JSON/配置文件解耦。

> 架构说明、构建运行、模组开发与维护手册请查阅 [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)、[docs/RUNBOOK.md](docs/RUNBOOK.md)、[docs/MODDING.md](docs/MODDING.md) 和 [docs/MAINTAINERS.md](docs/MAINTAINERS.md)。

## 主要功能

- **Spindle Launcher（桌面启动器）**
  - 基于 Tauri v2 + React + TypeScript 构建，提供首页概览、模组配置、米游社账号管理、祈愿抽卡记录分析、诊断与日志、设置以及内置智能助手页面。
  - 支持内置动态视频背景、Bing 每日壁纸、本地自定义图片/视频或文件夹幻灯片、以及官方启动器背景获取（国服 / 国际服）。
  - 支持游戏安装路径全盘极速扫描与多线程下载。
  - 支持 **服务器切换**（国服官服 / B 服 / 国际服）：B 服安装官方渠道 SDK，国际服按 Sophon 清单做分块级差量转换，切换前预览下载量与差异文件，修改采用事务备份并支持失败自动回滚。
  - 集成米游社官方资讯（活动 / 公告 / 资讯）、多账号管理、扫码登录与游戏登录态绑定（免扫码直登），以及祈愿记录查询与统计。
  - 启动游戏时自动衔接注入进度与窗口最小化/退出后恢复。
  - 内置多语言支持（`auto` 自动跟随系统，提供 `zh-CN`、`zh-TW`、`en-US`、`ja-JP`、`ko-KR`、`fr-FR`、`de-DE`、`es-ES`、`ru-RU` 共 9 种语言），与游戏内 Loader UI 双向同步语言设置。
- **Spindle Runtime（游戏内原生 Mod 加载器）**
  - 通过挂起启动与特征扫描（schemaVersion 2 `core.json`，无硬编码 RVA）安全加载适配器与模组；精确版本映射缺失或校验失败时可按数字版本号回退同级目录并记录告警。
  - 内置 D3D11 + GDI+ 游戏内配置界面（**Loader UI**），默认 **PAUSE** 键呼出，**Ctrl + Home** 兜底强制呼出，`Esc` 关闭；支持多语言、65–100% 缩放、数值直输、按键重绑与热重载。
  - 提供右下角多消息 Toast 堆栈、隐藏游戏 UID 开关、软件光标，以及默认配置模板内嵌（缺失时自动生成，已有配置逐字节保留）。
  - 不会向游戏目录写入任何文件，所有修改仅发生在游戏进程内存中。
- **Spindle.Bridge.Mys（米游社协议库）**
  - 纯 Rust 实现，封装官方资讯拉取、DS 签名、Passport 扫码/短信/密码登录、游戏代扫码确认登录、签到与常用 BBS/原神接口，Windows 下支持 DPAPI 加密保存凭证。
- **Spindle.Agent（内置智能助手库）**
  - 纯 Rust 实现，支持多家兼容 LLM（OpenAI Compatible、Anthropic、Gemini、本地 Ollama）流式对话、工具调用审批流、本地公开文档与社区知识检索，以及签到、树脂提醒、抽卡同步等自动化任务。

## 模组（独立分发）

所有发布包（Launcher 与 Runtime）均**不包含任何模组**，也不再分发离线整合包。仓库源码内保留的第一方模组会独立构建并发布至 [Spindle-Genshin/Spindle-Mods](https://github.com/Spindle-Genshin/Spindle-Mods)，用户可在启动器「模组 -> 模组市场」按需安装或更新：

| 模组 | 源码目录 | 功能 |
|---|---|---|
| `fps_unlock` | `src/Spindle.Runtime/mods/fps_unlock/` | 解除帧率限制（30–360 FPS）、垂直视野角度（FOV 20–120°）、广角特殊视角修复、取消大招特写镜头（默认关闭） |
| `freecam` | `src/Spindle.Runtime/mods/freecam/` | 类 MC 自由相机，支持 Toggle / Hold 切换、WASD/Space/Shift/Ctrl 移动、鼠标与方向键转向、滚轮调速及输入隔离 |
| `team_switch_skip` | `src/Spindle.Runtime/mods/team_switch_skip/` | 跳过“正在读取队伍信息…”读条，直接进入队伍配置页 |
| `unlock` | `src/Spindle.Runtime/mods/unlock/` | 7.3.0 扩展功能集（46 项可滚动配置：画面、镜头、HUD、自动化、树脂领取、派蒙跟随、模型与立绘替换等） |

## 常用快捷键

| 按键 | 作用 |
|---|---|
| `PAUSE` | 打开 / 关闭游戏内 Loader 配置界面（可在「加载器」页重绑） |
| `Ctrl + Home` | 不可覆盖的兜底组合键，强制呼出 Loader 界面 |
| `Esc` | 关闭 Loader 界面或取消当前编辑/绑键 |
| `Tab` / `Shift + Tab` | 在 Loader 界面内切换页面 |
| `END` | 开启 / 关闭 Freecam（可在 UI 中改为 Hold 模式或重绑） |
| `WASD` / `Space` / `Shift` / `Ctrl` | Freecam 移动、上升、下降与加速 |

## 快速上手（普通用户）

1. 解压发布包到任意不含受限权限的目录（支持中文和空格路径），不要只单独拖出 `.exe`。
2. 确保游戏未在运行。
3. 运行 `Spindle.exe`（在设置中自动下载 `runtime-v*` 运行期，并按需从模组市场安装模组）；或单独解压 Runtime 包后双击 `SpindleLauncher.exe`。
4. 如弹出 UAC 提示，点击“是”。程序会自动查找 `YuanShen.exe`；未找到时手动选中即可。
5. 进入游戏后，顶部会短暂显示就绪提示；按 `PAUSE` 打开设置界面，按 `END` 切换自由相机。
6. 如需反馈问题，可运行包内的 `Make-Report.cmd` 生成诊断报告压缩包。

## 开发者构建

### 环境要求

- Windows 10/11 x64
- CMake 3.24+、MSVC v143+（构建 `Spindle.Runtime`）
- Node.js 18+、`pnpm`（构建启动器前端与运行脚本测试）
- Rust 工具链（构建与测试 `Spindle.Bridge.Mys`、`Spindle.Agent`、`Spindle.GameServer` 与 `Spindle.Launcher`）

### 构建 Runtime（并自动整理到 `dist/`）

```powershell
cmake -S src\Spindle.Runtime -B build\runtime -A x64
cmake --build build\runtime --config Release --parallel
```

### 构建与测试 Rust 模块

```powershell
cd src\Spindle.Bridge.Mys; cargo test
cd ..\Spindle.Agent; cargo test
cd ..\Spindle.GameServer; cargo test
cd ..\Spindle.Launcher; pnpm install; pnpm build
cd src-tauri; cargo test
```

### 常用验证与打包

```powershell
# 首次检出建议启用提交前检查钩子
git config core.hooksPath .githooks

# 回归测试
powershell.exe -NoProfile -ExecutionPolicy Bypass -File tests\smoke.ps1
powershell.exe -NoProfile -ExecutionPolicy Bypass -File tests\launcher-ui.test.ps1
node tests\spindle-map.test.mjs
node tests\ui-schema.test.mjs
node tests\i18n-locales.test.mjs
node tests\unlock-api.test.mjs
node tests\repo-hygiene.test.mjs

# 独立打包桌面启动器（MIT，Tag: launcher-v*）
powershell.exe -NoProfile -ExecutionPolicy Bypass -File tools\package-launcher.ps1

# 独立打包 Runtime 发布包（GNU AGPL v3.0，Tag: runtime-v*，不含任何模组）
powershell.exe -NoProfile -ExecutionPolicy Bypass -File tools\package-release.ps1 `
  -GameDir "D:\Program Files\miHoYo Launcher\games\Genshin Impact Game"
```

### 独立发布（GitHub Releases）

- **Launcher**（MIT）：推送 `launcher-v*` 标签触发 `.github/workflows/release-launcher.yml`，产出**自包含离线安装器** `Spindle-Setup-<ver>-win64.exe` 与便携包 `Spindle-Launcher-<ver>-win64.zip`（均含 `.sha256`）。GitHub Releases 的 `Latest`（`/releases/latest`）**始终指向最新的 Launcher**。默认安装到 `C:\Program Files\Spindle`，配置存于 `%APPDATA%\SpindleLauncher`；Runtime 的下载与更新由启动器本身在设置页完成。
- **Runtime**（GNU AGPL v3.0）：推送 `runtime-v*` 标签触发 `.github/workflows/release-runtime.yml`，产出 `Spindle-Runtime-<ver>.zip`（含 `.sha256`），不会占用 `Latest`（若仓库尚无正式 `launcher-*` 发布，则自动标为 prerelease 避免被 GitHub 自动提升为 `Latest`）。
- **模组**（独立分发）：Launcher 与 Runtime 发布包均不包含任何模组，也不再分发离线整合包；模组由 `.github/workflows/build-and-publish-mods.yml` 独立发布到 `Spindle-Genshin/Spindle-Mods`。

## 仓库结构

```text
Spindle/
├─ README.md
├─ LICENSE                         # 默认许可（MIT）
├─ .githooks/pre-commit            # 提交前检查钩子
├─ assets/                         # 项目 Logo 资产（PNG / SVG）
├─ docs/                           # 架构、运行、模组开发、映射与维护文档
├─ mappings/                       # 映射数据与符号索引（GNU AGPL v3.0）
│  └─ genshin/7.3.0/               # core.json、spindle.map（及 .sha256）
├─ src/
│  ├─ Spindle.Launcher/            # 桌面启动器（Tauri v2 + React + TS，MIT）
│  ├─ Spindle.Installer/           # 图形安装与卸载器（Tauri v2 + Mica Fluent UI，MIT）
│  ├─ Spindle.Bridge.Mys/          # 米游社协议桥接 crate（Rust，MIT）
│  ├─ Spindle.Agent/               # 智能助手与自动化 crate（Rust，MIT）
│  ├─ Spindle.GameServer/          # 换服领域库（Rust，MIT）：渠道 SDK / Sophon 差量 / 事务切换
│  └─ Spindle.Runtime/             # 游戏内原生 Mod 加载器与注入小窗（GNU AGPL v3.0）
│     ├─ core/                     # SpindleRuntime.dll（含 Loader UI 与 UID 隐藏）
│     ├─ injector/                 # SpindleInjector.exe
│     ├─ launcher/                 # SpindleLauncher.exe（原生无边框注入小窗）
│     ├─ adapters/genshin/         # SpindleAdapter.Genshin.dll
│     ├─ mod-api/                  # C ABI 头文件
│     └─ mods/                     # fps_unlock / team_switch_skip / freecam / unlock
├─ tests/                          # 冒烟、UI schema、多语言、映射与仓库规范测试
├─ third_party/minhook/            # 内联 Hook 实现（BSD 2-Clause）
└─ tools/                          # 映射验证、打包脚本与发布模板
```

## 相关文档

- [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) — 模块边界、ABI 与启动顺序
- [docs/RUNBOOK.md](docs/RUNBOOK.md) — 构建、测试、运行与错误码说明
- [docs/MODDING.md](docs/MODDING.md) — Mod 清单、生命周期、Mod API 与 UI schema
- [docs/SPINDLE_MAP.md](docs/SPINDLE_MAP.md) — `spindle.map` 符号索引格式与查询方式
- [docs/UNLOCK_PORT.md](docs/UNLOCK_PORT.md) — `unlock` 模组移植与 Hook API 审计
- [docs/MAINTAINERS.md](docs/MAINTAINERS.md) — 维护进度、实现细节与版本升级流程

## 许可证

本仓库采用分层许可协议：

| 范围 | 许可证 | 许可文件 |
|---|---|---|
| **Spindle Launcher / Agent / Bridge / GameServer / 仓库默认**（`src/Spindle.Launcher/`、`src/Spindle.Agent/`、`src/Spindle.Bridge.Mys/`、`src/Spindle.GameServer/` 及非 Runtime 部分） | **MIT License** | [LICENSE](LICENSE) |
| **Spindle Runtime**（`src/Spindle.Runtime/`，含 `launcher/` 注入小窗） | **GNU AGPL v3.0** | [src/Spindle.Runtime/LICENSE](src/Spindle.Runtime/LICENSE) |
| **映射数据**（`mappings/`，含 `core.json`、`spindle.map`） | **GNU AGPL v3.0** | [mappings/LICENSE](mappings/LICENSE) |
| **第三方：MinHook / HDE32 / HDE64**（`third_party/minhook/`） | **BSD 2-Clause** | [third_party/minhook/LICENSE.txt](third_party/minhook/LICENSE.txt) |
| **第三方：Poppins 字体**（`src/Spindle.Runtime/assets/fonts/`） | **SIL OFL 1.1** | [src/Spindle.Runtime/assets/fonts/OFL.txt](src/Spindle.Runtime/assets/fonts/OFL.txt) |
