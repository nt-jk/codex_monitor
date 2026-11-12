use crate::model::{Range, Thread};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::Write,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Selected {
    pub thread_id: String,
    pub label: String,
}
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Selection {
    pub schema_version: u32,
    pub timezone: String,
    pub list_filter: Range,
    pub selected_threads: Vec<Selected>,
}
impl Default for Selection {
    fn default() -> Self {
        Self {
            schema_version: 1,
            timezone: "Asia/Seoul".into(),
            list_filter: Range::All,
            selected_threads: Vec::new(),
        }
    }
}
impl Selection {
    pub fn load(path: &Path) -> Result<Self> {
        crate::storage::validate_path(path)?;
        let bytes = match fs::read(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(e) => return Err(e.into()),
        };
        let state: Self = serde_json::from_slice(&bytes)
            .context("Invalid selection JSON; file was not changed")?;
        ensure!(
            state.schema_version == 1 && state.timezone == "Asia/Seoul",
            "Unsupported selection schema/timezone; file was not changed"
        );
        let mut ids = std::collections::HashSet::new();
        ensure!(
            state
                .selected_threads
                .iter()
                .all(|s| !s.thread_id.is_empty() && ids.insert(&s.thread_id)),
            "Empty or duplicate selected Thread ID"
        );
        Ok(state)
    }
    pub fn has(&self, id: &str) -> bool {
        self.selected_threads.iter().any(|s| s.thread_id == id)
    }
    pub fn toggle(&mut self, thread: &Thread) {
        if self.has(&thread.id) {
            self.selected_threads.retain(|s| s.thread_id != thread.id);
        } else {
            self.selected_threads.push(Selected {
                thread_id: thread.id.clone(),
                label: thread.title().into(),
            });
        }
    }
    pub fn monitor_ids(&self) -> Vec<String> {
        self.selected_threads
            .iter()
            .map(|s| s.thread_id.clone())
            .collect()
    }
    pub fn save(&self, path: &Path) -> Result<()> {
        crate::storage::validate_path(path)?;
        let parent = path.parent().context("Selection path has no parent")?;
        crate::storage::prepare_directory(parent)?;
        let mut temp = tempfile::NamedTempFile::new_in(parent)?;
        serde_json::to_writer_pretty(&mut temp, self)?;
        temp.write_all(b"\n")?;
        temp.as_file().sync_all()?;
        temp.persist(path)
            .map_err(|e| e.error)
            .context("Atomic selection replacement failed")?;
        Ok(())
    }
}

pub fn state_path() -> Result<PathBuf> {
    Ok(crate::storage::directory("data")?.join("selected-threads.json"))
}

// Monitor rows come from explicit saved selections, never from discovered IDs.
pub fn monitor_rows<'a>(
    selection: &'a Selection,
    threads: &'a BTreeMap<String, Thread>,
) -> Vec<(&'a Selected, Option<&'a Thread>)> {
    selection
        .selected_threads
        .iter()
        .map(|s| (s, threads.get(&s.thread_id)))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn thread(id: &str) -> Thread {
        serde_json::from_value(json!({"id":id,"createdAt":0,"status":{"type":"idle"}})).unwrap()
    }
    #[test]
    fn selections_survive_filters_missing_threads_and_discovery() {
        let mut state = Selection::default();
        state.toggle(&thread("chosen-a"));
        state.toggle(&thread("chosen-b"));
        for range in [Range::Today, Range::Week, Range::Month, Range::All] {
            state.list_filter = range;
            let discovered = BTreeMap::from([
                ("chosen-a".into(), thread("chosen-a")),
                ("new".into(), thread("new")),
            ]);
            let rows = monitor_rows(&state, &discovered);
            assert_eq!(rows.len(), 2);
            assert_eq!(rows[1].0.thread_id, "chosen-b");
            assert!(rows[1].1.is_none());
        }
        let dir = crate::storage::test_dir();
        let path = dir.path().join("state/selected-threads.json");
        state.save(&path).unwrap();
        state.save(&path).unwrap();
        assert_eq!(
            Selection::load(&path).unwrap().monitor_ids(),
            ["chosen-a", "chosen-b"]
        );
    }
    #[test]
    fn corrupt_json_and_unknown_schema_remain_untouched() {
        let dir = crate::storage::test_dir();
        let path = dir.path().join("selected.json");
        for data in [
            "{bad",
            "{\"schema_version\":2,\"timezone\":\"Asia/Seoul\",\"list_filter\":\"all\",\"selected_threads\":[]}",
        ] {
            fs::write(&path, data).unwrap();
            assert!(Selection::load(&path).is_err());
            assert_eq!(fs::read_to_string(&path).unwrap(), data);
        }
    }
}
