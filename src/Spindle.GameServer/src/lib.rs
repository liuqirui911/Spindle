//! Server switching domain library for Spindle Launcher.
//! This crate is intentionally independent from Tauri and from Spindle.Runtime:
//! it performs metadata queries, manifest diffing, SDK installation and transactional
//! file replacement before the game starts.

mod config;
mod detect;
mod manifest;
mod model;
mod net;
mod plan;
mod scheme;
mod sdk;
mod switch;
mod transaction;
mod workflow;

pub use detect::{detect_scheme, inspect_server};
pub use model::{
    default_progress, scheme_info_list, PreviewChange, ServerProgress, ServerState, SwitchOptions,
    SwitchPreview, SwitchResult,
};
pub use scheme::ServerScheme;
pub use switch::switch_server;
pub use transaction::{has_pending_recovery, recover_pending};
pub use workflow::preview_switch;

pub fn detect_game_server(game_dir: &std::path::Path) -> ServerState {
    inspect_server(game_dir)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn public_api_detects_schemes_from_paths() {
        let dir = tempfile::tempdir().unwrap();
        fs::write(dir.path().join("YuanShen.exe"), b"exe").unwrap();
        fs::create_dir_all(dir.path().join("YuanShen_Data")).unwrap();
        let state = detect_game_server(dir.path());
        assert_eq!(state.current, "cn");
        assert_eq!(state.schemes.len(), 3);
        assert_eq!(detect_scheme(dir.path()), ServerScheme::CnOfficial);
    }
}
