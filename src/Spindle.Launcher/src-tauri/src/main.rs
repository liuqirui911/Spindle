#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--scan-game-exe" {
            let out_path = args.next().unwrap_or_default();
            let code = if out_path.trim().is_empty() {
                1
            } else {
                spindle_launcher_lib::run_cli_game_scan(&out_path)
            };
            std::process::exit(code);
        }
    }
    spindle_launcher_lib::run()
}
