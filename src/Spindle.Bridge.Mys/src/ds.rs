use crate::error::MysError;
use chrono::Utc;
use percent_encoding::{percent_decode_str, utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use uuid::Uuid;

/// Constant offset applied to `r` inside native `libxxxxxx.so` (`a2222`) / `libxxxx.so` (`b5555`).
pub const DS2_NATIVE_R_OFFSET: u32 = 254_632_983;

const DS_V1_ALPHABET: &[u8; 16] = b"0123456789abcdef";
const ACCOUNT_ALPHABET: &[u8; 62] =
    b"abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789";

/// RFC 3986 unreserved characters (`A-Za-z0-9-_.~`) stay unencoded in canonical query strings.
const QUERY_ENCODE_SET: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'_')
    .remove(b'.')
    .remove(b'~');

/// DS signing mode selection for a request.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DsType {
    /// Follow `dsType` header override (if any) or `v2_paths` whitelist; otherwise `DS_V1`.
    Auto,
    /// Force `DS_V1` with `salts.http_v1`.
    V1,
    /// Force server-accepted single-MD5 `DS_V2` with `salts.http_v2`.
    V2,
    /// Account SDK (Porte) DS with `salts.account_prod`.
    AccountProd,
    /// Account SDK (Porte) DS with `salts.account_dev`.
    AccountDev,
    /// Do not attach a `DS` header.
    None,
}

/// Decode a Miyoushe `BuildConfig` obfuscated `int[32]` salt array into ASCII.
pub fn decode_int_array(arr: &[i32]) -> Result<String, MysError> {
    let mut out = String::with_capacity(arr.len());
    for &v in arr {
        let c = if v < 0 {
            let neg = -(v as i64);
            if neg >= 729 {
                let exp = (neg as f64).ln() / 3.0_f64.ln() - 6.0;
                exp.round() as i32 + 48
            } else {
                !v
            }
        } else {
            v / 3 + 48
        };
        if !(0..=127).contains(&c) {
            return Err(MysError::Crypto(format!(
                "decoded salt byte out of ASCII range: {c} (from {v})"
            )));
        }
        out.push(c as u8 as char);
    }
    Ok(out)
}

/// Lowercase 32-character hexadecimal MD5 digest of `input`.
pub fn md5_hex(input: &str) -> String {
    format!("{:x}", md5::compute(input.as_bytes()))
}

fn unix_timestamp() -> i64 {
    Utc::now().timestamp()
}

/// Generate a 6-character random nonce from `[0-9a-p]`.
///
/// The original app draws from `[0-9a-p]` (26 chars); using `[0-9a-f]` (16 chars)
/// stays strictly inside that character set with zero modulo bias from UUIDv4 nibbles.
fn random_ds_v1_r() -> String {
    let bytes = *Uuid::new_v4().as_bytes();
    let mut out = String::with_capacity(6);
    for i in 0..3 {
        let b = bytes[i];
        out.push(DS_V1_ALPHABET[(b >> 4) as usize] as char);
        out.push(DS_V1_ALPHABET[(b & 0x0f) as usize] as char);
    }
    out
}

/// Generate a random integer in `100001..=200000` for `DS_V2`.
fn random_ds_v2_r() -> u32 {
    let b = *Uuid::new_v4().as_bytes();
    let raw = u32::from_le_bytes([b[0], b[1], b[2], b[3]]);
    100_001 + (raw % 100_000)
}

/// Generate a 6-character random nonce from `[a-zA-Z0-9]` for Account SDK DS.
fn random_account_r() -> String {
    let mut out = String::with_capacity(6);
    while out.len() < 6 {
        for b in Uuid::new_v4().as_bytes() {
            // Rejection sampling: 248 = 62 * 4 eliminates modulo bias.
            if *b < 248 {
                out.push(ACCOUNT_ALPHABET[(*b % 62) as usize] as char);
                if out.len() == 6 {
                    break;
                }
            }
        }
    }
    out
}

/// Compute `DS_V1` with the current Unix timestamp and a fresh nonce.
pub fn ds_v1(salt: &str) -> String {
    let r = random_ds_v1_r();
    ds_v1_with(salt, unix_timestamp(), &r)
}

/// Compute `DS_V1` deterministically for a given timestamp `t` and nonce `r`.
pub fn ds_v1_with(salt: &str, t: i64, r: &str) -> String {
    let digest = md5_hex(&format!("salt={salt}&t={t}&r={r}"));
    format!("{t},{r},{digest}")
}

/// Compute server-accepted single-MD5 `DS_V2` with the current timestamp and a fresh nonce.
///
/// Live Miyoushe servers validate single-MD5 `DS_V2` (`r` in `100001..=200000`).
pub fn ds_v2(salt: &str, body: &str, query: &str) -> String {
    ds_v2_with(salt, body, query, unix_timestamp(), random_ds_v2_r())
}

/// Compute server-accepted single-MD5 `DS_V2` deterministically.
pub fn ds_v2_with(salt: &str, body: &str, query: &str, t: i64, r: u32) -> String {
    let digest = md5_hex(&format!("salt={salt}&t={t}&r={r}&b={body}&q={query}"));
    format!("{t},{r},{digest}")
}

/// Reproduce the native `libxxxxxx.so` (`a2222`) / `libxxxx.so` (`b5555`) double-MD5 output.
///
/// **Verification/analysis only**: live servers reject this format with `retcode = -10001`.
/// Production requests in `MysClient` always send single-MD5 [`ds_v2`].
pub fn ds_v2_native_compat(salt: &str, body: &str, query: &str, t: i64, r_out: u32) -> String {
    let r_in = r_out.wrapping_add(DS2_NATIVE_R_OFFSET);
    let inner = md5_hex(&format!("salt={salt}&t={t}&r={r_in}&b={body}&q={query}"));
    let outer = md5_hex(&inner);
    format!("{t},{r_out},{outer}")
}

/// Compute Porte Account SDK DS with the current timestamp and a fresh `[a-zA-Z0-9]{6}` nonce.
pub fn account_ds(salt: &str, body_json: &str) -> String {
    let r = random_account_r();
    account_ds_with(salt, body_json, unix_timestamp(), &r)
}

/// Compute Porte Account SDK DS deterministically.
pub fn account_ds_with(salt: &str, body_json: &str, t: i64, r: &str) -> String {
    let digest = md5_hex(&format!("salt={salt}&t={t}&r={r}&b={body_json}&q="));
    format!("{t},{r},{digest}")
}

/// Replicate `DSHeaderInterceptor` selection logic:
/// - If an explicit `dsType` header is present, use `DS_V2` iff it equals `"DS_V2"`.
/// - Otherwise use `DS_V2` iff `path` is listed in `v2_paths`.
pub fn should_use_ds_v2(path: &str, ds_type_header: Option<&str>, v2_paths: &[String]) -> bool {
    if let Some(value) = ds_type_header {
        return value == "DS_V2";
    }
    v2_paths.iter().any(|p| p == path)
}

/// Sort query parameters by key ascending (stable) and RFC 3986 percent-encode them.
///
/// Mirrors `ParamsSortInterceptor` so the exact same string is used on the wire and in `DS_V2`.
pub fn sort_and_encode_query(params: &[(&str, &str)]) -> String {
    if params.is_empty() {
        return String::new();
    }
    let mut sorted: Vec<(&str, &str)> = params.to_vec();
    sorted.sort_by(|a, b| a.0.cmp(b.0));
    sorted
        .into_iter()
        .map(|(k, v)| {
            let ek = utf8_percent_encode(k, QUERY_ENCODE_SET);
            let ev = utf8_percent_encode(v, QUERY_ENCODE_SET);
            format!("{ek}={ev}")
        })
        .collect::<Vec<_>>()
        .join("&")
}

/// Parse an existing raw query string, decode components, and return its canonical sorted form.
pub fn canonicalize_query_string(raw_query: &str) -> String {
    if raw_query.is_empty() {
        return String::new();
    }
    let trimmed = raw_query.strip_prefix('?').unwrap_or(raw_query);
    let mut decoded: Vec<(String, String)> = Vec::new();
    for segment in trimmed.split('&') {
        if segment.is_empty() {
            continue;
        }
        let (k, v) = match segment.split_once('=') {
            Some((k, v)) => (k, v),
            None => (segment, ""),
        };
        let dk = percent_decode_str(k).decode_utf8_lossy().into_owned();
        let dv = percent_decode_str(v).decode_utf8_lossy().into_owned();
        decoded.push((dk, dv));
    }
    let refs: Vec<(&str, &str)> = decoded
        .iter()
        .map(|(k, v)| (k.as_str(), v.as_str()))
        .collect();
    sort_and_encode_query(&refs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::{DEFAULT_V2_PATHS, SALT_HTTP_V1, SALT_HTTP_V2, SALT_JS_DS1, SALT_JS_V2};

    const K2_M: [i32; 32] = [
        -1594323, -4782969, -59049, -59049, -6561, -6561, -729, 156, -2187, -19683, -100, -59049,
        -102, -1594323, -1594323, 150, 156, 150, -102, -2187, -177147, -59049, 156, -14348907,
        -177147, -2187, -59049, -1594323, 156, -4782969, 156, -531441,
    ];
    const K2_N: [i32; 32] = [
        156, -729, -1594323, -102, -98, -177147, -19683, -59049, 150, -59049, 156, -102, -531441,
        -729, -531441, -6561, -59049, -102, -531441, 162, 156, -102, -98, -98, 150, -4782969,
        -14348907, -19683, -100, -6561, 162, -531441,
    ];

    #[test]
    fn decodes_k2_m_and_k2_n_salts() {
        assert_eq!(decode_int_array(&K2_M).expect("K2_M decode"), SALT_HTTP_V1);
        assert_eq!(decode_int_array(&K2_N).expect("K2_N decode"), SALT_JS_DS1);
    }

    #[test]
    fn computes_ds_v1_vector_and_format() {
        let fixed = ds_v1_with(SALT_HTTP_V1, 1_700_000_000, "abcdef");
        let expected_hash = md5_hex(&format!("salt={SALT_HTTP_V1}&t=1700000000&r=abcdef"));
        assert_eq!(fixed, format!("1700000000,abcdef,{expected_hash}"));

        let random = ds_v1(SALT_HTTP_V1);
        let parts: Vec<&str> = random.split(',').collect();
        assert_eq!(parts.len(), 3);
        assert!(parts[0].parse::<i64>().is_ok());
        assert_eq!(parts[1].len(), 6);
        assert!(parts[1]
            .chars()
            .all(|c| ('0'..='9').contains(&c) || ('a'..='p').contains(&c)));
        assert_eq!(parts[2].len(), 32);
        assert!(parts[2]
            .chars()
            .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()));
    }

    #[test]
    fn computes_ds_v2_single_md5_and_bounds() {
        let fixed = ds_v2_with(SALT_HTTP_V2, r#"{"gids":"2"}"#, "", 1_700_000_000, 123_456);
        let expected_hash = md5_hex(&format!(
            "salt={SALT_HTTP_V2}&t=1700000000&r=123456&b={{\"gids\":\"2\"}}&q="
        ));
        assert_eq!(fixed, format!("1700000000,123456,{expected_hash}"));

        for _ in 0..32 {
            let random = ds_v2(SALT_HTTP_V2, "", "");
            let parts: Vec<&str> = random.split(',').collect();
            assert_eq!(parts.len(), 3);
            let r: u32 = parts[1].parse().expect("numeric r");
            assert!((100_001..=200_000).contains(&r));
            assert_eq!(parts[2].len(), 32);
        }
    }

    #[test]
    fn matches_native_jni_ds_v2_ground_truth_vectors() {
        assert_eq!(
            ds_v2_native_compat(SALT_HTTP_V2, "B", "Q", 1_798_715_643, 179_571),
            "1798715643,179571,76d7a017832d9555c3f1d3d109a39868"
        );
        assert_eq!(
            ds_v2_native_compat(SALT_JS_V2, "B", "Q", 1_798_715_594, 173_800),
            "1798715594,173800,fca463b304708b6e17b045111a04020e"
        );
    }

    #[test]
    fn computes_account_ds_vector_and_format() {
        let salt = "test_account_salt";
        let body = r#"{"a":1}"#;
        let fixed = account_ds_with(salt, body, 1_700_000_000, "Az09bC");
        let expected_hash = md5_hex("salt=test_account_salt&t=1700000000&r=Az09bC&b={\"a\":1}&q=");
        assert_eq!(fixed, format!("1700000000,Az09bC,{expected_hash}"));

        let random = account_ds(salt, body);
        let parts: Vec<&str> = random.split(',').collect();
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[1].len(), 6);
        assert!(parts[1].chars().all(|c| c.is_ascii_alphanumeric()));
        assert_eq!(parts[2].len(), 32);
    }

    #[test]
    fn selects_ds_v2_by_whitelist_and_header_override() {
        let v2_paths: Vec<String> = DEFAULT_V2_PATHS.iter().map(|s| (*s).to_string()).collect();
        assert!(should_use_ds_v2("/apihub/app/api/signIn", None, &v2_paths));
        assert!(should_use_ds_v2(
            "/game_record/app/genshin/aapi/widget/v2",
            None,
            &v2_paths
        ));
        assert!(!should_use_ds_v2(
            "/apihub/sapi/querySignInStatus",
            None,
            &v2_paths
        ));
        assert!(should_use_ds_v2(
            "/apihub/sapi/querySignInStatus",
            Some("DS_V2"),
            &v2_paths
        ));
        assert!(!should_use_ds_v2(
            "/apihub/app/api/signIn",
            Some("DS_V1"),
            &v2_paths
        ));
    }

    #[test]
    fn sorts_and_encodes_query_parameters() {
        let encoded = sort_and_encode_query(&[
            ("page_size", "20"),
            ("gids", "2"),
            ("note", "a b/c"),
            ("gids", "5"),
        ]);
        assert_eq!(encoded, "gids=2&gids=5&note=a%20b%2Fc&page_size=20");

        let canonical = canonicalize_query_string("?z=1&a=hello%20world&m=x~y");
        assert_eq!(canonical, "a=hello%20world&m=x~y&z=1");
    }
}
