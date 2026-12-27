//! The held-out windows of every AI model that have closed (explorer AI page: timeline and learning curves).
//!
//! The chain keeps only the LAST closed window of each model (ADR 0142, `last_frozen`), so a window is lost to anyone who did not read
//! it before the next one closed. The API therefore reads the node's models every [`EVERY`] and keeps each closed window the first time
//! it sees it. Every figure kept is a closed window exactly as the node reported it (nothing is computed or estimated here); a window
//! the API was not running for is simply absent, and `recorded_from_height` says from where the record starts. A reorganisation that
//! closes the same window again with other figures replaces the old ones (the window number is the key).
//!
//! The record lives in memory. When `SWANOMALY_AI_HISTORY` names a file it is also written there (atomically) after every change and
//! read back at start-up, so it survives a restart of the API; `persisted` says which of the two the server does.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::Duration;

use axum::extract::State;
use serde::{Deserialize, Serialize};

use crate::{AiView, AiWindow, Api, ApiError, Reply};

/// How often the node's models are read.
const EVERY: Duration = Duration::from_secs(30);
/// Windows kept per table (one window is 720 blocks, about a day).
const MOST_WINDOWS: usize = 5_000;
/// Largest record file read back.
const MAX_FILE_BYTES: u64 = 8_000_000;

/// The record: closed windows by table and window number.
#[derive(Debug, Default, Clone, PartialEq, Serialize, Deserialize)]
struct Record {
    /// Chain height at the first read.
    recorded_from_height: Option<u64>,
    windows: BTreeMap<u32, BTreeMap<u64, AiWindow>>,
}

/// A record and where it is kept.
#[derive(Debug, Default)]
pub struct AiHistory {
    record: Mutex<Record>,
    file: Option<PathBuf>,
}

impl AiHistory {
    /// An empty record that is kept in memory only.
    #[must_use]
    pub fn in_memory() -> Self {
        Self::default()
    }

    /// A record kept in `file`: what the file holds is read back (a file that is too large or does not parse is ignored whole).
    #[must_use]
    pub fn at(file: PathBuf) -> Self {
        let record = std::fs::metadata(&file)
            .ok()
            .filter(|m| m.len() <= MAX_FILE_BYTES)
            .and_then(|_| std::fs::read_to_string(&file).ok())
            .and_then(|t| serde_json::from_str::<Record>(&t).ok())
            .unwrap_or_default();
        Self { record: Mutex::new(record), file: Some(file) }
    }

    /// Takes the closed windows of a view of the models. Returns true when the record changed.
    pub fn record(&self, view: &AiView) -> bool {
        let Ok(mut r) = self.record.lock() else { return false };
        let mut changed = false;
        if r.recorded_from_height.is_none() {
            r.recorded_from_height = Some(view.height);
            changed = true;
        }
        for m in &view.models {
            let Some(w) = m.last_frozen.as_ref().filter(|w| w.scored_runs > 0) else { continue };
            let per_table = r.windows.entry(m.table_id).or_default();
            if per_table.get(&w.window) != Some(w) {
                per_table.insert(w.window, w.clone());
                changed = true;
                while per_table.len() > MOST_WINDOWS {
                    per_table.pop_first();
                }
            }
        }
        if changed {
            self.save(&r);
        }
        changed
    }

    fn save(&self, r: &Record) {
        let Some(file) = &self.file else { return };
        let Ok(text) = serde_json::to_string(r) else { return };
        let tmp = file.with_extension("tmp");
        if std::fs::write(&tmp, text).and_then(|()| std::fs::rename(&tmp, file)).is_err() {
            tracing::warn!("the AI history file could not be written");
        }
    }

    /// The record as the API serves it. `codes` names the tables the registry lists.
    #[must_use]
    pub fn view(&self, window_blocks: u64, codes: &BTreeMap<u32, String>) -> AiHistoryView {
        let r = self.record.lock().map_or_else(|_| Record::default(), |r| r.clone());
        AiHistoryView {
            recorded_from_height: r.recorded_from_height,
            persisted: self.file.is_some(),
            window_blocks,
            models: r
                .windows
                .into_iter()
                .map(|(table_id, w)| AiHistoryModel {
                    table_id,
                    code: codes.get(&table_id).cloned().unwrap_or_default(),
                    windows: w.into_values().collect(),
                })
                .collect(),
        }
    }
}

/// The closed windows of one table's model, oldest first.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AiHistoryModel {
    /// Table id.
    pub table_id: u32,
    /// Table code (empty when the registry does not list it).
    pub code: String,
    /// Closed windows with at least one scored run, oldest first.
    pub windows: Vec<AiWindow>,
}

/// What `GET /v1/ai/history` answers.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct AiHistoryView {
    /// The chain height at the API's first read: a window that closed before it is not in the list.
    pub recorded_from_height: Option<u64>,
    /// True when the record is also kept in a file and survives a restart.
    pub persisted: bool,
    /// Blocks in a window.
    pub window_blocks: u64,
    /// One entry per table that has at least one recorded window.
    pub models: Vec<AiHistoryModel>,
}

static GLOBAL: OnceLock<AiHistory> = OnceLock::new();
static STARTED: AtomicBool = AtomicBool::new(false);

/// The process's record (in a file when `SWANOMALY_AI_HISTORY` names one).
pub fn global() -> &'static AiHistory {
    GLOBAL.get_or_init(|| match std::env::var_os("SWANOMALY_AI_HISTORY") {
        Some(f) if !f.is_empty() => AiHistory::at(PathBuf::from(f)),
        _ => AiHistory::in_memory(),
    })
}

/// Starts reading the node's models every [`EVERY`] (once per process; a second call does nothing).
pub fn spawn_recorder(api: Arc<Api>) {
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    tokio::spawn(async move {
        loop {
            if let Ok(view) = api.node.models().await {
                global().record(&view);
            }
            tokio::time::sleep(EVERY).await;
        }
    });
}

/// `GET /v1/ai/history`.
pub async fn ai_history(State(api): State<Arc<Api>>) -> Reply<AiHistoryView> {
    spawn_recorder(Arc::clone(&api));
    // Read now too: the window that closed a moment ago must be in the answer.
    let view = api.node.models().await.map_err(|e| ApiError::internal(&e))?;
    global().record(&view);
    let codes: BTreeMap<u32, String> =
        api.node.tables().await.unwrap_or_default().into_iter().map(|t| (t.table_id, t.code)).collect();
    Ok(axum::Json(global().view(crate::AI_WINDOW_BLOCKS, &codes)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::AiModelView;

    fn window(n: u64, runs: u64, brier: &str) -> AiWindow {
        AiWindow {
            window: n,
            first_version: n * 10,
            model_version: n * 10 + 9,
            scored_runs: runs,
            brier: Some(brier.into()),
            baseline_brier: Some("0.100000".into()),
            skill: Some("0.100000".into()),
        }
    }

    fn view(height: u64, frozen: &[(u32, Option<AiWindow>)]) -> AiView {
        AiView {
            height,
            training_start_height: 0,
            window_blocks: 720,
            first_scored_height: 720,
            models: frozen
                .iter()
                .map(|(id, w)| AiModelView {
                    table_id: *id,
                    code: String::new(),
                    version: 1,
                    training_only: false,
                    task_version: 2,
                    k: 32,
                    h: 8,
                    model_hash: "ab".into(),
                    open_window: None,
                    last_frozen: w.clone(),
                })
                .collect(),
        }
    }

    #[test]
    fn a_closed_window_is_kept_once_and_the_start_height_is_the_first_read() {
        let h = AiHistory::in_memory();
        assert!(h.record(&view(1_500, &[(1003, Some(window(1, 40, "0.09")))])));
        assert!(!h.record(&view(1_501, &[(1003, Some(window(1, 40, "0.09")))])), "the same window changes nothing");
        assert!(h.record(&view(2_200, &[(1003, Some(window(2, 44, "0.08"))), (9001, Some(window(2, 8, "0.07")))])));
        let v = h.view(720, &BTreeMap::from([(1003, "ATM-03".to_string())]));
        assert_eq!(v.recorded_from_height, Some(1_500));
        assert!(!v.persisted);
        assert_eq!(v.models.len(), 2);
        assert_eq!(v.models[0].code, "ATM-03");
        assert_eq!(v.models[0].windows.iter().map(|w| w.window).collect::<Vec<_>>(), vec![1, 2]);
        assert_eq!(v.models[1].code, "", "a table the registry does not list has no code");
    }

    #[test]
    fn a_window_without_scored_runs_is_not_recorded_and_a_window_closed_again_is_replaced() {
        let h = AiHistory::in_memory();
        h.record(&view(100, &[(1003, None), (9001, Some(window(0, 0, "0.0")))]));
        assert_eq!(h.view(720, &BTreeMap::new()).models, Vec::<AiHistoryModel>::new());
        h.record(&view(1_500, &[(1003, Some(window(1, 40, "0.09")))]));
        assert!(
            h.record(&view(1_501, &[(1003, Some(window(1, 40, "0.095")))])),
            "a reorganisation can close the window with other figures"
        );
        let v = h.view(720, &BTreeMap::new());
        assert_eq!(v.models[0].windows.len(), 1);
        assert_eq!(v.models[0].windows[0].brier.as_deref(), Some("0.095"));
    }

    #[test]
    fn the_record_survives_a_restart_through_its_file_and_a_bad_file_is_ignored() {
        let dir = std::env::temp_dir().join(format!("swn-ai-history-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("history.json");
        let h = AiHistory::at(file.clone());
        h.record(&view(1_500, &[(1003, Some(window(1, 40, "0.09")))]));
        let again = AiHistory::at(file.clone());
        let v = again.view(720, &BTreeMap::new());
        assert!(v.persisted);
        assert_eq!(v.recorded_from_height, Some(1_500));
        assert_eq!(v.models[0].windows[0].window, 1);
        std::fs::write(&file, "not json").unwrap();
        assert_eq!(AiHistory::at(file).view(720, &BTreeMap::new()).models, Vec::<AiHistoryModel>::new());
        std::fs::remove_dir_all(&dir).ok();
    }
}
