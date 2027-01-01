use spindle_game_server::{preview_switch, switch_server, ServerScheme, SwitchOptions};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;

fn hardlink_tree(src: &Path, dst: &Path) -> Result<(), String> {
    fs::create_dir_all(dst).map_err(|e| format!("mkdir {}: {e}", dst.display()))?;
    for entry in fs::read_dir(src).map_err(|e| format!("read_dir {}: {e}", src.display()))? {
        let entry = entry.map_err(|e| e.to_string())?;
        let name = entry.file_name();
        if name == ".spindle-server-switch" {
            continue;
        }
        let from = entry.path();
        let to = dst.join(&name);
        let meta = fs::metadata(&from).map_err(|e| e.to_string())?;
        if meta.is_dir() {
            hardlink_tree(&from, &to)?;
        } else if meta.is_file() {
            fs::hard_link(&from, &to)
                .map_err(|e| format!("hard_link {} -> {}: {e}", from.display(), to.display()))?;
        }
    }
    Ok(())
}

#[test]
#[ignore = "hardlinks the full live 7.3.0 client into out/ and downloads ~263 MiB of OS chunks"]
fn live_os_conversion() {
    let Some(source) = std::env::var_os("SPINDLE_LIVE_GAME_DIR").map(PathBuf::from) else {
        eprintln!("SPINDLE_LIVE_GAME_DIR not set; skipping");
        return;
    };
    if !source.join("YuanShen.exe").is_file() {
        eprintln!("live CN client not found at {}; skipping", source.display());
        return;
    }
    let repo = Path::new(env!("CARGO_MANIFEST_DIR")).join("..").join("..");
    let work = repo.join("out").join("live-os-switch-test");
    if work.exists() {
        let _ = fs::remove_dir_all(&work);
    }
    hardlink_tree(&source, &work).expect("clone via hardlinks");
    let opts = SwitchOptions::default();

    let preview = preview_switch(&work, ServerScheme::Global, &opts).expect("preview");
    eprintln!(
        "preview: changed={} added={} removed={} download={} MiB chunks={} reused={} blockers={:?}",
        preview.changed_files,
        preview.added_files,
        preview.removed_files,
        preview.download_bytes / (1024 * 1024),
        preview.download_chunks,
        preview.reused_chunks,
        preview.blockers
    );
    assert!(preview.blockers.is_empty());
    assert!(preview.need_branch_conversion);
    assert!(preview.added_files >= 1);
    assert!(preview.removed_files >= 1);

    let cancel = AtomicBool::new(false);
    let start = std::time::Instant::now();
    let result = switch_server(&work, ServerScheme::Global, &opts, &cancel, |p| {
        if p.phase == "applying" || p.phase == "staging" || p.phase == "done" {
            eprintln!("[{}] {} {}", p.phase, p.percent.round(), p.message);
        }
    })
    .expect("switch to os");
    eprintln!("switch finished in {:?}", start.elapsed());
    assert_eq!(result.state.current, "os");
    assert!(work.join("GenshinImpact.exe").is_file());
    assert!(!work.join("YuanShen.exe").exists());
    assert!(work.join("GenshinImpact_Data").is_dir());
    assert!(!work.join("YuanShen_Data").exists());
    assert_eq!(
        fs::metadata(work.join("GenshinImpact.exe")).unwrap().len(),
        365_295_016
    );
    assert_eq!(
        fs::metadata(work.join("mhypbase.dll")).unwrap().len(),
        27_542_904
    );
    let config = fs::read_to_string(work.join("config.ini")).expect("config");
    assert!(config.contains("channel=1"));
    assert!(config.contains("sub_channel=0"));
    assert!(config.contains("cps=mihoyo"));
    assert!(config.contains("hk4e_global"));
    assert!(!work.join(".spindle-server-switch").exists());

    let reverse = preview_switch(&work, ServerScheme::CnOfficial, &opts).expect("reverse preview");
    eprintln!(
        "reverse preview: changed={} added={} removed={} download={} MiB",
        reverse.changed_files,
        reverse.added_files,
        reverse.removed_files,
        reverse.download_bytes / (1024 * 1024)
    );
    assert_eq!(reverse.from, "os");
    assert_eq!(reverse.to, "cn");
    assert!(
        reverse.blockers.is_empty(),
        "reverse blockers: {:?}",
        reverse.blockers
    );
    assert!(reverse.need_branch_conversion);

    let _ = fs::remove_dir_all(&work);
}
