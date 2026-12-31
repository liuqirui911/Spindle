use spindle_bridge_mys::auth::{load_credentials_protected, save_credentials_protected};
use spindle_bridge_mys::{render_qr_svg, MysClient, MysConfig, PassportQrStatus};
use std::env;
use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

fn write_qr_html(path: &PathBuf, svg: &str, ticket_prefix: &str) -> Result<(), String> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let html = format!(
        r#"<!doctype html>
<html lang="zh-CN">
<head>
<meta charset="utf-8">
<title>Spindle · 米游社扫码登录测试</title>
<style>
  body {{
    margin: 0;
    min-height: 100vh;
    display: flex;
    align-items: center;
    justify-content: center;
    background: #0e0c0e;
    color: #e8e6ea;
    font-family: "HarmonyOS Sans SC", "Microsoft YaHei UI", sans-serif;
  }}
  .card {{
    background: #141114;
    border: 1px solid #2b262c;
    border-radius: 16px;
    padding: 28px 32px;
    text-align: center;
    box-shadow: 0 20px 60px rgba(0,0,0,0.45);
  }}
  h1 {{ font-size: 18px; margin: 0 0 8px; font-weight: 600; }}
  p {{ font-size: 13px; color: #a7a1aa; margin: 0 0 18px; }}
  .qr {{ display: inline-block; padding: 12px; background: #fff; border-radius: 12px; }}
  .meta {{ margin-top: 14px; font-size: 12px; color: #7e7782; }}
</style>
</head>
<body>
  <div class="card">
    <h1>使用米游社 App 扫码登录</h1>
    <p>有效期约 2 分钟 · 仅用于本地测试，不会打印或保存明文凭证</p>
    <div class="qr">{svg}</div>
    <div class="meta">ticket: {ticket_prefix}...</div>
  </div>
</body>
</html>"#
    );
    fs::write(path, html).map_err(|e| e.to_string())
}

fn mask_uid(uid: &str) -> String {
    let chars: Vec<char> = uid.chars().collect();
    if chars.len() <= 3 {
        return "***".to_string();
    }
    let tail: String = chars[chars.len() - 3..].iter().collect();
    format!("***{tail}")
}

#[tokio::main]
async fn main() {
    let mut qr_html: Option<PathBuf> = None;
    let mut auto_open = false;
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--qr-html" => {
                if let Some(p) = args.next() {
                    qr_html = Some(PathBuf::from(p));
                }
            }
            "--open" => auto_open = true,
            _ => {}
        }
    }

    let client = MysClient::new(MysConfig::default()).expect("create MysClient");
    let qr = match client.create_passport_qr_login().await {
        Ok(q) => q,
        Err(e) => {
            eprintln!("[ERR] create_passport_qr_login 失败: {e}");
            std::process::exit(1);
        }
    };
    let ticket_prefix: String = qr.ticket.chars().take(8).collect();
    println!("[OK] 已创建米游社二维码 ticket={ticket_prefix}...（有效期约 120s）");

    if let Some(ref path) = qr_html {
        let svg = render_qr_svg(&qr.url, 320).expect("render svg");
        write_qr_html(path, &svg, &ticket_prefix).expect("write html");
        println!("[OK] 二维码页面已写入: {}", path.display());
        #[cfg(windows)]
        if auto_open {
            let _ = std::process::Command::new("cmd")
                .args(["/C", "start", "", &path.to_string_lossy()])
                .spawn();
        }
    }

    let deadline = Instant::now() + Duration::from_secs(130);
    let mut last_state = String::new();
    let session = loop {
        if Instant::now() >= deadline {
            eprintln!("[TIMEOUT] 等待扫码超时");
            std::process::exit(2);
        }
        match client.query_passport_qr_login(&qr.ticket).await {
            Ok(PassportQrStatus::Created) => {
                if last_state != "Created" {
                    println!("[STATE] Created - 等待扫码...");
                    last_state = "Created".to_string();
                }
            }
            Ok(PassportQrStatus::Scanned) => {
                if last_state != "Scanned" {
                    println!("[STATE] Scanned - 已扫码，请在手机端确认登录...");
                    last_state = "Scanned".to_string();
                }
            }
            Ok(PassportQrStatus::Confirmed(s)) => {
                println!("[STATE] Confirmed - 登录确认成功");
                break s;
            }
            Ok(PassportQrStatus::Expired) => {
                eprintln!("[EXPIRED] 二维码已过期，请重新运行");
                std::process::exit(3);
            }
            Err(e) => {
                eprintln!("[WARN] 轮询失败: {e}");
            }
        }
        tokio::time::sleep(Duration::from_secs(2)).await;
    };

    let mut creds = session.to_credentials();
    println!(
        "[OK] 会话已建立: account_name={}, token_type={}, need_realperson={}, {}",
        session.account_name,
        session.token_type,
        session.need_realperson,
        creds.redacted_summary()
    );

    match client.complete_web_tokens(&mut creds).await {
        Ok(()) => println!(
            "[OK] stoken -> cookie_token_v2 / ltoken_v2 换票成功 (b={{}} GET DS): {}",
            creds.redacted_summary()
        ),
        Err(e) => eprintln!("[ERR] Web Token 换票失败: {e}"),
    }

    client.set_credentials(Some(creds.clone()));

    match client.query_sign_in_status(2).await {
        Ok(st) => println!(
            "[OK] query_sign_in_status(2): is_signed={}, total_sign_day={:?}",
            st.is_signed, st.total_sign_day
        ),
        Err(e) => eprintln!("[ERR] query_sign_in_status 失败: {e}"),
    }

    match client.get_user_game_roles_by_stoken(Some("hk4e_cn")).await {
        Ok(roles) => {
            println!("[OK] 原神绑定角色数: {}", roles.len());
            for role in &roles {
                println!(
                    "     - region={} ({}) lv={} uid={}",
                    role.region_name,
                    role.region,
                    role.level,
                    mask_uid(&role.game_uid)
                );
            }
        }
        Err(e) => eprintln!("[ERR] get_user_game_roles_by_stoken 失败: {e}"),
    }

    match client.get_genshin_widget_v2().await {
        Ok(w) => println!(
            "[OK] get_genshin_widget_v2 (单次 MD5 DS_V2): resin={}/{}, tasks={}/{}, expeditions={}/{}",
            w.current_resin,
            w.max_resin,
            w.finished_task_num,
            w.total_task_num,
            w.current_expedition_num,
            w.max_expedition_num
        ),
        Err(e) => eprintln!("[ERR] get_genshin_widget_v2 失败: {e}"),
    }

    let tmp_dpapi = std::env::temp_dir().join(format!("spindle-mys-qr-dpapi-{}.dat", std::process::id()));
    match save_credentials_protected(&tmp_dpapi, &creds)
        .and_then(|()| load_credentials_protected(&tmp_dpapi))
    {
        Ok(Some(loaded)) if loaded == creds => {
            println!("[OK] DPAPI 加密持久化往返校验通过（临时文件已删除）");
        }
        Ok(_) => eprintln!("[ERR] DPAPI 往返校验数据不一致"),
        Err(e) => eprintln!("[ERR] DPAPI 往返校验失败: {e}"),
    }
    let _ = fs::remove_file(&tmp_dpapi);
}
