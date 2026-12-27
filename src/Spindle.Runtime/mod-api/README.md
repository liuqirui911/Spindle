# Spindle Mod API

Spindle Mod API 是 Spindle Runtime 模块的编译期接口，供第三方 mod 在构建时 include。

## 头文件

~~~text
mod-api/include/spindle/spindle.h
~~~

mod 源文件包含：

~~~cpp
#include <spindle/spindle.h>
~~~

并导出 C 符号入口点，例如：

~~~cpp
extern "C" __declspec(dllexport)
void SPINDLE_CALL spindle_main(const SpindleModContext* context) {
    // 注册 hook、订阅事件等
}
~~~

## ABI 约定

- 版本号：SPINDLE_MOD_ABI_VERSION = 1。
- 跨 DLL 边界只使用 C 类型，不使用 STL 容器、C++ 异常和跨模块 new/delete。
- 所有入口点签名为 void (*)(const SpindleModContext*)。
- context->struct_size 由调用方填写，mod 读取前校验大小。
- context->api 指向 Runtime Core 提供的 SpindleApi 函数表，mod 通过它调用 resolve_symbol / hook_attach / event_subscribe 等能力。
- SpindleApi 只允许尾部追加成员；读取 `hook_attach_instruction` / `hook_attach_api` 等较新成员前先用 `SPINDLE_API_HAS(context->api, member)` 探测 `struct_size`。
- mod DLL 不链接 SpindleRuntime.lib；加载由 Runtime Core 的 LoadLibraryExW 完成。

## 当前状态

ABI v1 已实现并由 Runtime Core 填充：

- SpindleStatus 状态码（原有 0–6，追加 7–17：IO、解析、ABI、版本、映射、prologue、hook、注入、超时、manifest、依赖）
- SpindleModContext 上下文
- SpindleApi 全部函数：log、resolve_symbol、hook_attach/hook_attach_instruction/hook_attach_api/enable/disable/remove、event_subscribe/unsubscribe/emit、mod_symbol
- 指令 hook 上下文：`SpindleCpuContext`、`SpindleInstructionHookCallback`、`SPINDLE_HOOK_CONTEXT_ABI_VERSION = 1`（保存 GPR/RFLAGS/XMM0–XMM5/MXCSR，回调返回下一跳地址；rsp/rip 为只读；回调必须 noexcept 且不依赖 AVX 高位状态）
- 能力探测宏：`SPINDLE_API_HAS(api, member)`
- SpindleHookOptions / SpindleEventCallback / SpindleHookHandle / SpindleSubscription
- SPINDLE_MOD_EXPORT 导出宏
- Loader UI 事件（追加）：`SPINDLE_EVENT_CONFIG_CHANGED`（`SpindleConfigChangedEvent { mod_id, config_file, key }`）、`SPINDLE_EVENT_OVERLAY_VISIBILITY`（`SpindleOverlayVisibilityEvent { visible }`）与 `SPINDLE_EVENT_TOAST`（`SpindleToastEvent { title, message, keycap, severity, duration_ms }`，Mod 可主动触发游戏右侧 Toast，面板关闭时也显示），`SPINDLE_EVENT_ABI_VERSION = 1`；配合 Mod 目录中的 `spindle.ui.json` 生成配置页并触发热重载，见 [docs/MODDING.md](../../../docs/MODDING.md) §6

Genshin 专用 API 在独立头文件 `spindle/genshin.h` 中，由 `SpindleModContext::adapter_api` 暴露：

- `SpindleGenshinApi`：`set_target_frame_rate` / `get_target_frame_rate`
- `SpindleGenshinFrameEvent`：`genshin:game_ready` 与 `genshin:frame_end` 的 payload
- 便捷函数 `spindle_genshin_api(context)`

完整开发说明见 [docs/MODDING.md](../../../docs/MODDING.md)。
