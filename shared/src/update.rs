//! The update rules, kept free of AppKit so they can be tested: when a check is due, whether a release
//! is newer, reading the few fields Mini Bar needs from GitHub's release reply, checking the signature
//! on a release's checksums and which hosts a download may come from.

use ed25519_dalek::{Signature, VerifyingKey};

/// The Ed25519 public key whose private half signs every release's SHA256SUMS.txt.
pub const RELEASE_PUBLIC_KEY: &str = "bbd08975bd6d26ecc33be00d62d3dd0f68f98d8856e7e8447896fa8bc96d02a4";

/// Where a release's signature sits: one line of hex, the signature over that release's SHA256SUMS.txt.
pub const SIGNATURE_URL_BASE: &str = "https://raw.githubusercontent.com/developedByAshu/mini-bar/main/signatures/";

/// The only places an update may be fetched from.
pub const ALLOWED_URL_PREFIXES: [&str; 5] = [
    "https://api.github.com/repos/developedByAshu/",
    "https://github.com/developedByAshu/",
    "https://objects.githubusercontent.com/",
    "https://release-assets.githubusercontent.com/",
    "https://raw.githubusercontent.com/developedByAshu/",
];

/// How often Mini Bar looks for a new release.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum UpdateCheck {
    OnLaunch,
    #[default]
    Daily,
    Weekly,
    Monthly,
    Never,
}

pub const UPDATE_CHECKS: [UpdateCheck; 5] = [UpdateCheck::OnLaunch, UpdateCheck::Daily, UpdateCheck::Weekly, UpdateCheck::Monthly, UpdateCheck::Never];

const DAY_SECONDS: u64 = 24 * 60 * 60;

impl UpdateCheck {
    pub fn from_number(number: u8) -> Self {
        UPDATE_CHECKS.get(usize::from(number)).copied().unwrap_or_default()
    }

    pub fn number(self) -> u8 {
        self as u8
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::OnLaunch => "Launch",
            Self::Daily => "Daily",
            Self::Weekly => "Weekly",
            Self::Monthly => "Monthly",
            Self::Never => "Never",
        }
    }

    /// Returns the wait between checks, or None for "Launch" and "Never", which do not repeat.
    fn interval_seconds(self) -> Option<u64> {
        match self {
            Self::Daily => Some(DAY_SECONDS),
            Self::Weekly => Some(7 * DAY_SECONDS),
            Self::Monthly => Some(30 * DAY_SECONDS),
            Self::OnLaunch | Self::Never => None,
        }
    }
}

/// Returns true when a check should run now. `is_launch` is true for the check made as the app starts.
pub fn is_check_due(schedule: UpdateCheck, last_check: u64, now: u64, is_launch: bool) -> bool {
    match schedule {
        UpdateCheck::Never => false,
        UpdateCheck::OnLaunch => is_launch,
        _ => schedule.interval_seconds().is_some_and(|interval| now.saturating_sub(last_check) >= interval || last_check > now),
    }
}

/// Reads "v1.2.3" or "1.2.3" (a "-beta" or similar tail is ignored) into its three numbers.
pub fn parse_version(text: &str) -> Option<(u32, u32, u32)> {
    let core = text.trim().trim_start_matches(['v', 'V']);
    let core = core.split(['-', '+']).next()?;
    let mut parts = core.split('.').map(|part| part.parse::<u32>());
    let major = parts.next()?.ok()?;
    let minor = parts.next().unwrap_or(Ok(0)).ok()?;
    let patch = parts.next().unwrap_or(Ok(0)).ok()?;
    Some((major, minor, patch))
}

/// Returns true when `latest` is a higher version than `current`. Unreadable versions are never newer.
pub fn is_newer(latest: &str, current: &str) -> bool {
    matches!((parse_version(latest), parse_version(current)), (Some(latest), Some(current)) if latest > current)
}

/// Returns every string value stored under `key` in a JSON text, in order. GitHub's release reply is
/// flat enough for this, and it keeps Mini Bar free of a JSON library.
pub fn json_strings(text: &str, key: &str) -> Vec<String> {
    let needle = format!("\"{key}\"");
    let mut found = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find(&needle) {
        rest = &rest[start + needle.len()..];
        let after = rest.trim_start();
        let Some(after) = after.strip_prefix(':') else {
            continue;
        };
        let Some(body) = after.trim_start().strip_prefix('"') else {
            continue;
        };
        let mut value = String::new();
        let mut chars = body.chars();
        while let Some(character) = chars.next() {
            match character {
                '"' => break,
                '\\' => match chars.next() {
                    Some('n') => value.push('\n'),
                    Some('t') => value.push('\t'),
                    Some(other) => value.push(other),
                    None => break,
                },
                other => value.push(other),
            }
        }
        found.push(value);
    }
    found
}

/// What a release offers: its version tag and the download links Mini Bar needs.
#[derive(Debug, PartialEq, Eq)]
pub struct Release {
    pub tag: String,
    pub zip_url: String,
    pub sums_url: String,
}

/// Reads the latest release from GitHub's reply: its tag, the Mac zip and the checksum file.
pub fn parse_release(text: &str, zip_name: &str, sums_name: &str) -> Option<Release> {
    let tag = json_strings(text, "tag_name").into_iter().next()?;
    let links = json_strings(text, "browser_download_url");
    let find = |name: &str| links.iter().find(|link| link.rsplit('/').next() == Some(name)).cloned();
    Some(Release { tag, zip_url: find(zip_name)?, sums_url: find(sums_name)? })
}

/// Returns the checksum listed for a file in a SHA256SUMS text ("<hex>  <name>" lines), lower case.
pub fn checksum_for(sums: &str, file_name: &str) -> Option<String> {
    sums.lines().find_map(|line| {
        let mut parts = line.split_whitespace();
        let sum = parts.next()?;
        let name = parts.next()?.trim_start_matches('*');
        (name == file_name && sum.len() == 64 && sum.chars().all(|character| character.is_ascii_hexdigit())).then(|| sum.to_lowercase())
    })
}

/// Returns true when a URL is on one of the hosts an update may come from.
pub fn is_allowed_url(url: &str) -> bool {
    ALLOWED_URL_PREFIXES.iter().any(|prefix| url.starts_with(prefix)) && !url.chars().any(|character| character.is_whitespace() || character.is_control())
}

/// Returns the link to a release's signature file. Tags outside [A-Za-z0-9.-] get none.
pub fn signature_url(tag: &str) -> Option<String> {
    let is_plain = !tag.is_empty() && tag.chars().all(|character| character.is_ascii_alphanumeric() || character == '.' || character == '-');
    is_plain.then(|| format!("{SIGNATURE_URL_BASE}{tag}.sig"))
}

/// Reads exactly `N` bytes from hex text, or None when the length or a digit is wrong.
fn hex_bytes<const N: usize>(text: &str) -> Option<[u8; N]> {
    let text = text.as_bytes();
    if text.len() != N * 2 {
        return None;
    }
    let digit = |byte: u8| char::from(byte).to_digit(16).and_then(|value| u8::try_from(value).ok());
    let mut bytes = [0u8; N];
    for (index, pair) in text.chunks(2).enumerate() {
        bytes[index] = digit(pair[0])? << 4 | digit(pair[1])?;
    }
    Some(bytes)
}

/// Returns true when `signature_hex` (one line, 128 hex chars) is a valid Ed25519 signature by
/// `public_key_hex` over the exact bytes of `sums`.
pub fn is_signed_by(sums: &[u8], signature_hex: &str, public_key_hex: &str) -> bool {
    let (Some(key), Some(signature)) = (hex_bytes::<32>(public_key_hex), hex_bytes::<64>(signature_hex.trim())) else {
        return false;
    };
    let Ok(key) = VerifyingKey::from_bytes(&key) else {
        return false;
    };
    key.verify_strict(sums, &Signature::from_bytes(&signature)).is_ok()
}

/// Returns true when a release's SHA256SUMS.txt carries a valid signature from Mini Bar's release key.
pub fn is_release_signed(sums: &[u8], signature_hex: &str) -> bool {
    is_signed_by(sums, signature_hex, RELEASE_PUBLIC_KEY)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare_by_number() {
        assert!(is_newer("v0.2.0", "0.1.9"));
        assert!(is_newer("0.1.10", "0.1.9"));
        assert!(is_newer("1.0", "0.9.9"));
        assert!(!is_newer("v0.1.0", "0.1.0"));
        assert!(!is_newer("0.0.9", "0.1.0"));
        assert!(!is_newer("nightly", "0.1.0"));
        assert_eq!(parse_version("v1.2.3-beta"), Some((1, 2, 3)));
    }

    #[test]
    fn checks_follow_the_schedule() {
        let day = DAY_SECONDS;
        assert!(is_check_due(UpdateCheck::Daily, 0, day, false));
        assert!(!is_check_due(UpdateCheck::Daily, day, day + 60, true));
        assert!(is_check_due(UpdateCheck::Weekly, 0, 7 * day, false));
        assert!(!is_check_due(UpdateCheck::Monthly, 0, 29 * day, false));
        assert!(is_check_due(UpdateCheck::OnLaunch, day, day, true));
        assert!(!is_check_due(UpdateCheck::OnLaunch, 0, 99 * day, false));
        assert!(!is_check_due(UpdateCheck::Never, 0, 99 * day, true));
        // A clock moved backwards does not stop checks for good.
        assert!(is_check_due(UpdateCheck::Daily, 50 * day, day, false));
    }

    #[test]
    fn schedule_numbers_round_trip() {
        UPDATE_CHECKS.iter().for_each(|check| assert_eq!(UpdateCheck::from_number(check.number()), *check));
        assert_eq!(UpdateCheck::from_number(99), UpdateCheck::Daily);
    }

    #[test]
    fn release_reply_is_read() {
        let reply = r#"{"tag_name": "v0.2.0", "assets": [
            {"name": "SHA256SUMS.txt", "browser_download_url": "https://github.com/a/b/releases/download/v0.2.0/SHA256SUMS.txt"},
            {"name": "MiniBar-mac-arm64.zip", "browser_download_url":"https://github.com/a/b/releases/download/v0.2.0/MiniBar-mac-arm64.zip"}]}"#;
        let release = parse_release(reply, "MiniBar-mac-arm64.zip", "SHA256SUMS.txt").unwrap();
        assert_eq!(release.tag, "v0.2.0");
        assert!(release.zip_url.ends_with("/MiniBar-mac-arm64.zip"));
        assert!(release.sums_url.ends_with("/SHA256SUMS.txt"));
        assert_eq!(parse_release(r#"{"tag_name": "v1"}"#, "x.zip", "s.txt"), None);
        assert_eq!(json_strings(r#"{"a": "q\"x", "a": 3, "a":"z"}"#, "a"), vec!["q\"x".to_string(), "z".to_string()]);
    }

    #[test]
    fn checksum_is_found_by_file_name() {
        let sum = "A".repeat(64);
        let text = format!("{}  other.zip\n{sum} *MiniBar-mac-arm64.zip\n", "b".repeat(64));
        assert_eq!(checksum_for(&text, "MiniBar-mac-arm64.zip"), Some("a".repeat(64)));
        assert_eq!(checksum_for("short  MiniBar-mac-arm64.zip", "MiniBar-mac-arm64.zip"), None);
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    /// A test key pair and the hex of a signature over `sums`.
    fn signed(sums: &[u8], seed: u8) -> (String, String) {
        use ed25519_dalek::{Signer, SigningKey};
        let key = SigningKey::from_bytes(&[seed; 32]);
        (hex(key.verifying_key().as_bytes()), hex(&key.sign(sums).to_bytes()))
    }

    #[test]
    fn good_signature_is_accepted() {
        let sums = b"abc  MiniBar-mac-arm64.zip\n";
        let (key, signature) = signed(sums, 7);
        assert!(is_signed_by(sums, &signature, &key));
        assert!(is_signed_by(sums, &format!("{signature}\n"), &key));
    }

    #[test]
    fn bad_signature_is_refused() {
        let sums = b"abc  MiniBar-mac-arm64.zip\n";
        let (key, signature) = signed(sums, 7);
        let flipped = format!("{}{}", if signature.starts_with('0') { '1' } else { '0' }, &signature[1..]);
        assert!(!is_signed_by(sums, &flipped, &key));
        assert!(!is_signed_by(sums, &"0".repeat(128), &key));
        assert!(!is_signed_by(sums, &"zz".repeat(64), &key));
    }

    #[test]
    fn wrong_key_is_refused() {
        let sums = b"abc  MiniBar-mac-arm64.zip\n";
        let (_, signature) = signed(sums, 7);
        let (other_key, _) = signed(sums, 8);
        assert!(!is_signed_by(sums, &signature, &other_key));
        assert!(!is_release_signed(sums, &signature));
    }

    #[test]
    fn truncated_hex_is_refused() {
        let sums = b"abc  MiniBar-mac-arm64.zip\n";
        let (key, signature) = signed(sums, 7);
        assert!(!is_signed_by(sums, &signature[..126], &key));
        assert!(!is_signed_by(sums, &signature, &key[..62]));
        assert!(!is_signed_by(sums, "", &key));
    }

    #[test]
    fn tampered_sums_are_refused() {
        let sums = b"abc  MiniBar-mac-arm64.zip\n";
        let (key, signature) = signed(sums, 7);
        assert!(!is_signed_by(b"abd  MiniBar-mac-arm64.zip\n", &signature, &key));
        assert!(!is_signed_by(b"abc  MiniBar-mac-arm64.zip", &signature, &key));
    }

    #[test]
    fn release_key_is_well_formed() {
        assert!(hex_bytes::<32>(RELEASE_PUBLIC_KEY).is_some_and(|key| VerifyingKey::from_bytes(&key).is_ok()));
    }

    #[test]
    fn only_allowed_hosts_pass() {
        assert!(is_allowed_url("https://api.github.com/repos/developedByAshu/mini-bar/releases/latest"));
        assert!(is_allowed_url("https://github.com/developedByAshu/mini-bar/releases/download/v1/x.zip"));
        assert!(is_allowed_url("https://objects.githubusercontent.com/a"));
        assert!(is_allowed_url("https://release-assets.githubusercontent.com/a"));
        assert!(is_allowed_url("https://raw.githubusercontent.com/developedByAshu/mini-bar/main/signatures/v1.sig"));
        assert!(!is_allowed_url("http://github.com/developedByAshu/mini-bar"));
        assert!(!is_allowed_url("https://github.com/someone/mini-bar"));
        assert!(!is_allowed_url("https://api.github.com/repos/other/x"));
        assert!(!is_allowed_url("https://github.com.evil.example/developedByAshu/"));
        assert!(!is_allowed_url("https://github.com/developedByAshu/x y"));
        assert!(!is_allowed_url("file:///etc/passwd"));
    }

    #[test]
    fn signature_url_needs_a_plain_tag() {
        assert_eq!(signature_url("v0.2.4").as_deref(), Some("https://raw.githubusercontent.com/developedByAshu/mini-bar/main/signatures/v0.2.4.sig"));
        assert_eq!(signature_url("../x"), None);
        assert_eq!(signature_url("v1?x"), None);
        assert_eq!(signature_url(""), None);
    }
}

