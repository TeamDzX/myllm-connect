//! "Update available" check against GitHub Releases.
//!
//! Asks GitHub for the latest published release (drafts are never "latest")
//! and compares its tag with this build's version. It only tells the user and
//! links the download; it never downloads or installs anything itself.
//! Turn it off with `"no_update_check": true` in settings.json.

use std::time::Duration;

use serde::Serialize;

const LATEST_API: &str = "https://api.github.com/repos/TeamDzX/myllm-connect/releases/latest";

/// The same permanent links the website uses: they always serve the newest
/// published release.
#[cfg(target_os = "macos")]
pub const DOWNLOAD_URL: &str =
    "https://github.com/TeamDzX/myllm-connect/releases/latest/download/MyLLM-Connect-mac.dmg";
#[cfg(windows)]
pub const DOWNLOAD_URL: &str =
    "https://github.com/TeamDzX/myllm-connect/releases/latest/download/MyLLM-Connect-windows-setup.exe";
#[cfg(all(not(windows), not(target_os = "macos")))]
pub const DOWNLOAD_URL: &str = "https://github.com/TeamDzX/myllm-connect/releases/latest";

#[derive(Serialize, Clone, Debug, PartialEq)]
pub struct Update {
    pub version: String,
    pub url: String,
}

/// "v1.2.3" / "1.2.3" / "1.2.3-beta" -> (1, 2, 3). None if it isn't one.
fn parse(v: &str) -> Option<(u64, u64, u64)> {
    let v = v.trim().trim_start_matches('v');
    let core = v.split(['-', '+']).next()?;
    let mut it = core.split('.').map(|p| p.parse::<u64>().ok());
    let t = (
        it.next()??,
        it.next().flatten().unwrap_or(0),
        it.next().flatten().unwrap_or(0),
    );
    Some(t)
}

/// The newer of `latest` over `current`, as an Update; None when not newer.
fn newer(current: &str, latest: &str) -> Option<Update> {
    if parse(latest)? > parse(current)? {
        Some(Update {
            version: latest.trim().trim_start_matches('v').to_string(),
            url: DOWNLOAD_URL.to_string(),
        })
    } else {
        None
    }
}

/// Ask GitHub; None on any failure (offline, rate-limited) or when current.
pub async fn check() -> Option<Update> {
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(15))
        .user_agent(concat!("MyLLM-Connect/", env!("CARGO_PKG_VERSION")))
        .build()
        .ok()?;
    let v: serde_json::Value = client
        .get(LATEST_API)
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .json()
        .await
        .ok()?;
    newer(env!("CARGO_PKG_VERSION"), v.get("tag_name")?.as_str()?)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_compare() {
        assert_eq!(parse("v0.2.0"), Some((0, 2, 0)));
        assert_eq!(parse("1.10"), Some((1, 10, 0)));
        assert_eq!(parse("0.3.0-beta.1"), Some((0, 3, 0)));
        assert_eq!(parse("nightly"), None);
        assert!(newer("0.2.0", "v0.3.0").is_some());
        assert!(
            newer("0.2.0", "v0.10.0").is_some(),
            "numeric, not text, order"
        );
        assert!(newer("0.3.0", "v0.3.0").is_none());
        assert!(newer("0.3.0", "v0.2.9").is_none());
        assert!(newer("0.3.0", "garbage").is_none());
        assert_eq!(newer("0.2.0", "v0.3.0").unwrap().version, "0.3.0");
    }
}
