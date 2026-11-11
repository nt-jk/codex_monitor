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
        let parent = path.parent().context("Selection path has no parent")?;
        prepare_directory(parent)?;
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
    let base = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
    } else {
        std::env::var_os("XDG_STATE_HOME")
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|p| PathBuf::from(p).join(".local/state")))
    };
    let path = base
        .context("Cannot locate current user's application data directory")?
        .join("CodexSessionMonitor")
        .join("selected-threads.json");
    // Resolve existing ancestors before comparison so a redirected app-data path
    // cannot accidentally put viewer writes under Codex's own storage.
    let resolved = resolve_existing(&path)?;
    let mut forbidden = Vec::new();
    if let Some(home) = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" }) {
        forbidden.push(PathBuf::from(home).join(".codex"));
    }
    if let Some(home) = std::env::var_os("CODEX_HOME") {
        forbidden.push(PathBuf::from(home));
    }
    for dir in forbidden {
        let dir = resolve_existing(&dir)?;
        let target = resolved.to_string_lossy().replace('\\', "/").to_lowercase();
        let root = dir
            .to_string_lossy()
            .replace('\\', "/")
            .trim_end_matches('/')
            .to_lowercase();
        ensure!(
            target != root && !target.starts_with(&(root + "/")),
            "Viewer selection storage cannot be inside CODEX_HOME"
        );
    }
    Ok(path)
}
fn resolve_existing(path: &Path) -> Result<PathBuf> {
    if path.exists() {
        return Ok(path.canonicalize()?);
    }
    let parent = path.parent().context("No existing path ancestor")?;
    Ok(resolve_existing(parent)?.join(path.file_name().context("Path has no filename")?))
}
fn prepare_directory(path: &Path) -> Result<()> {
    fs::create_dir_all(path)?;
    ensure!(
        !fs::symlink_metadata(path)?.file_type().is_symlink(),
        "Selection directory must not be a symlink"
    );
    #[cfg(windows)]
    crate::windows::private_directory(path)?;
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(path, fs::Permissions::from_mode(0o700))?;
    }
    Ok(())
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
        let dir = tempfile::tempdir().unwrap();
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
        let dir = tempfile::tempdir().unwrap();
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
