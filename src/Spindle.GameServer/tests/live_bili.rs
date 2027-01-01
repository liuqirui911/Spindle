use spindle_game_server::{preview_switch, switch_server, ServerScheme, SwitchOptions};
use std::fs;
use std::sync::atomic::AtomicBool;

#[test]
#[ignore = "downloads the official Bilibili channel SDK (~81 MiB) from the network"]
fn live_bilibili_switch_roundtrip() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("Genshin Impact Game");
    fs::create_dir_all(root.join("YuanShen_Data").join("Plugins")).unwrap();
    fs::write(root.join("YuanShen.exe"), b"fake-exe").unwrap();
    fs::write(root.join("gid_ver"), b"7.3.0").unwrap();
    let opts = SwitchOptions {
        cache_dir: Some(dir.path().join("cache")),
    };

    let preview = preview_switch(&root, ServerScheme::Bili, &opts).unwrap();
    assert_eq!(preview.from, "cn");
    assert_eq!(preview.to, "bili");
    assert_eq!(preview.sdk_action, "install");
    assert!(
        preview.blockers.is_empty(),
        "blockers: {:?}",
        preview.blockers
    );
    assert_eq!(preview.sdk_download_bytes, 84_988_032);

    let cancel = AtomicBool::new(false);
    let result = switch_server(&root, ServerScheme::Bili, &opts, &cancel, |_| {}).unwrap();
    assert_eq!(result.state.current, "bili");
    assert!(result.branch_converted == false);
    let config = fs::read_to_string(root.join("config.ini")).unwrap();
    assert!(config.contains("channel=14"));
    assert!(config.contains("sub_channel=0"));
    assert!(config.contains("cps=bilibili"));
    assert!(config.contains("plugin_sdk_version=5.0.4"));
    assert!(root.join("sdk_pkg_version").is_file());
    assert!(root.join("YuanShen_Data/Plugins/PCGameSDK.dll").is_file());
    assert!(root
        .join("YuanShen_Data/Plugins/BLPlatform64/PCGamePlatform.exe")
        .is_file());

    let back = preview_switch(&root, ServerScheme::CnOfficial, &opts).unwrap();
    assert_eq!(back.from, "bili");
    assert_eq!(back.sdk_action, "remove");
    let result2 = switch_server(&root, ServerScheme::CnOfficial, &opts, &cancel, |_| {}).unwrap();
    assert_eq!(result2.state.current, "cn");
    assert!(!root.join("sdk_pkg_version").exists());
    assert!(!root.join("YuanShen_Data/Plugins/PCGameSDK.dll").exists());
    let config2 = fs::read_to_string(root.join("config.ini")).unwrap();
    assert!(config2.contains("channel=1"));
    assert!(config2.contains("sub_channel=1"));
    assert!(config2.contains("cps=mihoyo"));
    assert!(!config2.contains("plugin_sdk_version"));
    assert!(!root.join(".spindle-server-switch").exists());
}
