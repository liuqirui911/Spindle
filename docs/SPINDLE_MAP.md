# spindle.map — 7.3.0 全量符号索引

`spindle.map` 是从 v5 dump 的 `script.json` / `generic_rvas.tsv` 预生成的紧凑二进制方法索引。运行时只加载它，不解析 441 MiB 的 `script.json`。它与 `core.json` 并列存放，作为 `resolve_symbol` 的第二级查询（`core.json` 优先）。

## 当前产物（Genshin 7.3.0）

| 项 | 值 |
|---|---|
| 文件 | `mappings/genshin/7.3.0/spindle.map`（85,717,464 字节） |
| SHA-256 | `5b4700b79d1aa40c31480cde5fdaeafd8168d80f4e09cdf3710335babea19a6c` |
| 记录 | **1,316,303** 个方法（`script.json` 全部 ScriptMethod） |
| 类型前缀 / 方法后缀 | 137,692 / 367,141 个去重字符串 |
| 参数列表 | 111,676 个去重参数类型列表 |
| TypeSignature | 1,485 个去重值（`v/i/j/f/d` 串） |
| 泛型元数据 | 584,280 条实例化已挂接；839 条无方法体仅计数 |
| 核心映射引用 | 131 个 core targets（生成时计入元数据，不重复存入记录） |
| 模块身份 | `gameId=genshin`, `gameVersion=7.3.0`, `module=YuanShen.exe`, imageSize=`0x164BE000`, timestamp=`0x6B0F`, 文件大小 365,245,848, 文件 SHA-256 记录在 header |
| RVA 范围 | `0x06BA53C0 .. 0x15238D80` |

header 里同时记录三个生成输入的 SHA-256（`script.json`、`generic_rvas.tsv`、`targets.json`）。

### 国际服 7.3.0（`GenshinImpact.exe`）

| 项 | 值 |
|---|---|
| 文件 | `mappings/genshin-os/7.3.0/spindle.map`（85,516,616 字节） |
| SHA-256 | `26adbe4fe304c25a5f20b3123352758df05ae00d25b7bf4181288efa2b34c0d2` |
| 记录 | **1,316,325** 个方法（732,045 普通 + 584,280 泛型实例） |
| 类型前缀 / 方法后缀 / 参数列表 / TypeSignature | 132,861 / 366,254 / 149,279 / 1,730 |
| 泛型元数据 | 585,119 行，584,280 已挂接，839 无方法体 |
| 核心映射引用 | 131 个 core targets（`core.json` 131 唯一签名 / 126 prologue） |
| 模块身份 | `gameId=genshin`, `gameVersion=7.3.0`, `module=GenshinImpact.exe`, imageSize=`0x164CB000`, timestamp=`0x6B0FEFC5`, 文件大小 365,295,016 |
| RVA 范围 | `0x06B9F3D0 .. 0x15245E30` |

OS 映射的生成输入、`targets.json` 解析规则与校验报告保存在私有 `research/genshin-7.3.0-os/`；公开仓库只保留 `mappings/genshin-os/7.3.0/` 产物。OS 与 CN 的 gameId/gameVersion 相同，Runtime 通过主模块名选择映射命名空间。

## 生成

```powershell
# 完整产物（带 PE 模块身份校验）
node D:\Spindle\tools\generate-spindle-map.mjs `
  --exe "D:\Program Files\miHoYo Launcher\games\Genshin Impact Game\YuanShen.exe"

# 只按输入生成（不绑定 PE 身份，便于跨机器复现/夹具测试）
node D:\Spindle\tools\generate-spindle-map.mjs --out D:\Spindle\out\spindle.map
```

默认输入路径：

- `research/genshin-7.3.0/analysis/rebuild_v5/dump/script.json`
- `research/genshin-7.3.0/analysis/rebuild_v5/generic_rvas.tsv`
- `research/genshin-7.3.0/targets.json`
- 输出 `mappings/genshin/7.3.0/spindle.map` + `spindle.map.sha256`

生成过程是确定性的：字符串表按 ASCII 字节序排序，记录按 `(typeId, methodId, paramId, rva, typeSigId, signatureChecksum)` 排序，不含时间戳；同一份输入（含是否传 `--exe`）重复生成字节完全一致。泛型元数据按 RVA + 归一化类型/方法名/参数名逐一配对，生成器会校验每一组数量与 key 完全相等，不静默丢行。

## 查询与校验

```powershell
node D:\Spindle\tools\query-spindle-map.mjs --verify

node D:\Spindle\tools\query-spindle-map.mjs "MoleMole.GameManager::Update()"
node D:\Spindle\tools\query-spindle-map.mjs "UnityEngine.Application::set_targetFrameRate(int32_t)"
node D:\Spindle\tools\query-spindle-map.mjs "DBAMOOKHKNE.NNGLJMEGOKN::MoveNext()"
node D:\Spindle\tools\query-spindle-map.mjs "Cinemachine.CinemachineVirtualCamera::GetCinemachineComponent<CinemachineFramingTransposer>()"

# 重载：参数列表消歧；@0xRVA 精确指定；无参数列表且有多个不同 RVA 时退出码 2
node D:\Spindle\tools\query-spindle-map.mjs "System.String::Concat(int32_t)"
node D:\Spindle\tools\query-spindle-map.mjs "System.String::Concat@0x14AC1390"

# 脚本/JSON 输出
node D:\Spindle\tools\query-spindle-map.mjs --json "System.String::Concat" --all
```

查询语法：

| 形式 | 说明 |
|---|---|
| `Type$$Method` | `script.json` 的原始 `Name`，如 `MoleMole.GameManager$$Update` |
| `Type::Method` | 把第一个 `::` 换成 `$$`；不含参数时匹配该名字的所有重载 |
| `Type::Method(Param1,Param2)` | 只匹配参数类型列表（使用 dump 的 C++ 写法，如 `int32_t`、`Il2CppObject*`、`System_String_o*`，逗号两侧空格会被去掉；`()` 匹配无参） |
| `...@0xRVA` | 只匹配指定 RVA；用于同名同参数但不同地址（如重复类名）的情况 |

泛型方法名里的参数是 dump 全名（例如 `Foo<System.Int32>`，不是 `Foo<Int32>`）。

## 运行时接入

Runtime 初始化时先按主模块名选择映射命名空间（`YuanShen.exe` → `genshin`，`GenshinImpact.exe` → `genshin-os`），再按 `<mappingDir>\<namespace>\<gameVersion>\spindle.map` 查找；精确版本失败或缺失时自动回退：

- 候选顺序：已成功加载的 `core.json` 版本 → 请求版本 → 同级数字版本目录按版本号从新到旧（`10.0.0` 优先于 `2.0.0`；目录名须为 `数字[.数字...]`）。
- 精确 map 不存在且没有任何候选：视为可选，记录 `spindle.map not found (optional)` 并继续。
- 精确 map 存在但格式/校验和/字符串表/记录顺序非法：先尝试其他候选；若回退成功则记录 `[WARN] spindle.map fallback: ...` 并继续，全部失败时保留 `stage=mapping`、错误码 **11**，目标保持挂起并终止。
- gameId/gameVersion 不匹配：精确 map 会返回 **10**，随后按相同规则尝试回退；全部失败时保留错误码 **10**。
- header 带模块身份时，会校验映射文件名（`YuanShen.exe` 或 `GenshinImpact.exe`）、PE `SizeOfImage` 与 `TimeDateStamp`；不匹配返回 **10**，回退成功后同样记录 WARN。
- 精确 map 缺失且回退 map 也不可用：记录 `[WARN] spindle.map fallback unavailable: ...` 并继续禁用全量符号索引，不影响 `core.json` 目标与 Hook。
- 加载成功时验证体部双通道 FNV-1a 校验和（见下），并记录一行 `spindle.map loaded: ...`；选用非精确版本时额外输出一行 `[WARN] spindle.map fallback: requested ... using <version> ...`。

`resolve_symbol(context, symbol, &address, &signature)` 的查询顺序：

1. 先查 `core.json` 的 targets / aliases（保持既有行为，命中直接返回）；
2. 再查 `spindle.map`：
   - 唯一命中：返回 `main_base + rva`；`out_signature` 指向该记录的参数类型列表（例如 `int32_t,Il2CppObject*`；无参返回空字符串）。这是 dump 参数表，不是 x64 ABI 字符串。
   - 同名匹配到多个不同 RVA 且没有参数列表/`@0xRVA` 限定：返回 **4**（`SPINDLE_ERR_CONFLICT`），日志记录前两个 RVA。
   - 未找到：返回 **3**。
   - RVA 超出模块映像：返回 **11**。

值域提醒：`spindle.map` 的 RVA 是 7.3.0 的 dump 地址，和 `core.json` 的特征扫描不同。Runtime 只校验版本/模块身份与映像范围，不会对每个 map 条目做 prologue 扫描；它也不是 `hook_attach` 的目标表（`hook_attach` / `validate_target` 仍然只接受 `core.json` 中带 prologue 的条目）。需要 hook 的符号必须进入 `core.json` 的扫描映射。

## 二进制格式（version 1）

所有整数为 little-endian。

### Header（512 字节）

| 偏移 | 类型 | 字段 |
|---|---|---|
| `0x000` | `char[8]` | magic `SPNDMAP\0` |
| `0x008` | u32 | version = 1 |
| `0x00C` | u32 | headerSize = 512 |
| `0x010` | u32 | totalSize |
| `0x014` | u32 | flags：bit0 moduleIdentity，bit1 genericMetadata，bit2 sorted，bit3 compositeKey |
| `0x018` | u32 | recordCount |
| `0x01C` | u32 | recordSize = 48 |
| `0x020` | 4×u32 | prefix 表：count / offsetsOffset / dataOffset / dataSize |
| `0x030` | 4×u32 | method 后缀表（同上） |
| `0x040` | 4×u32 | param 参数列表表（同上） |
| `0x050` | 4×u32 | typeSignature 表（同上） |
| `0x060` | 2×u32 | recordsOffset / recordsSize |
| `0x068` | u32 | scriptMethodCount（输入条目数） |
| `0x06C` | u32 | genericRowCount |
| `0x070` | u32 | genericJoinedCount |
| `0x074` | u32 | genericNoBodyCount |
| `0x078` | u32 | coreTargetCount |
| `0x07C` | u32 | imageSize（PE SizeOfImage） |
| `0x080` | u32 | moduleTimestamp（PE TimeDateStamp） |
| `0x084` | u32 | moduleFileSize |
| `0x088` | u32 | moduleIdentityFlags（0/1） |
| `0x090` | 2×u32 | bodyHashA / bodyHashB |
| `0x098` | 32B | moduleSha256 |
| `0x0B8` | 32B | scriptSha256 |
| `0x0D8` | 32B | genericSha256 |
| `0x0F8` | 32B | targetsSha256 |
| `0x118` | char[32] | gameId（NUL 结尾） |
| `0x138` | char[32] | gameVersion |
| `0x158` | char[64] | module |
| `0x198` | char[32] | generator = `spindle-map/1` |
| 其余 | — | 保留 0 |

### 字符串表

每个表由 `count+1` 个 u32 偏移数组 + NUL 结尾字符串数据组成；`offsets[i]` 相对 data 起点，`offsets[i+1]-offsets[i]-1` 是第 i 个字符串长度。表内按 ASCII 字节序严格升序（所以可运行时二分查找）。`param` 表第一项固定为空串，用于无参方法。

### 记录（48 字节）

```text
0   u32 typeId            prefix 表索引
4   u32 methodId          method 后缀表索引
8   u32 paramId           param 表索引
12  u32 rva               相对主模块基址的 RVA
16  u32 typeSigId         typeSignature 表索引
20  u32 flags             bit1 = 有 generic_rvas.tsv 元数据
24  u32 specIndexPlus1    0=无；否则 specIndex+1
28  u32 gmpIndexPlus1     genericMethodPointers 索引+1；0=无
32  u32 tokenPlus1        方法定义 token+1；0=无
36  u32 reserved          0
40  u32 signatureHashA    完整 Signature 字符串的双通道 FNV-1a A
44  u32 signatureHashB    同上 B
```

记录按 `(typeId, methodId, paramId, rva, typeSigId, signatureHashA, signatureHashB)` 升序排序；因此按 `typeId+methodId` 的二分查找范围中可继续按 `paramId`/`rva` 过滤。完整 `Signature` 与 `TypeSignature` 的正文不落盘，只保留参数类型列表、原 `TypeSignature` 和完整 Signature 的双通道校验。

### 校验和

- 文件级：`spindle.map.sha256` 存放整文件 SHA-256（生成器写出，`query-spindle-map.mjs --verify` 校验）。
- 运行时：header `0x090/0x094` 为文件体部 `[512, totalSize)` 的双通道 32 位 FNV-1a：
  - A：offset basis `0x811C9DC5`，prime `0x01000193`
  - B：offset basis `0x9E3779B9`，prime `0x85EBCA6B`
  - 每字节：`a = (a ^ byte) * primeA; b = (b ^ byte) * primeB`（uint32 回绕）

### 关于无方法体的 839 条泛型实例化

`generic_rvas.tsv` 中 839 条的 `rva` 为空（抽象泛型方法，无代码体）。它们不进入记录数组，也不会被 `resolve_symbol` 解析；header 的 `genericRowCount / genericJoinedCount / genericNoBodyCount` 保留了完整计数，生成器会核对 `joined + noBody == genericRows`。

## 测试

```powershell
node D:\Spindle\tests\spindle-map.test.mjs   # 确定性、校验和、重载/参数/@RVA、泛型元数据
powershell -File D:\Spindle\tests\smoke.ps1   # 含 runtime 加载 spindle.map + adapter resolve_symbol 集成测试
node D:\Spindle\tools\query-spindle-map.mjs --verify
node D:\Spindle\tools\query-spindle-map.mjs --map D:\Spindle\mappings\genshin-os\7.3.0\spindle.map --verify
node D:\Spindle\tools\verify-core-signatures.mjs --exe <GenshinImpact.exe> --mapping D:\Spindle\mappings\genshin-os\7.3.0\core.json
```
