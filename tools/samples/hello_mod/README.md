# hello_mod

用于验证 Spindle Mod API 生命周期、事件派发与符号解析的诊断样例。

| 项 | 值 |
|---|---|
| Mod ID | `spindle.sample.hello` |
| 入口 DLL | `hello_mod.dll` |
| 目标游戏 | 通用（manifest 只依赖 spindle >=0.1.0） |
| 配置 | 无 |
| 安装 Hook | 无 |

## 行为

- `spindle_main`：写入启动日志，订阅 `genshin:game_ready` 与 `genshin:frame_end`。
- `spindle_client`：第一帧主线程上解析 `GameManager.Update` 并输出状态/地址/签名；仅查询，不安装 Hook。
- `OnGameReady`：记录游戏首帧就绪事件。
- `OnFrameEnd`：前 3 帧及每 300 帧输出一次帧计数与 payload 中的 `frame_index`。

## 日志特征

~~~text
hello_mod: spindle_main
hello_mod: spindle_client invoked once
hello_mod: resolve GameManager.Update status=0 address=0x... sig=void(void*)
hello_mod: genshin:game_ready received on game thread
hello_mod: frame_end #1 (payload frame=1)
~~~

适合在游戏刚启动、只看到部分 Mod 日志时作为对照：若它正常而其他 Mod 无日志，优先检查其他 Mod 的 manifest/依赖；若它也没有日志，检查 Runtime 注入、Adapter 与 `mods` 目录布局。
