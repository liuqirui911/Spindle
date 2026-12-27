Spindle 原神 7.3.0 便携包（v0.1.0）
======================================

本包是 Spindle Runtime（Native Mod Loader）的便携发布包，面向 Windows 10/11 x64 + 原神 PC 简体中文版 7.3.0（YuanShen.exe）。
不需要安装运行库，所有文件都在本目录内；不会向游戏目录写入任何文件，所有 hook 只存在于游戏进程内存中。

一、最快用法
1. 把整个 zip 解压到任意文件夹（路径带空格或中文都可以），不要只拖出 exe。
2. 先关闭正在运行的原神（任务管理器里不要有 YuanShen.exe）。
3. 双击 SpindleLauncher.exe（推荐；直接弹出 Spindle 注入小窗，无黑框）。继续双击 Start-Spindle.cmd 也会启动同一个窗口。
4. 如弹出 Windows“用户账户控制”，点“是”。程序会自动寻找 YuanShen.exe；找不到时会弹出文件选择框，选中 YuanShen.exe 即可。
5. 小窗显示注入阶段并在完成后自动淡出，随后游戏启动；进入标题页/游戏世界后：
   - 顶部会短暂显示 SPINDLE READY 注入提示（约 5 秒自动消退）；
   - 按 PAUSE 打开 / 关闭 Loader 界面；
   - 按 END 开关 Freecam。
6. 如果注入失败，小窗会停留并显示原因：点击 Retry 重试，Esc 或右上角最右侧圆点关闭；完整信息写入 logs\launcher.log 与 reports。
7. 需要反馈时双击 Make-Report.cmd，把 reports 目录里新生成的 Spindle-Report-*.zip 发回。

二、游戏内 Loader 界面
默认呼出键 PAUSE（游戏本体未占用），Esc 同样可以关闭；Ctrl + Home 是永久的兜底组合键，主呼出键失效或忘记时仍可强制呼出并给出页脚提示。
默认界面缩放 85%（可在 65–100% 间调整，1080p 与 4K 均按比例缩放）；界面打开时游戏键鼠输入被隔离。
视觉采用 2026-12-27 暗黑低侵入重设计：偏紫深炭黑面板 #0E0C0E、字段 #141114、深青 #006466 激活态与滑杆填充、1px 发丝描边、45° 菱形标记、内嵌 Poppins 字体与 HarmonyOS Sans SC 中文回退。

界面包含四页：
- 帧率 · 视野 · 大招：同一个 fps_unlock Mod 内提供目标帧率 30–360 FPS、视野角度（垂直 FOV）20–120°（默认 45°）两条滑杆、「广角特殊视角修复」开关（默认开启，瞄准/特殊镜头 ≤30° 不覆盖 FOV），以及「取消大招动画」开关（默认关闭）。可拖滑杆、鼠标滚轮步进，或点击右侧数值盒直接输入精确值；立即写入 fps_unlock.txt 并热重载。开启开关后跳过 EventCamera 大招特写镜头（角色动作与特效照常播放，同时会跳过部分剧情/首领强制镜头）。统计卡实时显示游戏目标帧率、界面呈现帧率与当前视野角度；Freecam 激活时同样沿用该视野角度。
- 解锁 · 扩展：unlock Mod（7.3.0 unlock 扩展功能集，46 项，内容区支持鼠标滚轮上下滚动；点击文本框可直接编辑窗口标题）：解帧防弹窗、低渲染精度、手机端 UI 模式、视角输入平滑、镜头平滑过渡、镜头碰撞、镜头距离上限、镜头偏移（X/Y/Z + 过渡速度 + F7 开关）、禁用伤害跳字、去雾、反角色虚化、隐藏草地、始终系统指针、自定义窗口标题、隐藏任务横幅、隐藏资料页 UID/生日、隐藏主界面 HUD、伤害跳字颜色修改、禁用下水遮罩、合成台重定向（F12）、秘境内跳转地图、快速调整时间、自动烹饪（F10）、自动探索派遣（F9）、5 种树脂领取选项、派蒙跟随、反和谐（EnableAntiCensor）。其中「反和谐」是在 unlock.dll 内替换区域资源与剧情服装模型/立绘，属于模型/立绘资源替换，不是反作弊绕过。
- 自由相机：开关按键（默认 END）、移动速度、加速倍率、鼠标灵敏度、方向键转向速度、输入隔离。
  * Shift + 点击“重新绑定”在 Toggle / Hold 之间切换：Toggle 为按一下开关，Hold 为按住生效、松开退出；Hold 模式键帽底部显示下划线并带 HOLD 标记。
  * 右键“重新绑定”把按键恢复默认（END）。
  * 默认操作：WASD 水平移动、Space 上升、Shift 下降、Ctrl 加速、鼠标或方向键转向、滚轮调整速度。
  * Freecam 激活时打开 Loader 界面会先自动退出 Freecam 并恢复游戏相机；关闭界面后 END 仍可继续使用。
- 加载器：界面缩放、隐藏游戏 UID（默认关闭，开启后清除右下角 HUD 的 UID 文本网格并保留原布局）、重新绑定呼出键（右键恢复默认 PAUSE）、已加载 Mod 数量、交换链分辨率与呈现帧率。

通用交互：
- 未编辑/未绑键时 Tab / Shift + Tab 正向/反向循环页面。
- 数值编辑中：Enter 保存、Esc 取消、Backspace 删除、Tab 提交并翻页、失焦提交、右键一次性清空；直输不受滑杆步进限制，但仍被限制在字段安全范围内。
- 绑键中按任意普通键生效、Esc 取消；右键“重新绑定”恢复默认键。
- 界面自带软件光标，鼠标指针与面板同比例缩放。

三、随包 Mod
mods\fps_unlock\        解除三层帧率限制（Unity Application.targetFrameRate、原神画质 TargetFrameRate setter、VSync 强制为 0），通过相机状态钩子调整视野角度（FOV 20–120°），提供广角特殊视角修复，并可跳过 EventCamera 大招特写镜头；均支持热重载。默认目标 120、FOV 45°、fov_limit_check=1、保留大招动画。
mods\unlock\            7.3.0 unlock 扩展功能集：画面/镜头/HUD/自动化/树脂/派蒙/反和谐（模型与立绘替换，unlock.dll 内实现），配置 unlock.txt 热重载，46 项可滚动 Loader 页。
mods\freecam\           类 Minecraft 自由相机，包含 Toggle / Hold、输入隔离与配置热重载；spindle.ui.json 提供 Loader 界面配置页。
mods\team_switch_skip\  取消“正在读取队伍信息…”读条（默认启用；仅推进读条计时，不改队伍数据、角色或切换逻辑）。

四、配置与默认值
所有配置都在 config\ 下，由界面或手动编辑后热重载（Loader 界面本身的缩放/UID 隐藏即时生效）。上述默认配置也以 RCDATA 内嵌在 SpindleRuntime.dll 与各 Mod DLL 中：启动时若 config\ 或任一配置文件缺失会自动创建（含目录），已有文件不会被覆盖，删除 config\ 后重启即可恢复干净默认值。
- config\loader_ui.txt
    toggle=PAUSE     界面呼出键
    scale=85         界面缩放 65–100
    hide_uid=0       隐藏右下角 UID：1=开启 0=关闭
- config\mods\spindle.sample.fps_unlock\fps_unlock.txt
    target=120       目标帧率，范围 30–360（Mod 接受 30–1000）
    fov=45           垂直视野角度，范围 20–120°（默认 45°，与游戏原生一致）
    fov_limit_check=1     广角特殊视角修复：1=瞄准/特殊镜头（原生 FOV≤30°）不覆盖自定义 FOV
    disable_burst_anim=0  取消大招动画：1=跳过 EventCamera 大招特写镜头，0=保留（默认 0）
- config\mods\spindle.unlock\unlock.txt
    46 项 unlock 扩展配置（默认全部安全；EnableAntiCensor=0；镜头 12m / 渲染精度 1.00 / 键位 F7、F12、F10、F9）
- config\mods\spindle.sample.freecam\freecam.txt
    toggle=END
    toggle_mode=TOGGLE   TOGGLE 或 HOLD
    speed=8.0            移动速度 m/s
    boost=3.0            按住 Ctrl 的加速倍率
    sensitivity=0.12     鼠标灵敏度（度 / 鼠标计数）
    key_look_speed=90    方向键转向速度（度/秒）
    capture_input=1      激活时隔离游戏键鼠输入

临时设置 FPS（在本目录地址栏输入 cmd 回车后执行）：Start-Spindle.cmd -Fps 165（只改 target，保留 fov）
永久设置：直接修改上面的 fps_unlock.txt，或在游戏内 Loader 界面的「帧率 · 视野 · 大招」页调整。

实际帧率还受显卡驱动、显示器刷新率和显卡性能限制：
- 如果显卡驱动把“最大帧速率 / Max Frame Rate”设成了 60，游戏会被压在 60 fps，与本工具无关；测试时请把驱动上限设为“关”。
- 显示器刷新率低于目标帧率时，窗口模式还会被桌面合成器限制在显示器刷新率。

五、检查但不启动游戏
双击 Check-Spindle.cmd。它会显示：
  - 自动找到的 YuanShen.exe 路径
  - 文件大小、修改时间、SHA256（用来确认是否同一版游戏）
  - 当前 FPS 配置
  - 包内必需文件（含 unlock Mod、spindle.map 与 SpindleLauncher.exe 全量符号索引）是否齐全（不含 config\，配置缺失会在启动时自动生成）

六、兼容性与映射
Spindle Runtime 不写死游戏地址，启动时在 YuanShen.exe 的可执行节里做特征扫描，定位 131 个目标（含 unlock Mod 的 96 个 7.3.0 unlock 特征目标和 2 个 Unity 目标），并对其中 92 个目标校验开头字节（prologue），全部成功后才会注入。
- 随包 mappings\genshin\7.3.0\core.json 为 schemaVersion 2 特征映射。
- mappings\genshin\7.3.0\spindle.map（85.7 MB，旁附 .sha256）为 7.3.0 全量符号索引：1,316,303 条方法记录，供 Mod 的 resolve_symbol 查询；Runtime 启动时校验身份与校验和。
- 游戏版本相同但文件不同/系统不同：可能成功，也可能在扫描阶段失败；失败时游戏进程会被终止，不会半注入。
- 游戏版本升级：特征可能失效，程序会报映射错误并生成报告；把报告发回即可定位哪些特征需要更新。

七、常见结果
SUCCESS：注入成功。日志会显示 adapter 与四个 Mod 的加载情况。
FAILED statusCode=3：找不到目标/映射（检查是否完整解压了整个 zip）。
FAILED statusCode=10：Adapter/映射与请求版本不匹配，或 spindle.map 身份/校验失败。
FAILED statusCode=11：特征扫描未命中或命中多处（通常是游戏版本不同，发报告）。
FAILED statusCode=12：命中特征但函数开头字节不一致（通常也是版本不同，发报告）。
FAILED statusCode=14/15：注入失败或超时（发报告；确认没有安全软件拦截）。
FAILED statusCode=16/17：Mod 清单或依赖问题（检查是否解压完整）。
Exit code 2：没有找到 YuanShen.exe，把正确路径传给脚本。
Exit code 3：YuanShen.exe 已在运行，先关闭游戏。
UAC 被取消：小窗显示 Elevation was cancelled，点击 Retry 重新触发。
注入失败：查看小窗红色提示与 logs\launcher.log；修复后点击 Retry，或按 Esc / 点击右上角最右侧圆点关闭。

八、发回哪些文件
测试或排查结束后双击 Make-Report.cmd，然后发送 reports\Spindle-Report-<时间>.zip。
里面包含 report.txt、launch.result.json 和完整日志 spindle-loader.log，足够定位兼容性问题。
如果不方便生成 zip，直接发送 reports 下最新的 Spindle-Report-* 文件夹也可以。

九、目录说明
SpindleLauncher.exe   注入窗口（原生 Win32/GDI+ 小窗，无 WebView；自动找游戏，找不到弹出文件选择框）
Start-Spindle.cmd     启动入口：转发给 SpindleLauncher.exe（-CheckOnly / -ReportOnly 仍走 PowerShell）
Check-Spindle.cmd     只检查环境和包完整性，不启动游戏
Make-Report.cmd       根据当前日志重新生成报告 zip
Start-Spindle.ps1     检查/报告脚本，也可作为控制台注入备用入口（powershell -File Start-Spindle.ps1）
bin\                  SpindleInjector.exe / SpindleRuntime.dll
adapters\genshin\     Genshin Adapter
mappings\genshin\7.3.0\core.json   特征扫描映射（无硬编码地址）
mappings\genshin\7.3.0\spindle.map 全量方法符号索引 + .sha256
mods\fps_unlock\      FPS 解锁 + 三层限制处理 + FOV 调整 + fov_limit_check + 取消大招动画 + 配置页 schema
mods\freecam\         自由相机 + Toggle/Hold + 配置页 schema
mods\team_switch_skip\ 取消“正在读取队伍信息…”读条（默认启用）
mods\unlock\          7.3.0 unlock 扩展功能集（画面/镜头/HUD/自动化/树脂/模型与立绘替换）+ 配置页 schema
config\               运行时配置（已附默认值；缺失时由 DLL 内嵌默认配置自动生成）
logs\out\reports\     运行日志、请求结果、测试报告
SHA256SUMS.txt        包内文件的 SHA256 校验清单
THIRD-PARTY-LICENSES.txt  MinHook（BSD 2-Clause）与 Poppins 字体（SIL OFL 1.1）许可

十、隐私说明
报告只包含：系统版本、CPU/显卡型号、计算机名、游戏路径/大小/修改时间/SHA256、配置与运行日志。
不包含用户名、账号、游戏内数据或聊天内容。

十一、手动指定游戏目录示例
SpindleLauncher.exe "D:\Program Files\miHoYo Launcher\games\Genshin Impact Game"
Start-Spindle.cmd "D:\Program Files\miHoYo Launcher\games\Genshin Impact Game"
也可以把路径设为环境变量 SPINDLE_GAME_DIR 后再启动。
临时设置 FPS 同样支持 SpindleLauncher.exe -Fps 165 或 Start-Spindle.cmd -Fps 165。

十二、卸载 / 回退
关闭游戏后直接删除整个文件夹即可。没有服务、没有驱动、没有注册表项，也不会在系统目录留下文件。
