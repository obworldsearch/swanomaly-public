//! A check on a desktop update before it is installed (review 2026-12-19, S-3).
//!
//! The updater verifies the minisign signature of the downloaded installer, but the version in `latest.json` is not under that signature: whoever
//! controls the download address could offer an older, genuinely signed installer under a newer version number and keep the app from ever
//! updating, or take it back to a release with a known flaw. The release tool puts `version:<x.y.z>` in the signed trusted comment of every
//! installer (`tools/release/publish.mjs`). This guard reads that comment from the signature the manifest carries and requires that it names the
//! version on offer, and that this version is newer than the one running. The trusted comment is covered by the signature the updater checks
//! (minisign signs it with the same key), so it cannot be rewritten without the release key.

use base64::Engine as _;

/// Why an update is refused.
#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    /// A version is not `major.minor.patch` with an optional `-pre-release`.
    BadVersion(String),
    /// The offered version is not newer than the running one.
    NotNewer,
    /// The signature carries no signed version, or another one than the manifest's.
    SignedVersionMismatch,
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Refused::BadVersion(v) => write!(f, "the version {v:?} is not a version number"),
            Refused::NotNewer => f.write_str("the offered version is not newer than this one"),
            Refused::SignedVersionMismatch => {
                f.write_str("the version in the update list is not the one the release key signed")
            }
        }
    }
}

type Version = (u64, u64, u64, Option<String>);

fn parse(text: &str) -> Result<Version, Refused> {
    let bad = || Refused::BadVersion(text.chars().take(40).collect());
    let (core, pre) = match text.split_once('-') {
        Some((c, p)) if !p.is_empty() => (c, Some(p.to_string())),
        Some(_) => return Err(bad()),
        None => (text, None),
    };
    let mut parts = core.split('.').map(|p| p.parse::<u64>().map_err(|_| bad()));
    let (Some(a), Some(b), Some(c), None) = (parts.next(), parts.next(), parts.next(), parts.next()) else {
        return Err(bad());
    };
    Ok((a?, b?, c?, pre))
}

/// Whether `offered` is strictly newer than `current` (a release is newer than its own pre-release).
fn newer(current: &Version, offered: &Version) -> bool {
    match (current.0, current.1, current.2).cmp(&(offered.0, offered.1, offered.2)) {
        std::cmp::Ordering::Less => true,
        std::cmp::Ordering::Greater => false,
        std::cmp::Ordering::Equal => match (&current.3, &offered.3) {
            (Some(_), None) => true,
            (Some(c), Some(o)) => c < o,
            _ => false,
        },
    }
}

/// The version signed in a Tauri updater signature (the base64 of a minisign signature file), if it has one.
#[must_use]
pub fn signed_version(signature_b64: &str) -> Option<String> {
    let bytes = base64::engine::general_purpose::STANDARD.decode(signature_b64.trim()).ok()?;
    let text = String::from_utf8(bytes).ok()?;
    let comment = text.lines().find_map(|l| l.strip_prefix("trusted comment: "))?;
    comment.split('\t').find_map(|f| f.strip_prefix("version:")).map(str::to_string)
}

/// Accepts an update only when it is newer than `current` and its signature names the version offered.
///
/// # Errors
/// [`Refused`] says which rule failed.
pub fn accept_update(current: &str, offered: &str, signature_b64: &str) -> Result<(), Refused> {
    let (cur, off) = (parse(current)?, parse(offered)?);
    if !newer(&cur, &off) {
        return Err(Refused::NotNewer);
    }
    match signed_version(signature_b64) {
        Some(v) if v == offered => Ok(()),
        _ => Err(Refused::SignedVersionMismatch),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A signature file as `tools/release` writes it, base64 as Tauri wants it.
    fn signature(version: &str) -> String {
        let file = format!(
            "untrusted comment: signature from minisign secret key\nRUQBAAAAAAAAAA==\ntrusted comment: timestamp:1\tfile:swanomaly-miner.exe\tversion:{version}\nQUFB\n"
        );
        base64::engine::general_purpose::STANDARD.encode(file)
    }

    #[test]
    fn the_signed_version_is_read_from_the_trusted_comment() {
        assert_eq!(signed_version(&signature("1.2.3")).as_deref(), Some("1.2.3"));
        assert_eq!(signed_version("not base64 !!"), None);
        assert_eq!(signed_version(&base64::engine::general_purpose::STANDARD.encode("no comment here")), None);
    }

    #[test]
    fn an_older_installer_offered_under_a_newer_version_is_refused() {
        // The installer is the genuine 1.0.0, the list says 1.4.0.
        assert_eq!(accept_update("1.2.0", "1.4.0", &signature("1.0.0")), Err(Refused::SignedVersionMismatch));
        // A signature with no version at all.
        let plain = base64::engine::general_purpose::STANDARD
            .encode("untrusted comment: x\nAAAA\ntrusted comment: timestamp:1\nBBBB\n");
        assert_eq!(accept_update("1.2.0", "1.4.0", &plain), Err(Refused::SignedVersionMismatch));
    }

    #[test]
    fn only_a_newer_signed_version_is_accepted() {
        assert_eq!(accept_update("1.2.0", "1.4.0", &signature("1.4.0")), Ok(()));
        assert_eq!(accept_update("1.2.0", "1.2.1", &signature("1.2.1")), Ok(()));
        assert_eq!(accept_update("1.10.0", "1.9.0", &signature("1.9.0")), Err(Refused::NotNewer));
        assert_eq!(accept_update("1.2.0", "1.2.0", &signature("1.2.0")), Err(Refused::NotNewer));
        assert_eq!(accept_update("1.2.0-rc.1", "1.2.0", &signature("1.2.0")), Ok(()));
        assert_eq!(accept_update("1.2.0", "1.2.0-rc.1", &signature("1.2.0-rc.1")), Err(Refused::NotNewer));
        assert!(matches!(accept_update("1.2", "1.4.0", &signature("1.4.0")), Err(Refused::BadVersion(_))));
        assert!(matches!(accept_update("1.2.0", "x.y.z", &signature("1.4.0")), Err(Refused::BadVersion(_))));
        assert!(matches!(accept_update("1.2.0", "1.4.0-", &signature("1.4.0")), Err(Refused::BadVersion(_))));
    }
}
