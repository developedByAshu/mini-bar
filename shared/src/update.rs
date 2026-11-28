//! The update rules, kept free of AppKit so they can be tested: when a check is due, whether a release
//! is newer, and reading the few fields Mini Bar needs from GitHub's release reply.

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
}
