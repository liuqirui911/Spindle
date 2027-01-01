use serde::{Deserialize, Serialize};
use std::path::Path;

pub const GAME_EXE_CN: &str = "YuanShen.exe";
pub const GAME_EXE_OS: &str = "GenshinImpact.exe";
pub const DATA_DIR_CN: &str = "YuanShen_Data";
pub const DATA_DIR_OS: &str = "GenshinImpact_Data";

pub const HYP_CN: &str = "https://hyp-api.mihoyo.com/hyp/hyp-connect/api";
pub const HYP_OS: &str = "https://sg-hyp-api.hoyoverse.com/hyp/hyp-connect/api";
pub const SOPHON_CN: &str = "https://downloader-api.mihoyo.com/downloader/sophon_chunk/api";
pub const SOPHON_OS: &str = "https://sg-downloader-api.hoyoverse.com/downloader/sophon_chunk/api";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ServerScheme {
    #[serde(rename = "cn")]
    CnOfficial,
    #[serde(rename = "bili")]
    Bili,
    #[serde(rename = "os")]
    Global,
}

impl ServerScheme {
    pub const ALL: [ServerScheme; 3] = [
        ServerScheme::CnOfficial,
        ServerScheme::Bili,
        ServerScheme::Global,
    ];

    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "cn" | "official" | "cn_official" => Ok(Self::CnOfficial),
            "bili" | "bilibili" | "b站" | "b服" => Ok(Self::Bili),
            "os" | "global" | "oversea" | "international" | "国际服" => Ok(Self::Global),
            other => Err(format!("未知服务器目标：{other}")),
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            Self::CnOfficial => "cn",
            Self::Bili => "bili",
            Self::Global => "os",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::CnOfficial => "国服官服",
            Self::Bili => "B 服",
            Self::Global => "国际服",
        }
    }

    pub fn description(self) -> &'static str {
        match self {
            Self::CnOfficial => "米哈游国服官服渠道，使用 YuanShen.exe 与 YuanShen_Data",
            Self::Bili => "哔哩哔哩渠道，官方渠道 SDK + YuanShen.exe",
            Self::Global => "HoYoVerse 国际服，使用 GenshinImpact.exe 与 GenshinImpact_Data",
        }
    }

    pub fn is_oversea(self) -> bool {
        matches!(self, Self::Global)
    }

    pub fn extra_sdk(self) -> bool {
        matches!(self, Self::Bili)
    }

    /// CN-like branch for manifest comparison: Bilibili shares the CN resource build.
    pub fn content_branch(self) -> Self {
        match self {
            Self::Bili => Self::CnOfficial,
            other => other,
        }
    }

    pub fn channel(self) -> u32 {
        match self {
            Self::Bili => 14,
            _ => 1,
        }
    }

    pub fn sub_channel(self) -> u32 {
        match self {
            Self::CnOfficial => 1,
            _ => 0,
        }
    }

    pub fn cps(self) -> &'static str {
        match self {
            Self::Bili => "bilibili",
            _ => "mihoyo",
        }
    }

    pub fn business(self) -> &'static str {
        match self {
            Self::Global => "hk4e_global",
            _ => "hk4e_cn",
        }
    }

    pub fn launcher_id(self) -> &'static str {
        match self {
            Self::CnOfficial => "jGHBHlcOq1",
            Self::Bili => "umfgRO5gh5",
            Self::Global => "VYTpXlbWo8",
        }
    }

    pub fn game_id(self) -> &'static str {
        match self {
            Self::CnOfficial => "1Z8W5NHUQb",
            Self::Bili => "T2S0Gz4Dr2",
            Self::Global => "gopR6Cufr3",
        }
    }

    pub fn hyp_base(self) -> &'static str {
        if self.is_oversea() {
            HYP_OS
        } else {
            HYP_CN
        }
    }

    pub fn sophon_base(self) -> &'static str {
        if self.is_oversea() {
            SOPHON_OS
        } else {
            SOPHON_CN
        }
    }

    pub fn exe_name(self) -> &'static str {
        if self.is_oversea() {
            GAME_EXE_OS
        } else {
            GAME_EXE_CN
        }
    }

    pub fn data_dir(self) -> &'static str {
        if self.is_oversea() {
            DATA_DIR_OS
        } else {
            DATA_DIR_CN
        }
    }

    pub fn scheme_info(self) -> SchemeInfo {
        SchemeInfo {
            id: self.id().to_string(),
            label: self.label().to_string(),
            description: self.description().to_string(),
            exe_name: self.exe_name().to_string(),
            data_dir: self.data_dir().to_string(),
            channel: self.channel(),
            sub_channel: self.sub_channel(),
            cps: self.cps().to_string(),
            extra_sdk: self.extra_sdk(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SchemeInfo {
    pub id: String,
    pub label: String,
    pub description: String,
    pub exe_name: String,
    pub data_dir: String,
    pub channel: u32,
    pub sub_channel: u32,
    pub cps: String,
    pub extra_sdk: bool,
}

pub fn language_categories() -> &'static [(&'static str, &'static str)] {
    &[
        ("zh-cn", "Audio_Chinese_pkg_version"),
        ("en-us", "Audio_English(US)_pkg_version"),
        ("ja-jp", "Audio_Japanese_pkg_version"),
        ("ko-kr", "Audio_Korean_pkg_version"),
    ]
}

/// Return manifest categories that match installed audio markers, in a stable order.
pub fn installed_categories(game_dir: &Path) -> Vec<String> {
    let mut out = vec!["game".to_string()];
    for (category, marker) in language_categories() {
        if game_dir.join(marker).is_file() {
            out.push((*category).to_string());
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_aliases_and_maps_constants() {
        assert_eq!(ServerScheme::parse("CN").unwrap(), ServerScheme::CnOfficial);
        assert_eq!(ServerScheme::parse("bilibili").unwrap(), ServerScheme::Bili);
        assert_eq!(ServerScheme::parse("global").unwrap(), ServerScheme::Global);
        assert!(ServerScheme::parse("unknown").is_err());
        assert_eq!(
            ServerScheme::Bili.content_branch(),
            ServerScheme::CnOfficial
        );
        assert_eq!(ServerScheme::Bili.channel(), 14);
        assert_eq!(ServerScheme::Bili.cps(), "bilibili");
        assert_eq!(ServerScheme::Global.business(), "hk4e_global");
        assert_eq!(ServerScheme::Global.exe_name(), GAME_EXE_OS);
    }
}
