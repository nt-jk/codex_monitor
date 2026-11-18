//! 명시적으로 고른 Thread ID·표시 이름·기간 필터를 실행 중 메모리에서만 관리합니다.
//! 선택 목록과 발견된 Thread 목록을 분리해 새 세션이 자동 선택되지 않게 합니다.

use crate::model::{Range, Thread};
use std::collections::BTreeMap;

#[derive(Clone, Debug)]
pub struct Selected {
    // 비어 있으면 조회된 현재 제목을 사용합니다. 명시한 별칭은 실행 중에만 유지합니다.
    pub thread_id: String,
    pub label: String,
}
impl Selected {
    /// 빈 표시 이름은 화면에서 보완하며 메모리의 이름 자체는 변경하지 않습니다.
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
#[derive(Clone, Debug)]
pub struct Selection {
    // 메타데이터와 분리한 사용자 선택 상태입니다. Vec의 순서가 모니터 행 순서가 됩니다.
    pub list_filter: Range,
    pub selected_threads: Vec<Selected>,
}
impl Default for Selection {
    /// 첫 실행의 기본 선택 상태를 만듭니다. 전체 기간과 빈 목록이며 자동 선택은 하지 않습니다.
    fn default() -> Self {
        Self {
            list_filter: Range::All,
            selected_threads: Vec::new(),
        }
    }
}
impl Selection {
    /// 주어진 Thread ID가 명시적으로 선택된 목록에 있는지 검사합니다.
    pub fn has(&self, id: &str) -> bool {
        self.selected_threads.iter().any(|s| s.thread_id == id)
    }
    /// 선택된 ID면 제거하고, 아니면 별칭 없이 ID를 메모리 목록에 추가합니다.
    /// `&mut self`는 이 메서드가 선택 상태를 바꾼다는 뜻이며 디스크에는 저장하지 않습니다.
    pub fn toggle(&mut self, thread: &Thread) {
        if self.has(&thread.id) {
            self.selected_threads.retain(|s| s.thread_id != thread.id);
        } else {
            self.selected_threads.push(Selected {
                thread_id: thread.id.clone(),
                label: String::new(),
            });
        }
    }
    /// 메타데이터가 없어도 사용자가 지정한 선택만 메모리에서 제거합니다.
    pub fn remove(&mut self, id: &str) {
        self.selected_threads
            .retain(|selected| selected.thread_id != id);
    }
    /// 화면 필터와 무관하게 선택된 모든 ID를 복제한 목록을 반환합니다.
    /// 복제한 String은 조회 worker로 소유권을 넘길 수 있습니다.
    pub fn monitor_ids(&self) -> Vec<String> {
        self.selected_threads
            .iter()
            .map(|s| s.thread_id.clone())
            .collect()
    }
}

// Monitor rows come from explicit in-memory selections, never from discovered IDs.
/// 메모리의 선택 순서대로 행을 만들고 조회된 Thread가 없으면 None을 붙입니다.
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
    fn blank_labels_fall_back_without_changing_selection() {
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
    fn selected_title_follows_refreshed_metadata() {
        let mut selection = Selection::default();
        let mut thread = thread("chosen");
        thread.preview = "첫 메시지".into();
        selection.toggle(&thread);
        let selected = &selection.selected_threads[0];
        assert_eq!(selected.title(Some(&thread)), "첫 메시지");

        thread.name = Some("갱신된 제목".into());
        assert_eq!(selected.title(Some(&thread)), "갱신된 제목");
        assert_eq!(selection.monitor_ids(), ["chosen"]);
    }
    #[test]
    /// 필터 변경·조회 누락·새 세션 발견에도 명시적 선택이 유지되며 새 실행에서 초기화되는지 검증합니다.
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
        // A new invocation always starts empty with the All filter.
        let restarted = Selection::default();
        assert!(restarted.monitor_ids().is_empty());
        assert_eq!(restarted.list_filter, Range::All);
        state.remove("chosen-a");
        assert_eq!(state.monitor_ids(), ["chosen-b"]);
        state.remove("missing-id");
        assert_eq!(state.monitor_ids(), ["chosen-b"]);
        state.remove("chosen-b");
        assert!(state.monitor_ids().is_empty());
    }
}
