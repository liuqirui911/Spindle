use spindle_game_server::{preview_switch, ServerScheme, SwitchOptions};
use std::path::Path;

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("usage: preview <game_dir> <cn|bili|os>");
        std::process::exit(2);
    }
    let target = ServerScheme::parse(&args[2]).expect("valid target");
    let preview = preview_switch(Path::new(&args[1]), target, &SwitchOptions::default())
        .expect("preview failed");
    println!("{}", serde_json::to_string_pretty(&preview).unwrap());
}
