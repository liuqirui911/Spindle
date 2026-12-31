# Spindle.Bridge.Mys

MIT 许可的纯 Rust 协议桥接库（`spindle-bridge-mys`），为 `Spindle.Launcher` 提供米游社（Hyperion `2.121.0`）协议适配、官方资讯拉取、DS 签名、凭证保护与常用 BBS/原神接口封装。

本模块与 `src/Spindle.Runtime/`（GNU AGPL v3.0）完全解耦，不依赖任何游戏注入或原生 Hook 组件。

## 模块说明

- `config.rs`：`2.121.0` 客户端常量、盐值集合、`V2_PATHS` 白名单、`DeviceProfile`（默认随机生成 `device_id`，不内置任何个人设备 ID/凭证）。
- `ds.rs`：
  - `decode_int_array`：`BuildConfig` 混淆 `int[32]` 盐值解码。
  - `ds_v1` / `ds_v1_with`：默认 HTTP `DS_V1`（`r` 为 6 位 `[0-9a-p]`）。
  - `ds_v2` / `ds_v2_with`：服务端实际接受的单次 MD5 `DS_V2`（`r` 在 `100001..=200000`）。
  - `ds_v2_native_compat`：仅用于核对 `libxxxxxx.so`（`a2222`）/ `libxxxx.so`（`b5555`）原生双次 MD5 + `r` 偏移 `254632983` 的分析向量；**在线服务端会以 `-10001` 拒绝该格式**，因此 `MysClient` 生产请求始终使用单次 MD5 `ds_v2`。
  - `account_ds` / `account_ds_with`：Account SDK（Porte）DS（`r` 为 6 位 `[a-zA-Z0-9]`）。
  - `should_use_ds_v2` / `sort_and_encode_query` / `canonicalize_query_string`：对齐 `DSHeaderInterceptor` 与 `ParamsSortInterceptor`。
- `auth.rs`：`MysCredentials` 解析与脱敏 `Debug` 输出；Windows 平台支持 DPAPI 加密持久化（`save_credentials_protected` / `load_credentials_protected`）。
- `rsa_crypto.rs`：Porte Account SDK 2.44.0 的 RSA-1024 公钥与 PKCS#1 v1.5 + 单行 Base64（`NO_WRAP`）字段加密（`encrypt_passport_field` / `encrypt_with_spki_b64`）。
- `passport.rs`：
  - 短信登录：`send_login_captcha`（`createLoginCaptcha`）与 `login_by_mobile_captcha`（字段保序、不带 `x-rpc-aigis`）。
  - 密码登录：`login_by_password`（RSA 加密 `account`/`password` + `x-rpc-aigis`）。
  - AIGIS / 风控解析：`parse_aigis_header`、`build_aigis_ticket`（`session_id;base64`）、`parse_risk_verify_header`（`-3101` / `-3235` 分支）。
  - 换票：`get_cookie_account_info_by_stoken`、`get_ltoken_by_stoken`（GET 请求 DS 固定按 `b={}` 计算）、`complete_web_tokens`。
  - 扫码登录（推荐）：`create_passport_qr_login` / `query_passport_qr_login`（Porte App `token_types=1`，直出 `stoken` + `mid`）；旧版 Panda `create_qr_login` / `query_qr_login` / `get_token_by_game_token` 仅作兼容保留（线上 `getTokenByGameToken` 当前返回 `-5300`）。
- `game_login.rs`：使用米游社账号 `stoken` 为 PC 原神代扫码确认登录，同时支持 Panda（`getGameToken` → `scan` → `confirm`，若返回 `passport_qr_url` 自动转发）与 Porte Passport（`scanQRLogin` → `confirmQRLogin`）。
- `client.rs`：仅走 IPv4 的 `MysClient`，自动附加 `x-rpc-*` 请求头、`cookie: stuid=...;stoken=...;mid=...;`、`DS` 头，剥离内部 `dsType` 覆盖头，并按 `retcode` 映射到强类型 `MysError`（`-100` / `-10001` / `1034` / `-3101` / `-3235` / `1008`）。
- `bbs.rs`：常用接口封装：
  - `query_sign_in_status`（`GET /apihub/sapi/querySignInStatus`，`DS_V1`）
  - `sign_in`（`POST /apihub/app/api/signIn`，`DS_V2`）
  - `get_user_full_info`（`GET /user/api/getUserFullInfo`，`DS_V1`）
  - `get_user_missions_state`（`GET /apihub/sapi/getUserMissionsState`，`DS_V1`）
  - `get_user_game_roles_by_stoken`（`GET /binding/api/getUserGameRolesByStoken`，`DS_V1`）
  - `get_genshin_widget_v2`（`GET /game_record/app/genshin/aapi/widget/v2`，`DS_V2`）
  - `get_game_record_card`（`GET /game_record/card/api/getGameRecordCard`，`DS_V1`）
- `news.rs`：官方资讯拉取（活动 / 公告 / 资讯），支持 10 分钟内存缓存与原子磁盘缓存回退。
- `models.rs`：统一 `ApiEnvelope<T>` 与 camelCase DTO（与 `Spindle.Launcher` Tauri IPC 直接兼容）。

## 验证

```powershell
Set-Location D:\Spindle\src\Spindle.Bridge.Mys
cargo test
```

## 许可证

MIT License（见 [LICENSE](LICENSE)）。
