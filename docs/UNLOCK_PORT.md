# unlock 模块实现方案与 API / 汇编审计（迁移完成）

本文记录 `spindle.unlock`（`mods/unlock/unlock.dll`）的实现方案，以及将 7.3.0 解锁扩展代码迁移到 Spindle 自有 Hook API 的结果。

## 0. 当前结论

- **全部 hook 已接入 Spindle Runtime Hook 管理器**：unlock 现在通过 Mod API 安装 **38 个逻辑 hook**（34 个 `hook_attach` + 3 个 `hook_attach_instruction` + 1 个 `hook_attach_api`），由 Runtime 统一启用、记录、管理和卸载。
- **unlock 不再链接本地 MinHook**：`SpindleSampleUnlock` 仅链接 `spindle_mod_api d3d11 psapi`；CMake 中 `AssetRegion.asm` / MASM 源已删除，旧 MinHook 包装头已删除。MinHook 本身仍允许且继续由 `SpindleRuntime` 内部静态链接使用（`SpindleRuntime` → `spindle_minhook`），这里约束的是随包插件必须走 Spindle Mod API，避免绕过统一映射校验与 Hook 生命周期。
- **直接搬用的汇编与机器码补丁已移除**：
  - `AssetRegion.asm` 删除，区域资源比较改为 C++ `SpindleInstructionHookCallback`（`HookRegionCompare`），通过 `hook_attach_instruction` 挂在 `unlock.Game73.RegionCompare`。
  - `CheckCanOpenMap` 的 5 字节 `mov eax,0` 改写改为指令上下文 hook（`HookCheckCanOpenMap`），命中配置时跳过原 helper 调用并令 RAX=0。
  - `CookEntity` 的 9 字节 `mov bpl,1; jmp CookPage` 临时补丁改为指令上下文 hook（`HookCookEntity`），在自动烹饪线程设置 RBP 低位并跳到 `unlock.Game73.CookPage`；代码页不再被改写。
  - 不再使用 `VirtualProtect` / `FlushInstructionCache` 修改游戏代码页。
- **本地特征扫描已移除**：`Scanner::ScanMainMod/ScanRange/ScanUniqueMainMod` 与 `Compatibility::ResolveFunctionEntry` 已删除；草恢复使用的 Unity 函数改由 `core.json` 的 `unlock.Unity.GetInstanceID` / `unlock.Unity.FindObjectFromInstanceID` 经 `resolve_symbol` 解析。
- **映射已补齐**：`core.json` 现在共 **131 个目标、92 个 prologue**。新增 `unlock.Game73.RegionCompare`、`unlock.Unity.GetInstanceID`、`unlock.Unity.FindObjectFromInstanceID`，并为 `GetFrameCount`、`DisplayFog`、`CheckCanOpenMap`、`CookEntity` 补齐 prologue 元数据。
- **已不再属于“绕过 API”的剩余项**：`Config.cpp` 仍自行解析 `unlock.txt`（Mod API 目前没有配置读写接口）；字段偏移审计与锚点解码见 §2.6，剩余结构化常量随版本复核。

## 1. 模块范围

`spindle.unlock` 是单个随包 Mod，清单见 [spindle.mod.json](../src/Spindle.Runtime/mods/unlock/spindle.mod.json)：

- id：`spindle.unlock`
- 入口：`unlock.dll`
- 依赖：`spindle >= 0.1.0`、`genshin 7.3.*`
- 配置：`unlock.txt`
- Loader UI：`spindle.ui.json`，页标题“解锁 · 扩展”，`scroll: true`，46 个字段

范围是 7.3.0 除已有 Mod 功能之外的解锁扩展功能：

- `fps_unlock`：目标帧率、FOV、EventCamera 大招镜头；
- `freecam`：自由相机；
- `team_switch_skip`：跳过队伍读条。

**反和谐 `EnableAntiCensor` 放在 unlock 模块里**，不走 Runtime 核心。它做的是区域资源索引和 9 组剧情服装 `ResourceIdentifier` 的资源替换，属于模型/立绘/资源替换，不是反作弊绕过。

## 2. 迁移后的实现

### 2.1 生命周期与 Hook 安装

入口 [unlock_main.cpp](../src/Spindle.Runtime/mods/unlock/unlock_main.cpp)：

1. `spindle_main(context)` 保存 `SpindleModContext`，设置 `g_config_dir`；
2. `Config::Load()` 读取 `<config_dir>\unlock.txt`；
3. `Hooks::Init()` 解析目标、通过 [unlock_bridge.h](../src/Spindle.Runtime/mods/unlock/unlock_bridge.h) 安装所有 hook；
4. 安装时以 disabled 状态加入 Runtime hook 链（`options.flags = 0`），等全部原函数指针保存完成后由 `EnableAllHooks()` 逐个 `hook_enable`，等价于旧实现的 `MH_EnableHook(MH_ALL_HOOKS)`；
5. 订阅 `spindle:config_changed` 与 `genshin:frame_end`；
6. `Hooks::Uninit()` 调用 `RemoveAllHooks()` 逐个 `hook_remove`；
7. `spindle_client(context)` 只输出 ready 日志。

`unlock_bridge` 提供四个统一入口：

| 函数 | Mod API | 用途 |
|---|---|---|
| `AttachHook(target_id, detour, &original, label, &handle)` | `hook_attach` | 函数入口 detour |
| `AttachInstruction(target_id, callback, label, &handle)` | `hook_attach_instruction` | 指令级上下文 hook |
| `AttachApi(module, function, detour, &original, label, &handle)` | `hook_attach_api` | 系统 DLL 导出函数 hook |
| `RemoveHook` / `EnableAllHooks` / `RemoveAllHooks` | `hook_remove` / `hook_enable` | 统一生命周期与回滚 |

### 2.2 Hook 清单（38 个）

**标准函数入口 hook（34 个，`hook_attach`）：**

- 帧率/渲染：`GetFrameCount`、`UpdateInnerTarget`
- 输入/镜头：`ChangeFOV`、`ViewDispatch`、`ViewInput`、`BlenderTick`、`DistanceCollect`、`InitializeRadius`、`CollisionTick`
- 视觉/HUD：`QuestBanner`、`SetupPlayerProfilePage`、`SetActive`、`DamageText`、`DisplayFog`、`PlayerPerspective`、6 个 `DamageColor*`
- 玩法/自动化：`CraftEntry`、`ClockPageOk`、`ShowPage`、`SourceEntry`、`DungeonTypeCheck`
- 树脂：`SetupResinList`、`ResinContextShow`、`ResinContextDisable`、`InventoryChanged`
- 反和谐：`ResourceIdentifier`

**指令级上下文 hook（3 个，`hook_attach_instruction`）：**

| 映射目标 | 地址含义 | Hook 行为 |
|---|---|---|
| `unlock.Game73.RegionCompare` | `RegionDecision + 0x12` 的 `cmp [rip+region], ecx`（6 字节） | 反和谐开启且命中 76 个资源哈希之一时，按原 `test ecx,ecx` 语义改 ZF 并跳过原 cmp（返回 `resume_address`）；否则执行原 cmp（返回 `original`） |
| `unlock.Game73.CheckCanOpenMap` | 大函数内的 `call helper`（5 字节） | `RedirectCraft` 开启时设 `RAX=0` 并跳到 `resume_address`（跳过 helper 调用）；否则执行原 call |
| `unlock.Game73.CookEntity` | `CookHandler` 内 `test rbx,rbx; je ...`（9 字节） | 自动烹饪线程内（thread_local 标志）把 RBP 低字节设为 1 并跳到 `unlock.Game73.CookPage`；否则执行原指令 |

**系统 API hook（1 个，`hook_attach_api`）：**

- `user32.dll!SetCursor`：保留原触屏/系统光标逻辑，原函数通过 `out_original` 调用 Runtime 生成的跳板。

### 2.3 目标符号与映射

`Game73.h` 中保留 96 个 Game73 目标（90 个冻结的 `unlock.Game73.*` + 6 个规范化的 `unlock.genshin.*`）；另有 `unlock.Unity.GetInstanceID` / `unlock.Unity.FindObjectFromInstanceID` 两个 Unity 目标。Runtime 启动时按 `scan.pattern` 扫描全部 131 个目标，其中 92 个带 prologue 的目标做二次校验；unlock 使用的全部 37 个游戏内 hook/instruction 目标都有非空 prologue。

映射生成链路仍为：

1. [tools/sync-unlock-targets.mjs](../tools/sync-unlock-targets.mjs) 把 [unlock-game73-targets.json](../research/genshin-7.3.0/unlock-game73-targets.json) 合并进 [targets.json](../research/genshin-7.3.0/targets.json)（替换除 `unlock.Unity.*` 外的全部 unlock 目标，保留 Unity 目标）；
2. [tools/generate-core-mapping.mjs](../tools/generate-core-mapping.mjs) 生成 [core.json](../mappings/genshin/7.3.0/core.json)；
3. [tools/verify-core-signatures.mjs](../tools/verify-core-signatures.mjs) 校验 `131 targets unique, 92 prologues verified`。

#### ID 命名约定

- **新目标**：Genshin 目标使用 `unlock.genshin.<subsystem>.<snake_case>`，Unity 目标使用 `unlock.unity.<class>.<member>`；正则校验为 `^unlock\.(genshin|unity)\.[a-z][a-z0-9_]*\.[a-z][a-z0-9_]*$`。
- **存量目标**：92 个既有 ID 冻结在 [tools/unlock-id-legacy.json](../tools/unlock-id-legacy.json)（90 个 `unlock.Game73.*` + 2 个 `unlock.Unity.*`），只为兼容保留，不向该表新增条目；新目标必须使用上述规范格式。
- **可读性优先的定向改名**（2026-12-27）：只改 6 个语义含糊、没有领域分组的 ID；旧 ID 保留在 `aliases`，Runtime 的 `Mapping::Find` 同时匹配 `id` 与 `aliases`，旧引用仍可解析。`Game73.h` 和仓库内调用点已改用规范 ID 与新 `TargetRef` 名。
- **必填说明**：每个 `unlock.*` 目标必须带非空 `note`；`tests/unlock-api.test.mjs` 同时校验 ID 格式、legacy 清单、`note` 存在性、6 组 `aliases` 及 alias 冲突。

| 旧 ID（保留为 alias） | 规范 ID | 新 `TargetRef` |
|---|---|---|
| `unlock.Game73.DamageColorA` | `unlock.genshin.visual.damage_color_list` | `Game73::DamageColorList` |
| `unlock.Game73.DamageColorB` | `unlock.genshin.visual.damage_color_array` | `Game73::DamageColorArray` |
| `unlock.Game73.SetupCall` | `unlock.genshin.resin.refresh_setup_call_site` | `Game73::ResinRefreshSetupCall` |
| `unlock.Game73.RefreshJump` | `unlock.genshin.resin.setup_view_refresh_jump` | `Game73::ResinSetupViewRefreshJump` |
| `unlock.Game73.GuardCall` | `unlock.genshin.domain_map.source_guard_call_site` | `Game73::DomainMapSourceGuardCall` |
| `unlock.Game73.DailyFightCall` | `unlock.genshin.domain_map.daily_fight_call_site` | `Game73::DomainMapDailyFightCall` |

`unlock.Game73.*` 和 `unlock.genshin.*` 都是 Spindle 的语义标签，不代表 `dump.cs` 里的真实方法名。公开 `core.json` 只保存 `scan.pattern` / `prologue` / `note`，不写 RVA；需要回溯 7.3.0 的真实托管方法时：

1. 在私有 [unlock-game73-targets.json](../research/genshin-7.3.0/unlock-game73-targets.json) 或合并后的 [targets.json](../research/genshin-7.3.0/targets.json) 中按当前目标 ID 查 `rva`；旧 ID 可在 `aliases` 中反查当前条目；
2. 在 rebuild_v5 的 [dump.cs](../research/genshin-7.3.0/analysis/rebuild_v5/dump/dump.cs) 搜索 `// RVA: 0x...`，紧邻下一行就是声明类与方法名；也可以先用 `core.json` 的 `pattern` 扫描 `YuanShen.exe` 得到 RVA 再走同一步；
3. `note` 记录语义锚点，例如 `unlock.Game73.QuestBanner` = `KHFBDBNAIDJ.BLHGHLGDKMC()`，`unlock.Game73.SetupPlayerProfilePage` = `ENHPIHAFLCD.NGCLAAHEFEK()`（7.3.0）；当前 96 个 Game73 目标条目均已带 `note`（含 6 个规范 ID），两个 `unlock.Unity.*` 也带 `note`。批量补齐使用 `research/genshin-7.3.0/annotate-target-provenance.mjs`：保留手工语义 note，其余按源表 RVA 精确匹配或取所在方法生成；8 个 Unity native 目标单独记录原生函数/包装器。升级后由 `verify-core-signatures.mjs` 报出失效目标，再按新 dump 重新定位。

### 2.4 反和谐

[AntiCensor.cpp](../src/Spindle.Runtime/mods/unlock/AntiCensor/AntiCensor.cpp)：

- 76 个区域资源哈希从已删除的 `AssetRegion.asm` 迁入 C++ `constexpr uint64_t kCostumeAssets[]`；
- `HookRegionCompare` 通过 `SpindleCpuContext*` 读取原生 `R14/RBP/R13D/ECX`，保持旧汇编语义：
  - 未开启 / `ebp == r13d` / `ecx > 1` / 哈希不匹配：返回 `ctx->original`，由 Runtime 跳板执行原 `cmp`；
  - 命中：按 `ecx == 0` 设置 ZF 后返回 `ctx->resume_address`，跳过原 `cmp` 并直接落到后面的 `je`；
- 9 组 story costume 的 `ResourceIdentifier` 替换保留，改为 `unlock_bridge::AttachHook` / `hook_attach`。

### 2.5 自动烹饪与合成重定向

[Automation.cpp](../src/Spindle.Runtime/mods/unlock/Automation/Automation.cpp)：

- `ShowPage` 改为 `hook_attach`；
- `CookEntity` 指令 hook 使用 `thread_local bool g_CookActive`，只在 `CallCooking()` 调用 `CookHandler` 期间生效，其他线程/普通烹饪流程不受影响；
- 不再写代码页、不再保存/恢复 9 字节机器码快照。

[Hooks.cpp](../src/Spindle.Runtime/mods/unlock/Core/Hooks.cpp) / [Visual.cpp](../src/Spindle.Runtime/mods/unlock/Visual/Visual.cpp)：

- `CheckCanOpenMap` 指令 hook 在启动时通过 Spindle API 安装，配置热切换时只改变 `HookCheckCanOpenMap` 的返回分支，不再 `VirtualProtect` 游戏代码页；
- 草追踪的 `GetInstanceID` / `FindObjectFromInstanceID` 改为 `resolve_symbol`。

### 2.6 字段偏移审计与特征锚点（2026-12-27）

逐个核对 `Offsets::*` 引用、映射目标引用和真机初始化日志后，结论如下。

**实际未使用，已删除**

- `Offsets::Team` 的 7 项只被 `hk_OpenTeam` 使用；`Hooks::Init` 从未挂接 `OpenTeam`，`Config.cpp` 也把 `enable_remove_team_anim` 固定为 false。本次删除 `hk_OpenTeam`、相关 `SharedState` 类型/变量、配置字段与 `Offsets::Team`。
- 先移除 6 个无引用映射目标：`unlock.Game73.EventCamera`（`fps_unlock` 使用自己的 `EventCamera.HandleEvent` 别名目标）、`OpenTeamPage`、`OpenTeam`、`TeamTimers`、`TeamReady`、`RegionDecision`；随后在清理无用旧代码时再移除 `SetFrameCount`、`SetSyncCount`、`ShowDialog`、`ResinSetupView` 4 个无引用目标。`core.json` 由 141 targets 变为 **131 targets**，prologue 由 98 变为 **92**；`Game73.h` 保留 96 个 Game73 TargetRef + 2 个 Unity TargetRef。

**改为从映射锚点指令解码**

[Scanner.h](../src/Spindle.Runtime/mods/unlock/Scanner/Scanner.h) 新增 `ReadU8` / `ReadU32`，从已由 Runtime 特征扫描解析的锚点指令中读取位移/dword。下表对应的 `core.json` `scan.pattern` 已把原字段字节改成 `??`，并由 `tests/unlock-api.test.mjs` 强制保持通配；字段值在运行时解码并做非零/范围/一致性校验。

| 功能 | 字段 | 锚点与读取位置 |
|---|---|---|
| CameraTweaks | `InputManagerSlot` | `InputRoot + 0x0A` |
| CameraTweaks | `ViewInputActive` / `ViewInputBinding` / `ViewBindingOwner` / `ViewBindingTarget` | `DispatchGate + 0x0E / 0x15 / 0x21 / 0x28` |
| CameraTweaks | `ViewInputEvent` | `DispatchConvert + 3`，并用 `+0x57/+0x8D` 校验 `+8/+16` |
| CameraTweaks | `BlenderElapsed` / `BlenderDuration` | `BlendTimers + 4 / 0x0D`，并用 `+0x1C` 校验写回偏移一致 |
| CameraDistance | `GlobalConfig` / `MinimumDistance` | `DistanceConfig + 3 / 0x14`（模式已扩展为覆盖两条访问指令） |
| CameraCollision | `SkipProtection` | `CollisionGuard + 2` |
| CameraCollision | `LookAt` | `CollisionLookAt + 3` |
| ResinChoices | `list` / `view` / `gameObject` / `inventory` | `ResinListRead + 3` / `RefreshView + 3` / `ViewObject + 3` / `InventoryRead + 0x11` |
| ResinChoices | `CachedNativePointer` | `RefreshView + 0x0F` 与 `ViewStore + 0x0F` 交叉校验 |
| ResinChoices | 调用点关系 | `ResinRefreshSetupCall`（`unlock.genshin.resin.refresh_setup_call_site`）直接校验其 call 目标为 `SetupResinList`；`ResinSetupViewRefreshJump`（`unlock.genshin.resin.setup_view_refresh_jump`）直接校验跳回 `RefreshResinList` |
| Automation | `CookCtxV35` / `CookCtxV2` | 校验 `CookPage + 0x39/0xBC` 两条 opcode 后解码 `+0x3C / +0xBF` |
| Automation | `CookFireState` / `CookFireParam` | `CookFire + 0x11` / `CookFireParam + 2`（目标地址不变，模式字段字节通配） |

**dump.cs 布局复核后的剩余项（2026-12-27 更新）**

`research/genshin-7.3.0/analysis/rebuild_v5/dump/dump.cs` 保存了完整的字段声明顺序与类型。类对象按 IL2CPP 16 字节头 + 字段自然对齐、结构体按字段自然对齐、继承类按基类字段先行展开后，可直接从 dump.cs 还原字段偏移，不再依赖手工硬编码偏移猜测。`layoutRules` 已覆盖并验证 18 项此前保留或部分抽取的值：

| 模块 | 剩余值 | dump.cs 复核结果 |
|---|---|---|
| CameraTweaks | `InputModeField=0x150`、`KeyboardMouseMode=2` | `InputModeField` 仍是 `needsAnchor`：管理器对象由原生全局容器 `+0x7170` 指向，dump.cs 没有对应托管类；`2` 是语义枚举常量 |
| CameraDistance | `MaximumFields[7]`、`StateMode=0x13C`、`StateBlend=0x34`、`StateRadiusMode=0x4C4` | 全部由 dump.cs 布局验证：`PipelineCameraGlobalConfig` 的 7 个 float 上限；`AKFKGNPDCKL.HOFHGHEOBAJ`、`AKFKGNPDCKL.MJAIIGECBFN.MNNECFAFJIM`、`AKFKGNPDCKL.KJCOILMCABO`；与二进制 `displacement` 规则相互印证 |
| CameraCollision | `DesiredPosition=0x60`、`CameraMode=0x240`、`EventTarget=0x293`、`CameraUp=0x18`、`Position=0x30`、`Orientation=0x48` | 全部布局验证：`JPIPEBDMJPD.CDEHHLHNNHO`、`JPIPEBDMJPD.HOFHGHEOBAJ`、`CameraStateData.Up/Position/Orientation`；dump.cs 的 `CameraStateData.Up` 正好位于 0x18（常量名为 `CameraUp`）；`EventTarget/SkipProtection/LookAt` 仍由运行时锚点解码 |
| ResinChoices | `ArrayData=0x20` | 保持 ABI 常量：IL2CPP 托管数组布局，不是游戏类字段 |
| DomainMap | 10 个对象字段 + 3 个模块槽 + 指令位置 | `SceneRootToScene`=`CDEPJDEJMFI.<BPCEMEMIJIG>k__BackingField`、`SceneToScript`=`GNNIBBLIKNL.ALCFEGDOEJK`、`ScriptState`=`SceneScriptData.stageType`、`SceneState`=`GNNIBBLIKNL.HHILCNBJDNP`、`TransitionRootToObject`=`CEPKDLJFHFL.JEKBBCLAOJH`、`TransitionState`=`NKNECHCCKNN.OAMNBGCJAAO`、`TransitionDungeonId`=`NKNECHCCKNN.OLIGGHKMMKJ`、`DungeonId`=`EHHKFENGJFD.GDBMJIEEMLN` 全部验证；`ModuleSceneSlot=0x7DF0`/`ModuleDungeonSlot=0x62C0` 保持二进制抽取；`ModuleTransitionSlot=0xE950` 是原生全局容器槽位，仍为 `needsAnchor` |
| Hooks.cpp | `UpdateInnerTarget` 的 `0x88/0x94/0x9C` | 全部布局验证：`PostProcessLayer.m_InnerResolutionScale`、`<m_InnerResWidth>k__BackingField`、`<m_InnerResSecondWidth>k__BackingField`；`Hooks.cpp` 在 0x94/0x9C 每次清零 8 字节，覆盖 width+height 两对字段 |
| Visual.cpp | `DisplayFog` 的 404 字节 | 二进制 `max_access_extent` 验证：复制例程末字段为 `+0x190` dword（即 0x194=404），属于结构体大小 |
| PaimonFollow | `+0xC7` | 二进制字节模式验证，运行时并不按该偏移解引用 |

**结论**：字段偏移不是函数地址，通用特征匹配只能定位“包含该位移的指令”；但 dump.cs 的字段顺序/类型能稳定恢复托管类与结构体偏移。现在能给 dump.cs 对应类/字段的 18 项布局全部由 `layoutRules` 自动验证；`needsAnchor` 仅剩 2 项原生容器槽位（`CameraTweaks.InputModeField`、`DomainMap.ModuleTransitionSlot`），另有 2 个 ABI/语义常量。

**两项 `needsAnchor` 的来源与状态**：它们不是由 `dump.cs` 推导出来的结果，而是 7.3.0 移植时沿用的硬编码基线，现有锚点还不足以重新提取。

- `CameraTweaks.InputModeField=0x150`：`InputRoot+0x0A` 解出的槽位为 `0x7170`（运行时已解码），该槽位指向的输入管理器对象再按 `+0x150` 读取模式整数；管理器类不在 `dump.cs` 的托管类型里，因此只能保留手工基线。
- `DomainMap.ModuleTransitionSlot=0xE950`：`DomainMap` 从 `SourceGuard` / `DungeonTypeCheck` 共享的 RIP 相对全局指针（`RVA 0x56ED890`）取得模块容器，再按 `+0xE950` 取 transition 模块；该容器槽位不是 `dump.cs` 中某个托管类的字段。`ModuleSceneSlot=0x7DF0`、`ModuleDungeonSlot=0x62C0` 则已由二进制 `displacement` 规则验证。

两项都只在 `needsAnchor` 中保留基线，没有独立锚点校验；旧双区域表里的 `0x15C` / `0xEDE0` 已随 `RegionalOffset` 一起删除。

### 2.7 偏移抽取工具（2026-12-27）

公开工具链新增：

- [tools/extract-unlock-offsets.py](../tools/extract-unlock-offsets.py)：离线抽取脚本，读取 `core.json`、PE 镜像与可选 `dump.cs`；先解析映射目标（唯一特征匹配 + prologue 校验），反汇编锚点函数，再按 dump.cs 字段顺序计算托管类/结构体偏移，生成候选、证据和自测结果；
- [tools/unlock-offset-rules.json](../tools/unlock-offset-rules.json)：声明式规则，区分 `anchorRules`（从通配锚点指令读取字段）、`binaryRules`（从锚点函数恢复结构偏移）、`layoutRules`（从 `dump.cs` 字段布局计算偏移）、`needsAnchor`（原生容器槽位等仍需映射锚点的值）和 `constants`（ABI/语义常量）；
- [tests/unlock-offset-extractor.test.mjs](../tests/unlock-offset-extractor.test.mjs)：规则与 `core.json` / `Patterns.h` 覆盖检查；环境具备 Python、`pefile`、`capstone`、`YuanShen.exe` 时运行完整 `--check` 及负向基线测试；`dump.cs` 存在时同时验证 18 项布局规则。

依赖与运行：

```powershell
pip install pefile capstone
python tools\extract-unlock-offsets.py --validate-spec
python tools\extract-unlock-offsets.py --check --verbose --json out\unlock-offsets-report.json
node tests\unlock-offset-extractor.test.mjs
```

- 脚本要求 Python 3.10+；`--validate-spec` 不加载二进制，也不依赖 `pefile`/`capstone`，可在任意维护机上运行。
- 默认二进制路径为 `D:\Program Files\miHoYo Launcher\games\Genshin Impact Game\YuanShen.exe`，默认 dump 路径为 `research\genshin-7.3.0\analysis\rebuild_v5\dump\dump.cs`；可用 `--exe`、`--mapping`、`--spec`、`--dump` 覆盖。
- `--check` 对 `required` 规则做基线强校验：required 锚点/静态规则/布局规则不匹配、锚点交叉检查或 link/byte 检查失败时退出码为 1；`prior_guided` 和 `needs_anchor` 会保留在报告中。若 `dump.cs` 不存在，`layoutRules` 标记为 `skipped_no_dump` 而不阻断公开环境检查。

静态分析能力：

1. **锚点字段读取**：从 `anchorRules` 读取 `u8`/`u32`，并做范围/对齐校验；`anchorChecks` 复现运行时的交叉检查（例如 `DispatchConvert + 0x57/+0x8D` 必须等于 `ViewInputEvent + 8/+16`，`ViewStore` 与 `RefreshView` 必须选中同一字段，`CookFireState != CookFireParam`）。
2. **寄存器来源跟踪**：线性反汇编时跟踪 RCX/RDX/R8/R9 根寄存器、`mov`/`lea` 派生基址、栈指针排除、子寄存器写入清空、`call` 调用者保存寄存器清空。支持一层解引用根（如 `*[arg:rcx+0x18]` 表示 `PipelineCameraGlobalConfig`），能够识别 `lea rbp,[rbx+0x250]` 后 `[rbp-0x10]` 这类组合寻址。
3. **规则类型**：
   - `displacement`：筛选指定函数、基址、访问宽度、方向、指令助记符/立即数的内存访问位移；`pick=unique` 要求唯一候选，`pick=baseline` 在多个候选中用上一版值选取并输出 `alternatives`；
   - `candidate_set`：输出一组位移并与基线做集合对比，报告 `matchedBaseline` / `missingBaseline` / `extraCandidates`；
   - `max_access_extent`：取指定基址所有写入的最大 `offset + size`（`DisplayFog` 结构体大小）；
   - `call_return_bias`：定位调用指定目标的 `call rel32`，计算返回地址相对锚点 RVA 的偏移；
   - `shared_rip`：比较两个锚点函数中的 RIP 相对取址，找到共同全局指针并输出各自偏移（`DungeonTypeCheck` / `SourceGuard` 的 modules 指针）；
   - `layoutRules`：解析 `dump.cs` 的 TypeDef 字段顺序和类型，按 IL2CPP 类 16 字节头、继承基类、自然对齐、`Nullable<T>` 与数组/引用规则计算字段偏移；支持单字段（`fieldPath`）和字段组（`fields`，如 `MaximumFields`、`UpdateInnerTarget.Fields`）；
   - `linkChecks` / `byteChecks`：校验 call/jump 目标关系与 `CookPage` 关键 opcode 字节。

7.3.0 CN 自测结果（2026-12-27，dump.cs 布局版）：

- 映射：**131 targets 解析、92 prologues 校验**；
- 锚点字段：**21/21 required verified**（14 个通配锚点，含跨锚点交叉检查 6 项、link check 6 项、byte check 2 项）；
- 必需二进制规则：**11/11 resolved**（9 项直接 `verified`，3 项 `prior_guided`；其中 `StateBlend=0x34`、`StateMode=0x13C` 与 dump 布局互证，`StateRadiusMode=0x4C4`、`DesiredPosition=0x60` 保留二进制 alternatives）；
- dump.cs 布局规则：**18/18 required verified**：
  - `CameraDistance.MaximumFields` 7 个字段全部命中；`StateMode`/`StateBlend`/`StateRadiusMode` 与二进制结果一致；
  - `CameraCollision.CameraMode=0x240`、`CameraUp=0x18`（dump 字段名 `CameraStateData.Up`）、`Position=0x30`、`Orientation=0x48`；
  - `DomainMap` 的 scene/script/transition/dungeon 8 个对象字段全部命中（`0x70/0x28/0x70/0x58/0x68/0x28/0x44/0x1D4`）；
  - `UpdateInnerTarget.Fields` 的 `0x88/0x94/0x9C` 全部命中（`PostProcessLayer.m_InnerResolutionScale`、`<m_InnerResWidth>k__BackingField`、`<m_InnerResSecondWidth>k__BackingField`）；
- 仍标记 `needs_anchor` 的字段仅 **2 项**：`CameraTweaks.InputModeField=0x150`（原生全局容器 `+0x7170` 指向的管理器不在 dump.cs 托管类中）、`DomainMap.ModuleTransitionSlot=0xE950`（原生全局容器槽位）；`ModuleSceneSlot=0x7DF0`/`ModuleDungeonSlot=0x62C0` 仍由二进制规则验证；
- 非抽取常量 2 项：`CameraTweaks.KeyboardMouseMode=2`（语义枚举）、`ResinChoices.ArrayData=0x20`（IL2CPP 托管数组 ABI）；
- 证据报告写入 `out/unlock-offsets-report.json`（本地产物，不进 Git）；未提供 `dump.cs` 时布局规则为 `skipped_no_dump`，二进制/锚点规则仍可独立运行。

边界与使用约定：

- 这是**离线维护工具**，不参与游戏运行路径，也不替代运行时从通配锚点解码；稳定可锚定的字段继续由 `Scanner::ReadU8/ReadU32` 在运行时解码，结构化常量保留运行时范围校验。
- `prior_guided` 是用上一版值在多个结构候选中做消歧，报告同时输出 alternatives；后续版本若候选集变化，先为新字段补锚点或收紧规则，不把旧值当成无条件正确。
- `needsAnchor` 现在只剩原生全局容器里的两个槽位；`InputModeField` 需要给输入模式访问器补映射锚点，`ModuleTransitionSlot` 需要给 transition 模块容器访问器补锚点。`ModuleSceneSlot`/`ModuleDungeonSlot` 的容器槽位也属于原生容器，已由二进制规则验证而非 dump 布局。
- 当前运行时仅加载 CN 映射（`Patterns.cpp` 校验 `YuanShen.exe`）；旧双区域 `RegionalOffset` / `osBaseline` 已移除，规则只保留 7.3.0 CN 基线。
- 二进制/锚点部分不依赖 `research/`；`layoutRules` 仅在默认或 `--dump` 指定的 `dump.cs` 存在时启用。私有 dump、游戏二进制和研究资料只保存在 `research/`，不复制进公开 `tools/`、`docs/` 或测试。

## 3. Runtime API 扩展

[spindle.h](../src/Spindle.Runtime/mod-api/include/spindle/spindle.h) 在 `SpindleApi` 尾部新增：

- `SpindleCpuContext`（`SPINDLE_HOOK_CONTEXT_ABI_VERSION = 1`）：16 个 GPR（含 RSP）、RFLAGS、`rip`、`resume_address`、`original`；
- `SpindleInstructionHookCallback(SpindleCpuContext*)`：返回下一条指令地址；
- `hook_attach_instruction(context, target_id, callback, options, &handle)`；
- `hook_attach_api(context, module_name, function_name, detour, &original, options, &handle)`。

Runtime 实现见 [runtime.cpp](../src/Spindle.Runtime/core/runtime.cpp) 与 [context_thunk.hpp](../src/Spindle.Runtime/core/context_thunk.hpp)：

1. `hook_attach_instruction` 同样要求目标有映射和 prologue；在 **MinHook 改写目标字节之前** 用 HDE 计算 `resume_address = target + 前 5 字节覆盖的完整指令长度`，存入 `PhysicalHook::resume_size`（避免在 MinHook 已写入入口 JMP 后误把 JMP 的 5 字节当成原指令长度）；
2. 为每个逻辑节点生成独立的 x64 入口 thunk（`PAGE_EXECUTE_READ`）：
   - 先 `pushfq` 保存原始 RFLAGS 再 `sub rsp`（避免 SUB 修改标志位）；
   - 保存全部 GPR、XMM0–XMM5、MXCSR；
   - 用 **R12（callee-saved）** 保存上下文帧基址，经 16 字节对齐栈 + 32 字节 shadow space 调用 C++ 回调；
   - 回调用返回地址作为跳转目标，恢复 XMM0–XMM5/MXCSR/RFLAGS/GPR 与原始 RSP，再通过内存间接 JMP 进入 `ctx->original`（Runtime 链的下一节点/原跳板）或 `ctx->resume_address` / 自定义地址；
3. 指令 hook 与普通 hook 共用 `g_physical_hooks` / `HookNode` / priority 链 / enable/disable/remove；同一物理目标拒绝混用普通与上下文两种调用约定；
4. `hook_attach_api` 在当前已加载模块中 `GetProcAddress` 后走同一物理 hook 路径，日志标注 `api:user32.dll!SetCursor`；
5. Mod 上下文校验使用 `context == &ModRecord::context` 指针同一性，并校验 `struct_size`/`abi_version`/`api`；版本不匹配计数为原子变量；unlock 读取新 API 前用 `SPINDLE_API_HAS(api, member)` 做 `struct_size` 能力探测；
6. `hook_remove` 采用延迟释放：节点从链摘除后 `head_stub` 指回 trampoline，节点 thunk/original stub 进入 retired 列表，物理 hook 与 trampoline 保留到 Runtime 关闭时统一释放，避免并发线程仍在节点代码中执行时 use-after-free；Shutdown 检查 MinHook 返回码，失败时保留内存并记录 ERROR。

上下文保存的完整性由独立测试 `out\thunk_state_test.asm/.cpp` 验证：在 5 字节 NOP 中间点安装指令 hook，检查 15 个 GPR、RFLAGS、XMM0–XMM5 全部原样恢复；测试结果 `state test bad=0 flags=4247/4247`。该测试也覆盖了回调返回 `original` 与原函数入口 hook 路径（`context_thunk_test.cpp`）。

## 4. 迁移前后对照

| 旧实现（本地 MinHook / asm / 补丁） | 迁移后 |
|---|---|
| unlock.dll 静态链接 `spindle_minhook`，调用 `MH_Initialize/MH_CreateHook/MH_EnableHook` | 全部经 Spindle `hook_attach` / `hook_attach_instruction` / `hook_attach_api`；Runtime 是唯一 MinHook 持有者 |
| `AssetRegion.asm`（手写汇编，76 哈希，loop 寄存器假设） | 删除 asm；`HookRegionCompare` C++ 回调 + `hook_attach_instruction`，目标/指令字节由 mapping 校验 |
| `CheckCanOpenMap` 5 字节 `B8 00 00 00 00` 写入 + 启动 RWX | `HookCheckCanOpenMap` 指令 hook，按配置跳过 helper 调用；无代码页改写 |
| `CookEntity` 9 字节 `40 B5 01 E9 ...` 临时写入 + `g_CookSnapEntity` | `HookCookEntity` 指令 hook，设置 RBP 并跳到 `CookPage`；无代码页改写 |
| Unity 函数用 `Scanner::ScanUniqueMainMod` 本地扫描 | `unlock.Unity.GetInstanceID` / `FindObjectFromInstanceID` 映射 + `resolve_symbol` |
| `SetCursor` 用 unlock 本地 `MH_CreateHookApi` | `hook_attach_api("user32.dll", "SetCursor", ...)` |
| 全部 hook 一次性 `MH_EnableHook(MH_ALL_HOOKS)` | 先 disabled 安装，`EnableAllHooks()` 逐个 `hook_enable`；`Hooks::Uninit` 移除全部 handle |
| `AssetRegion.asm` / 历史版权头 | 删除 asm 文件；unlock 源码统一清理历史子目录与版权头 |

## 5. 验证记录

### 5.1 构建与静态检查

- Release 全目标构建通过（`SpindleRuntime`、`SpindleSampleUnlock` 等）。
- `unlock.dll` 无 `MH_` / `MinHook` / `VirtualProtect` / `FlushInstructionCache` / `AssetRegion.asm` / 本地扫描 API 调用；CMake 中 `SpindleSampleUnlock` 只链接 `spindle_mod_api d3d11 psapi`。
- `tests\smoke.ps1`：SMOKE PASS。
- `tests\ui-schema.test.mjs`：3 mod schemas / 56 fields PASS。
- `tests\spindle-map.test.mjs`：PASS。
- `tools\verify-core-signatures.mjs`：`SIGNATURE VERIFY PASS: 131 targets unique, 92 prologues verified`。
- `tests\unlock-api.test.mjs`：静态 API 审计测试（见第 6 节）。
- `tests\repo-hygiene.test.mjs`：私有 `research/` 与本地构建产物的忽略/防泄漏门禁通过（详见 [MAINTAINERS.md](MAINTAINERS.md) §2）。
- 独立上下文 thunk 测试：`context_thunk_test.exe`（`original` 与 `resume_address` 两条路径）与 `thunk_state_test.exe`（15 GPR + RFLAGS + XMM0–5 全量恢复）通过；已修复并回归 R10 被回调破坏、RFLAGS 保存时机、XMM0–5/MXCSR 保存、32 位头字段误覆盖 RAX、resume 长度在 MinHook patch 后计算等缺陷。

### 5.2 真机验证（2026-12-27，原神 7.3.0 x64）

**默认配置（pid 40712）：**

- 启动日志：`mapping loaded ... 141 targets ... 98 prologues verified`（迁移初期基线）；`unlock: enabled 38 hooks through Spindle API`；`unlock: Hooks::Init=ok`；无 WARN/ERROR。
- 38 个 unlock 逻辑 hook 全部出现 Runtime `hook attached: target='...'` 日志（其中 `RegionCompare` / `CheckCanOpenMap` / `CookEntity` 标记 `kind=instruction`，`api:user32.dll!SetCursor` 标记 `api:`）。
- 进入世界后帧率采样持续（约 165 fps），F7 镜头偏移触发 ON/OFF Toast（`overlay: toast title='镜头偏移' ... keycap='ON'/'OFF'`），M 打开地图正常，无崩溃。
- 草恢复 helper 通过映射解析成功：`[SCAN] Grass restore helpers ready.`。

**启用功能配置（pid 2792：`EnableAntiCensor=1`、`HideGrass=1`、`RedirectCraft=1`、`AutoCook=1`）：**

- 启动与世界加载正常，反和谐指令 hook 在资源加载期间运行且无崩溃；帧率采样正常（165 fps）。
- 世界内按 F10（自动烹饪）：日志 `[Hotkey] Auto Cook function triggered.` + `[Cook] Attempting to execute auto cook.`，随后打开烹饪制作界面（`out\mig-active-cook.png`），证明 `CookEntity` 指令 hook 正确跳到 `CookPage`。
- 按 F12（合成快捷键，`RedirectCraft=1`）：日志 `[Hotkey] Craft shortcut pressed.` / `Craft function triggered.`，打开合成界面（`out\mig-active-craft.png`）。
- 按 M 打开地图正常（`out\mig-active-map.png`），说明 `CheckCanOpenMap` 指令 hook 开启时未破坏地图流程。
- 全程日志无 WARN/ERROR；测试结束后配置已恢复为默认值（见 `out\unlock.default.bak`）。
- 迁移加固构建（pid 14856，默认配置，历史）：日志 `mapping loaded ... 141 targets ... 98 prologues verified`、`unlock: enabled 38 hooks through Spindle API`、`Hooks::Init=ok`，首帧后帧率采样持续约 165 fps；`spindle.map` 头记录 `coreTargets=141`（SHA-256 `c25e95b4...5512ee1e`）。
- **字段锚点改造复核（2026-12-27 16:03–16:04，pid 16624，默认配置，标题页注入；当轮旧映射基线）**：`mapping loaded ... 135 targets ... 95 prologues verified`、`unlock: enabled 38 hooks through Spindle API`、`Hooks::Init=ok`；本次会话 319 行日志 0 WARN / 0 ERROR / 0 FAILED。所有新增解码路径初始化成功：`Resin availability events ready.`、`Camera view-input filter and small-input dispatch hooks ready (Spindle API).`、`CameraStateBlender Tick Hook Ready (Spindle API).`、`Third-person camera distance hooks ready (experimental, Spindle API).`、`Native third-person camera offset/collision hook ready (experimental).`、`CookShowPage` 与 `CookEntity` 挂接。该轮为启动/初始化复核，未重新执行世界内按键功能；世界内旧基线记录保留在上面。测试后已关闭游戏进程。

## 6. 可重复的审计门禁

新增 `tests\unlock-api.test.mjs`，静态检查：

- unlock 源码中没有 `MH_` / `MinHook` / `VirtualProtect` / `FlushInstructionCache` / 旧 `AssetRegion.asm` / 本地签名扫描调用；
- 所有目标 hook 都经 `unlock_bridge::AttachHook` / `AttachInstruction` / `AttachApi`；
- 关键映射目标存在且有非空 prologue，Unity 目标存在；
- 14 个字段锚点（`InputRoot`/`DispatchGate`/`DispatchConvert`/`BlendTimers`/`DistanceConfig`/`CollisionGuard`/`CollisionLookAt`/`ResinListRead`/`RefreshView`/`ViewObject`/`ViewStore`/`InventoryRead`/`CookFire`/`CookFireParam`）的 `scan.pattern` 保留 `??` 通配；`Patterns.h` 不再包含已解码字段常量或死 `Team` 组；6 个死目标不再出现在 `core.json`；
- CMake 中所有随包第一方 Mod（`fps_unlock`、`team_switch_skip`、`freecam`、`unlock`）只链接 `spindle_mod_api`，不链接 `spindle_minhook`，unlock 没有 `.asm` 源；
- `SpindleRuntime` 仍链接内部 `spindle_minhook`，门禁只约束插件侧不直接调用 MinHook；第三方 Mod 自带 MinHook 不在禁止范围；
- unlock 源码已统一清理历史子目录、旧品牌标识与历史版权头。

新增 `tests\unlock-offset-extractor.test.mjs`（2026-12-27），检查 [unlock-offset-rules.json](../tools/unlock-offset-rules.json) 与 `core.json` / `Patterns.h` 的字段覆盖、锚点通配字节、18 项 `layoutRules` 和仅剩 2 项 `needsAnchor`；环境具备 Python、`pefile`、`capstone` 与 `YuanShen.exe` 时运行完整 `--check` 和负向基线测试；`research\genshin-7.3.0\analysis\rebuild_v5\dump\dump.cs` 存在时强制 18/18 布局规则 `verified`，缺少依赖/二进制/dump 时只跳过对应段。

## 7. 已知边界与后续可选项

1. `Config.cpp` 仍自行解析 `unlock.txt`：Mod API 目前没有配置读写接口，后续如需统一可增加 `config_read/config_write` 一类 API。
2. 字段布局边界：已有锚点指令内的字段已改为运行时解码（见 §2.6）；dump.cs 能对应的 18 项布局由 [extract-unlock-offsets.py](../tools/extract-unlock-offsets.py) 的 `layoutRules` 自动验证（见 §2.7），包括 `MaximumFields`、`CameraCollision` 的相机字段、`DomainMap` 的 scene/transition/dungeon 对象字段和 `UpdateInnerTarget` 的 0x88/0x94/0x9C。仅 `InputModeField`、`ModuleTransitionSlot` 两个原生容器槽位仍需新增映射锚点；`ModuleSceneSlot`/`ModuleDungeonSlot` 保持二进制规则。更新后随游戏更新复核并做真机验证，`Scanner::ResolveRelative` 仍用于验证映射锚点中的 call/jump/RIP 关系。
3. `hook_attach_instruction` 的回调必须快速、不可抛出 C++ 异常；Runtime 保存 GPR/RFLAGS/XMM0–5/MXCSR，回调按 Windows x64 ABI 保留 XMM6–15。不要在高频循环点做日志或分配。
4. 反和谐的模型/立绘逐项视觉验证、40+ 项功能的逐项行为覆盖仍以真机实际操作为准；本次已验证迁移后的安装、自动烹饪、合成、地图、草 helper 解析与默认配置运行。

## 8. 源码边界

- `mods/unlock/` 直接包含全部 unlock 源码（`Patterns` / `Config` / `Core` / 各功能子目录），不再有历史移植子目录；
- 旧品牌标识、双区域偏移封装，以及无用的弹窗、重载、EventCamera、old config 残留已移除；
- 发布模板 [THIRD-PARTY-LICENSES.txt](../tools/release-template/THIRD-PARTY-LICENSES.txt) 只保留当前仍实际使用的第三方组件声明。

## 9. 一句话回答

**unlock 的 38 个逻辑 hook 现在全部通过 Spindle 自己的 Mod API 安装与管理，插件侧本地 MinHook、`AssetRegion.asm`、5/9 字节机器码补丁和本地签名扫描均已移除；MinHook 仍作为 Runtime 内部 Hook 引擎保留。逐项更新游戏版本时维护 `core.json` 目标/prologue、14 个字段锚点的通配模式与剩余结构化偏移表（见 §2.6）。**
