//! The signed list of entry points (checklist line D5): addresses of nodes to connect to when the DNS names give none.
//!
//! The list is a text file, one `/ip4/<address>/tcp/<port>/p2p/<node id>` per line (`#` starts a comment), with its minisign
//! signature next to it (`<file>.minisig`), made with the release key. Nothing of a list is used unless the whole file verifies:
//! a list that is altered, unsigned or signed by another key is refused. The addresses only add peers to try; they decide nothing
//! about which chain is followed.

use std::io::Read as _;
use std::path::{Path, PathBuf};

use anyhow::Context as _;
use minisign_verify::{PublicKey, Signature};
use swanomaly_p2p::Multiaddr;

/// Public half of the mainnet release key, the one that signs the list.
pub const MAINNET_KEY: &str = include_str!("../../../tools/release/keys/swanomaly-release-mainnet.pub");

/// Largest list or signature file read.
const MAX_BYTES: u64 = 64 * 1024;
/// Most entries a list may hold.
pub const MAX_ENTRIES: usize = 64;

/// The signature file of a list: its name with `.minisig` added.
#[must_use]
pub fn signature_path(list: &Path) -> PathBuf {
    let mut name = list.as_os_str().to_owned();
    name.push(".minisig");
    name.into()
}

/// The addresses of `list`, if `signature` is the signature of these exact bytes by `key` (the text of a minisign public key).
pub fn verify(list: &[u8], signature: &str, key: &str) -> anyhow::Result<Vec<Multiaddr>> {
    let key = PublicKey::decode(key).context("reading the public key of the list")?;
    let signature = Signature::decode(signature).context("reading the signature of the list")?;
    key.verify(list, &signature, false).context("the signature does not match the list")?;
    let text = std::str::from_utf8(list).context("the list is not UTF-8")?;
    let mut out = Vec::new();
    for line in text.lines().map(|l| l.split('#').next().unwrap_or_default().trim()).filter(|l| !l.is_empty()) {
        anyhow::ensure!(out.len() < MAX_ENTRIES, "the list holds more than {MAX_ENTRIES} entries");
        anyhow::ensure!(line.contains("/p2p/"), "entry without /p2p/<node id>: {line}");
        out.push(line.parse::<Multiaddr>().with_context(|| format!("not an address: {line}"))?);
    }
    anyhow::ensure!(!out.is_empty(), "the list is empty");
    Ok(out)
}

fn read_bounded(path: &Path) -> anyhow::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)
        .and_then(|f| f.take(MAX_BYTES + 1).read_to_end(&mut bytes))
        .with_context(|| format!("reading {}", path.display()))?;
    anyhow::ensure!(bytes.len() as u64 <= MAX_BYTES, "{} is too large", path.display());
    Ok(bytes)
}

/// [`verify`] of the list at `path` and of its signature file.
pub fn read(path: &Path, key: &str) -> anyhow::Result<Vec<Multiaddr>> {
    let list = read_bounded(path)?;
    let signature = String::from_utf8(read_bounded(&signature_path(path))?).context("the signature is not text")?;
    verify(&list, &signature, key)
}

#[cfg(test)]
mod tests {
    use super::*;

    // Signed with tools/release/minisign.mjs, the tool that signs the releases, with a throwaway test key that was not kept.
    const KEY: &str = include_str!("../tests/fixtures/entry-list/test.pub");
    const OTHER_KEY: &str = include_str!("../tests/fixtures/entry-list/other.pub");
    const LIST: &[u8] = include_bytes!("../tests/fixtures/entry-list/list.txt");
    const SIGNATURE: &str = include_str!("../tests/fixtures/entry-list/list.txt.minisig");

    #[test]
    fn a_signed_list_gives_its_addresses() {
        let got = verify(LIST, SIGNATURE, KEY).unwrap();
        assert_eq!(got.len(), 2);
        assert!(got[0].to_string().starts_with("/ip4/192.0.2.1/tcp/18600/p2p/"), "{got:?}");
    }

    #[test]
    fn nothing_of_a_list_that_does_not_verify_is_used() {
        let mut altered = LIST.to_vec();
        let at = altered.windows(9).position(|w| w == b"192.0.2.1").unwrap();
        altered[at + 8] = b'9';
        assert!(verify(&altered, SIGNATURE, KEY).is_err(), "an altered address");
        assert!(verify(LIST, SIGNATURE, OTHER_KEY).is_err(), "another key");
        assert!(verify(LIST, SIGNATURE, MAINNET_KEY).is_err(), "a test signature is not a mainnet one");
        assert!(verify(LIST, "untrusted comment: none\n", KEY).is_err(), "no signature");
        let comment = SIGNATURE.replace("trusted comment: ", "trusted comment: x");
        assert!(verify(LIST, &comment, KEY).is_err(), "an altered trusted comment");
    }

    #[test]
    fn a_list_is_read_with_the_signature_next_to_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("fallback-peers.txt");
        std::fs::write(&path, LIST).unwrap();
        assert!(read(&path, KEY).is_err(), "no signature file");
        std::fs::write(signature_path(&path), SIGNATURE).unwrap();
        assert_eq!(read(&path, KEY).unwrap().len(), 2);
    }

    #[test]
    fn the_embedded_key_reads() {
        PublicKey::decode(MAINNET_KEY).unwrap();
    }
}
