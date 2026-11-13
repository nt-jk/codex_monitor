//! 명시적으로 고른 Thread ID·별칭·기간 필터를 관리하고 뷰어 JSON에 저장합니다.
//! 선택 목록과 발견된 Thread 목록을 분리해 새 세션이 자동 선택되지 않게 합니다.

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
    // 저장하는 별칭(label)은 선택 시점의 제목이며 이후 데몬 제목과 자동 동기화하지 않습니다.
    pub thread_id: String,
    pub label: String,
}
impl Selected {
    /// 기존 빈 별칭도 화면에서 보완하며 저장한 별칭 자체는 변경하지 않습니다.
    pub fn title<'a>(&'a self, thread: Option<&'a Thread>) -> std::borrow::Cow<'a, str> {
        if !self.label.trim().is_empty() {
            self.label.as_str().into()
        } else {
            thread
                .map(Thread::title)
                .unwrap_or_else(|| self.thread_id.as_str().into())
        }
    }
}
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct Selection {
    // 메타데이터와 분리한 사용자 선택 상태입니다. Vec의 순서가 모니터 행 순서가 됩니다.
    pub schema_version: u32,
    pub timezone: String,
    pub list_filter: Range,
    pub selected_threads: Vec<Selected>,
}
impl Default for Selection {
    /// 첫 실행의 기본 선택 상태를 만듭니다. 전체 기간과 빈 목록이며 자동 선택은 하지 않습니다.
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
    /// 선택 JSON을 읽고 스키마·시간대·ID의 빈 값/중복을 검사합니다.
    /// 파일이 없을 때만 기본값을 쓰고, 손상·권한 오류는 반환하여 기존 파일을 덮어쓰지 않게 합니다.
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
        // HashSet::insert는 처음 보는 ID에만 true를 반환하므로 순회하면서 중복도 찾습니다.
        ensure!(
            state
                .selected_threads
                .iter()
                .all(|s| !s.thread_id.is_empty() && ids.insert(&s.thread_id)),
            "Empty or duplicate selected Thread ID"
        );
        Ok(state)
    }
    /// 주어진 Thread ID가 명시적으로 선택된 목록에 있는지 검사합니다.
    pub fn has(&self, id: &str) -> bool {
        self.selected_threads.iter().any(|s| s.thread_id == id)
    }
    /// 선택된 ID면 제거하고, 아니면 ID와 현재 제목을 메모리 목록에 추가합니다.
    /// `&mut self`는 이 메서드가 선택 상태를 바꾼다는 뜻이며 파일 저장은 save를 따로 호출해야 합니다.
    pub fn toggle(&mut self, thread: &Thread) {
        if self.has(&thread.id) {
            self.selected_threads.retain(|s| s.thread_id != thread.id);
        } else {
            self.selected_threads.push(Selected {
                thread_id: thread.id.clone(),
                label: thread.title().into_owned(),
            });
        }
    }
    /// 화면 필터와 무관하게 선택된 모든 ID를 복제한 목록을 반환합니다.
    /// 복제한 String은 조회 worker로 소유권을 넘길 수 있습니다.
    pub fn monitor_ids(&self) -> Vec<String> {
        self.selected_threads
            .iter()
            .map(|s| s.thread_id.clone())
            .collect()
    }
    /// 선택 상태를 JSON으로 저장하고 같은 폴더의 임시 파일을 이용해 원자적으로 교체합니다.
    /// 검증·쓰기·동기화·교체 실패는 오류로 반환하며 AppData/시스템 임시 폴더로 우회하지 않습니다.
    /// 여기서는 저장 경로를 검사하며, JSON 스키마·ID 검사는 load가 담당합니다.
    pub fn save(&self, path: &Path) -> Result<()> {
        crate::storage::validate_path(path)?;
        let parent = path.parent().context("Selection path has no parent")?;
        crate::storage::prepare_directory(parent)?;
        // 같은 폴더에 임시 파일을 둬 시스템 임시 폴더를 쓰지 않고 최종 교체를 준비합니다.
        let mut temp = tempfile::NamedTempFile::new_in(parent)?;
        serde_json::to_writer_pretty(&mut temp, self)?;
        temp.write_all(b"\n")?;
        // 직렬화한 내용을 디스크에 동기화한 뒤 최종 파일명으로 교체합니다.
        temp.as_file().sync_all()?;
        temp.persist(path)
            .map_err(|e| e.error)
            .context("Atomic selection replacement failed")?;
        Ok(())
    }
}

/// 실행 파일 옆 data/selected-threads.json 경로를 반환합니다. 현재 작업 폴더와 무관합니다.
pub fn state_path() -> Result<PathBuf> {
    Ok(crate::storage::directory("data")?.join("selected-threads.json"))
}

// Monitor rows come from explicit saved selections, never from discovered IDs.
/// 저장된 선택 순서대로 행을 만들고 조회된 Thread가 없으면 None을 붙입니다.
/// `'a`는 반환된 참조가 입력 selection·threads보다 오래 살아남을 수 없다는 수명 표기입니다.
/// 새로 발견한 ID를 자동 추가하거나 누락된 선택을 제거하지 않습니다.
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
    /// 선택 테스트에 필요한 최소 Thread를 가짜 ID와 idle 상태로 만듭니다.
    fn thread(id: &str) -> Thread {
        serde_json::from_value(json!({"id":id,"createdAt":0,"status":{"type":"idle"}})).unwrap()
    }
    #[test]
    fn blank_saved_labels_fall_back_without_rewriting_selection() {
        let mut selected = Selected {
            thread_id: "mock-id".into(),
            label: "  ".into(),
        };
        let mut t = thread("mock-id");
        t.source = json!({"subAgent":{"thread_spawn":{"agent_nickname":"Ada","agent_path":"/root/review"}}});
        assert_eq!(selected.title(Some(&t)), "Ada · review");
        assert_eq!(selected.title(None), "mock-id");
        assert_eq!(selected.label, "  ");
        selected.label = "사용자 별칭".into();
        assert_eq!(selected.title(Some(&t)), "사용자 별칭");
    }
    #[test]
    /// 필터 변경·조회 누락·새 세션 발견에도 명시적 선택이 유지되고 저장/복원되는지 검증합니다.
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
    /// 손상 JSON과 미지원 스키마를 읽을 때 오류가 나고 원본 파일은 그대로인지 검증합니다.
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
