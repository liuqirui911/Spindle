Spindle Runtime 原神 7.3.0 发布包（v0.1.1）
==========================================

本包是 Spindle Runtime（Native Mod Loader）的独立运行期发布包（GNU AGPL v3.0），面向 Windows 10/11 x64 + 原神 PC 7.3.0（国服 YuanShen.exe 与国际服 GenshinImpact.exe）。
本发布包不包含任何模组（mods\ 默认为空）；不会向游戏目录写入任何文件，所有运行期挂载只存在于游戏进程内存中。

一、推荐用法（配合 Spindle Launcher）
1. 从 GitHub Releases 的 launcher-v* 下载桌面启动器 Spindle.exe（MIT 许可）。
2. 在启动器「设置 -> 运行期管理」中自动下载本 Runtime 包，启动器会自动将其安装到 Spindle.exe 同级目录的 runtime\ 下。
3. 需要模组时，在启动器「模组 -> 模组市场」从 Spindle-Genshin/Spindle-Mods 按需安装。

二、独立启动（不使用桌面启动器）
1. 把整个 zip 解压到任意文件夹（路径带空格或中文都可以），不要只拖出 exe。
2. 如需加载模组，请先将模组目录放入本包的 mods\ 下（每个模组目录含 spindle.mod.json 与对应 DLL）。
3. 先关闭正在运行的原神（任务管理器里不要有 YuanShen.exe / GenshinImpact.exe）。
4. 双击 SpindleLauncher.exe（原生 Win32 注入小窗，无黑框）；或运行 Start-Spindle.cmd。
5. 如弹出 Windows“用户账户控制”，点“是”。程序会自动查找游戏；找不到时会弹出文件选择框。
6. 进入游戏后：
   - 顶部会短暂显示 SPINDLE READY 提示（约 5 秒自动消退）；
   - 按 PAUSE（兜底组合键 Ctrl + Home）打开 / 关闭游戏内 Loader 界面，按 Esc 关闭。
7. 需要反馈时双击 Make-Report.cmd，把 reports 目录里新生成的 Spindle-Report-*.zip 发回。

三、游戏内 Loader 界面
默认呼出键 PAUSE，Esc 关闭，Ctrl + Home 为不可覆盖的兜底组合键。
默认界面缩放 85%（可在 65–100% 间调整）；打开界面时游戏键鼠输入被隔离。
未安装任何模组时仅显示「加载器」页（界面缩放、隐藏游戏 UID、重绑呼出键、已加载模组数与帧率信息）；安装含 spindle.ui.json 的模组后会自动呈现对应配置页。

四、配置与默认值
使用桌面启动器时，配置统一存放在 %APPDATA%\SpindleLauncher\config\；独立运行 SpindleLauncher.exe 时配置存放在本包 config\ 下。
默认 loader_ui.txt 已以 RCDATA 200 内嵌在 SpindleRuntime.dll 中，缺失时会自动重建，已有文件不会被覆盖：
- config\loader_ui.txt
    toggle=PAUSE     界面呼出键
    scale=85         界面缩放 65–100
    hide_uid=0       隐藏右下角 UID：1=开启 0=关闭

五、检查但不启动游戏
双击 Check-Spindle.cmd，可检查自动找到的游戏路径、SHA-256 以及运行期核心文件与映射是否齐全。

六、兼容性与映射
Spindle Runtime 不写死游戏地址，启动时在游戏可执行节内做特征扫描与 prologue 校验，全部通过后才会挂载：
- 国服 / B 服：mappings\genshin\7.3.0\（core.json + spindle.map + .sha256）
- 国际服：mappings\genshin-os\7.3.0\（core.json + spindle.map + .sha256）

七、常见结果
SUCCESS：注入成功。日志会记录 adapter 与已安装模组的加载情况。
FAILED statusCode=3：找不到目标或映射（确认完整解压）。
FAILED statusCode=10：Adapter/映射与版本不匹配，或 spindle.map 校验失败。
FAILED statusCode=11/12：特征扫描或函数 prologue 校验不匹配（常见于游戏版本升级）。
FAILED statusCode=14/15：注入失败或超时（检查安全软件拦截）。
Exit code 2：未找到游戏可执行文件。
Exit code 3：游戏已在运行，请先关闭游戏。

八、目录说明
SpindleLauncher.exe   原生 Win32/GDI+ 注入小窗（GNU AGPL v3.0）
Start-Spindle.cmd     启动入口（-CheckOnly / -ReportOnly 走 PowerShell）
Check-Spindle.cmd     只检查环境和包完整性，不启动游戏
Make-Report.cmd       根据当前日志生成诊断报告 zip
Start-Spindle.ps1     检查/报告及控制台备用注入脚本
bin\                  SpindleInjector.exe / SpindleRuntime.dll
adapters\genshin\     Genshin Adapter
mappings\             国服（genshin）与国际服（genshin-os）7.3.0 映射与全量符号索引
mods\                 空目录，按需放置或通过启动器模组市场安装模组
config\               loader_ui.txt 默认配置
logs\out\reports\     运行日志、请求结果、诊断报告
LICENSE               GNU AGPL v3.0 许可证全文
SHA256SUMS.txt        包内所有文件的 SHA-256 校验清单
THIRD-PARTY-LICENSES.txt  MinHook（BSD 2-Clause）与 Poppins 字体（SIL OFL 1.1）许可

九、卸载
关闭游戏后直接删除整个文件夹即可。没有服务、驱动或系统目录残留。
