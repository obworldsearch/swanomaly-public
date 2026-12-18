//! The network contribution counts (ADR 0107). The public side never reads the private platform: it
//! reads one file the founder hands to it, made of counts per day. A file with anything else in it
//! (one more field, a text) is refused whole. Without a file, nothing is published.

use std::path::Path;

use serde::{Deserialize, Serialize};

const DAY: u64 = 86_400;
/// Most days a summary may carry (about eleven years).
const MAX_DAYS: usize = 4_000;
/// Largest file read.
const MAX_BYTES: u64 = 1_000_000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct File {
    version: u32,
    as_of: u64,
    days: Vec<DayCounts>,
}

/// What one UTC day added.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DayCounts {
    /// Unix seconds at the start of the day.
    pub day: u64,
    /// Entries added to the share archive.
    pub shares_archived: u64,
    /// Share batches used for analysis.
    pub share_batches_used: u64,
    /// Candidates opened.
    pub candidates: u64,
    /// Candidates confirmed.
    pub confirmed: u64,
}

/// What the API serves.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize)]
pub struct ContributionView {
    /// False until the founder hands the API a summary.
    pub published: bool,
    /// Unix seconds of the export.
    pub as_of: Option<u64>,
    /// Totals over every day.
    pub shares_archived: u64,
    /// Total batches used for analysis.
    pub share_batches_used: u64,
    /// Total candidates.
    pub candidates: u64,
    /// Total confirmed.
    pub confirmed: u64,
    /// Days with at least one count, oldest first.
    pub days: Vec<DayCounts>,
}

/// Checks a summary's text and totals it.
pub fn parse(text: &str) -> Result<ContributionView, &'static str> {
    // The parser's own message may quote the file: it is not passed on.
    let file: File = serde_json::from_str(text).map_err(|_| "not a contribution summary")?;
    if file.version != 1 {
        return Err("unknown summary version");
    }
    if file.days.len() > MAX_DAYS {
        return Err("too many days");
    }
    if file.days.iter().any(|d| d.day % DAY != 0) || file.days.windows(2).any(|w| w[0].day >= w[1].day) {
        return Err("days must start at midnight UTC and increase");
    }
    let total = |f: fn(&DayCounts) -> u64| {
        file.days.iter().try_fold(0u64, |a, d| a.checked_add(f(d))).ok_or("a total overflows")
    };
    Ok(ContributionView {
        published: true,
        as_of: Some(file.as_of),
        shares_archived: total(|d| d.shares_archived)?,
        share_batches_used: total(|d| d.share_batches_used)?,
        candidates: total(|d| d.candidates)?,
        confirmed: total(|d| d.confirmed)?,
        days: file.days,
    })
}

/// Reads the file the founder handed over; `None` means none was.
pub fn read(path: Option<&Path>) -> Result<ContributionView, &'static str> {
    let Some(path) = path else { return Ok(ContributionView::default()) };
    let size = std::fs::metadata(path).map_err(|_| "the contribution summary cannot be read")?.len();
    if size > MAX_BYTES {
        return Err("the contribution summary is too large");
    }
    parse(&std::fs::read_to_string(path).map_err(|_| "the contribution summary cannot be read")?)
}

#[cfg(test)]
mod tests {
    use super::*;

    const GOOD: &str = r#"{"version":1,"as_of":200000,"days":[
        {"day":0,"shares_archived":3,"share_batches_used":0,"candidates":0,"confirmed":0},
        {"day":86400,"shares_archived":4,"share_batches_used":1,"candidates":2,"confirmed":0}]}"#;

    #[test]
    fn counts_are_totalled_and_nothing_is_published_without_a_file() {
        let v = parse(GOOD).unwrap();
        assert_eq!(
            (v.published, v.shares_archived, v.share_batches_used, v.candidates, v.confirmed),
            (true, 7, 1, 2, 0)
        );
        assert_eq!(read(None).unwrap(), ContributionView::default());
        assert!(!read(None).unwrap().published);
    }

    #[test]
    fn anything_but_counts_is_refused() {
        for bad in [
            GOOD.replace("\"version\":1,", "\"version\":1,\"note\":\"table 1011\","),
            GOOD.replace("\"confirmed\":0}]", "\"confirmed\":0,\"table_id\":1011}]"),
            GOOD.replace("\"candidates\":2", "\"candidates\":\"two\""),
            GOOD.replace("\"day\":86400", "\"day\":86401"),
            GOOD.replace("\"day\":86400", "\"day\":0"),
            GOOD.replace("\"version\":1", "\"version\":2"),
        ] {
            let refusal = parse(&bad).unwrap_err();
            assert!(!refusal.contains("1011") && !refusal.contains("two"), "{refusal}");
        }
    }
}
