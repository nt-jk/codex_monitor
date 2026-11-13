//! 표시 대상과 참고 부모를 분리한 Thread 트리. 네트워크나 선택 상태를 변경하지 않습니다.
use crate::model::Thread;
use std::collections::{BTreeMap, HashSet};

#[derive(Clone)]
pub(crate) struct TreeRow {
    pub id: String,
    pub prefix: String,
    pub reference: bool,
    pub parent: Option<String>,
    pub has_children: bool,
}

/// 그룹 해제 시 원래 대상 순서만 표시하며 참고 부모·접힘은 적용하지 않습니다.
pub(crate) fn display_rows(
    ids: &[String],
    threads: &BTreeMap<String, Thread>,
    collapsed: &HashSet<String>,
    grouped: bool,
) -> Vec<TreeRow> {
    if grouped {
        visible(rows(ids, threads), collapsed)
    } else {
        ids.iter()
            .map(|id| TreeRow {
                id: id.clone(),
                prefix: String::new(),
                reference: false,
                parent: None,
                has_children: false,
            })
            .collect()
    }
}

/// 보기 전환 후 같은 ID에 포커스를 유지하고 숨겨진 자식이면 가장 가까운 표시 조상으로 갑니다.
pub(crate) fn focus_index(
    rows: &[TreeRow],
    id: &str,
    threads: &BTreeMap<String, Thread>,
) -> Option<usize> {
    let mut current = id;
    for _ in 0..32 {
        if let Some(index) = rows.iter().position(|row| row.id == current) {
            return Some(index);
        }
        current = threads.get(current)?.parent_id()?;
    }
    None
}

/// 입력 순서를 형제 순서로 유지합니다. 누락 부모는 참고 행이며 순환/과도한 깊이는 제한합니다.
pub(crate) fn rows(ids: &[String], threads: &BTreeMap<String, Thread>) -> Vec<TreeRow> {
    let targets: HashSet<_> = ids.iter().cloned().collect();
    let mut nodes = Vec::new();
    let mut known = HashSet::new();
    for id in ids {
        let mut current = id.as_str();
        for _ in 0..32 {
            if !known.insert(current.to_owned()) {
                break;
            }
            nodes.push(current.to_owned());
            match threads.get(current).and_then(Thread::parent_id) {
                Some(parent) => current = parent,
                None => break,
            }
        }
    }
    let mut children: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    let mut roots = Vec::new();
    for id in &nodes {
        if let Some(parent) = threads
            .get(id)
            .and_then(Thread::parent_id)
            .filter(|p| known.contains(*p))
        {
            children.entry(parent).or_default().push(id);
        } else {
            roots.push(id.as_str());
        }
    }
    let mut result = Vec::new();
    let mut visited = HashSet::new();
    // 순환만 있는 묶음도 마지막에 한 번씩 표시합니다.
    for root in roots.into_iter().chain(nodes.iter().map(String::as_str)) {
        let mut stack = vec![(root, String::new(), String::new(), None)];
        while let Some((id, prefix, continuation, parent)) = stack.pop() {
            if !visited.insert(id) {
                continue;
            }
            result.push(TreeRow {
                id: id.into(),
                prefix,
                reference: !targets.contains(id),
                parent,
                has_children: children.get(id).is_some_and(|kids| !kids.is_empty()),
            });
            if let Some(kids) = children.get(id) {
                for (index, child) in kids.iter().enumerate().rev() {
                    let last = index + 1 == kids.len();
                    let indent = if continuation.chars().count() > 24 {
                        "… ".into()
                    } else {
                        continuation.clone()
                    };
                    stack.push((
                        child,
                        format!("{indent}{}", if last { "└─ " } else { "├─ " }),
                        format!("{indent}{}", if last { "   " } else { "│  " }),
                        Some(id.to_owned()),
                    ));
                }
            }
        }
    }
    result
}

/// 접힌 조상의 자손만 화면에서 숨깁니다. 원본 대상/선택 목록은 수정하지 않습니다.
pub(crate) fn visible(rows: Vec<TreeRow>, collapsed: &HashSet<String>) -> Vec<TreeRow> {
    let mut hidden = HashSet::new();
    rows.into_iter()
        .filter(|row| {
            if row
                .parent
                .as_ref()
                .is_some_and(|id| collapsed.contains(id) || hidden.contains(id))
            {
                hidden.insert(row.id.clone());
                false
            } else {
                true
            }
        })
        .collect()
}

/// 오른쪽: 펼침/첫 자식, 왼쪽: 접기/부모. 참고 부모에도 동일하게 적용합니다.
pub(crate) fn navigate(
    rows: &[TreeRow],
    index: usize,
    right: bool,
    collapsed: &mut HashSet<String>,
) -> usize {
    let Some(row) = rows.get(index) else {
        return index;
    };
    if right {
        if row.has_children && !collapsed.remove(&row.id) {
            return rows
                .iter()
                .position(|child| child.parent.as_deref() == Some(&row.id))
                .unwrap_or(index);
        }
    } else if row.has_children && !collapsed.contains(&row.id) {
        collapsed.insert(row.id.clone());
    } else if let Some(parent) = &row.parent {
        return rows.iter().position(|r| &r.id == parent).unwrap_or(index);
    }
    index
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn thread(id: &str, parent: Option<&str>) -> Thread {
        serde_json::from_value(json!({"id":id,"createdAt":0,"status":{"type":"idle"},"source":{"subAgent":{"thread_spawn":{"parent_thread_id":parent}}}})).unwrap()
    }
    #[test]
    fn groups_siblings_and_nested_children_with_reference_parent() {
        let threads = BTreeMap::from([
            ("a".into(), thread("a", Some("parent"))),
            ("b".into(), thread("b", Some("parent"))),
            ("c".into(), thread("c", Some("a"))),
        ]);
        let input = vec!["a".into(), "b".into(), "c".into(), "other".into()];
        let result = rows(&input, &threads);
        assert_eq!(
            result.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            ["parent", "a", "c", "b", "other"]
        );
        assert!(result[0].reference);
        assert_eq!(result[1].prefix, "├─ ");
        assert_eq!(result[2].prefix, "│  └─ ");
        assert_eq!(result[3].prefix, "└─ ");
        assert_eq!(result.iter().filter(|r| !r.reference).count(), input.len());
        let only = rows(&["c".into()], &threads);
        assert_eq!(
            only.iter()
                .filter(|r| !r.reference)
                .map(|r| r.id.as_str())
                .collect::<Vec<_>>(),
            ["c"]
        );
    }
    #[test]
    fn arrows_fold_unfold_and_move_to_parent_without_changing_targets() {
        let mut threads = BTreeMap::from([
            ("a".into(), thread("a", Some("parent"))),
            ("b".into(), thread("b", Some("a"))),
        ]);
        let ids = vec!["a".into(), "b".into(), "other".into()];
        let all = rows(&ids, &threads);
        let mut collapsed = HashSet::new();
        assert_eq!(navigate(&all, 2, false, &mut collapsed), 1); // leaf -> parent
        assert_eq!(navigate(&all, 1, false, &mut collapsed), 1); // fold a
        let display = visible(rows(&ids, &threads), &collapsed);
        assert_eq!(
            display.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            ["parent", "a", "other"]
        );
        assert_eq!(navigate(&display, 1, false, &mut collapsed), 0); // folded a -> parent
        assert_eq!(navigate(&display, 0, false, &mut collapsed), 0); // reference parent folds
        threads.insert("new".into(), thread("new", Some("a")));
        let new_ids = vec!["a".into(), "b".into(), "other".into(), "new".into()];
        let display = visible(rows(&new_ids, &threads), &collapsed);
        assert_eq!(
            display.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            ["parent", "other"]
        );
        assert_eq!(navigate(&display, 0, true, &mut collapsed), 0); // unfold parent
        let display = visible(rows(&new_ids, &threads), &collapsed);
        assert_eq!(navigate(&display, 0, true, &mut collapsed), 1); // open parent -> child
        assert_eq!(navigate(&display, 1, true, &mut collapsed), 1); // unfold a
        assert_eq!(visible(rows(&new_ids, &threads), &collapsed).len(), 5);
        assert_eq!(ids, ["a", "b", "other"]);
        assert_eq!(navigate(&display, 2, true, &mut collapsed), 2); // leaf does nothing
    }

    #[test]
    fn flat_view_restores_all_targets_and_grouping_preserves_folds_and_focus() {
        let threads = BTreeMap::from([
            ("child".into(), thread("child", Some("parent"))),
            ("parent".into(), thread("parent", None)),
        ]);
        // 모니터의 명시적 순서도 그대로 유지하며 선택하지 않은 부모는 평면 목록에 넣지 않습니다.
        let ids = vec!["child".into(), "other".into()];
        let mut collapsed = HashSet::from(["parent".into()]);
        let grouped = display_rows(&ids, &threads, &collapsed, true);
        assert_eq!(
            grouped.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
            ["parent", "other"]
        );
        assert!(grouped[0].reference);
        let flat = display_rows(&ids, &threads, &collapsed, false);
        assert_eq!(
            flat.iter().map(|r| &r.id).collect::<Vec<_>>(),
            ids.iter().collect::<Vec<_>>()
        );
        assert!(
            flat.iter().all(|r| !r.reference
                && !r.has_children
                && r.parent.is_none()
                && r.prefix.is_empty())
        );
        assert_eq!(focus_index(&flat, "child", &threads), Some(0));
        assert_eq!(focus_index(&grouped, "child", &threads), Some(0));
        assert_eq!(focus_index(&grouped, "other", &threads), Some(1));
        assert_eq!(focus_index(&flat, "parent", &threads), None);
        // 평면 행은 화살표를 적용해도 이동하거나 접힘을 변경하지 않습니다.
        assert_eq!(navigate(&flat, 0, true, &mut collapsed), 0);
        assert_eq!(navigate(&flat, 0, false, &mut collapsed), 0);
        assert_eq!(collapsed, HashSet::from(["parent".into()]));
        assert_eq!(display_rows(&ids, &threads, &collapsed, true).len(), 2);
        assert_eq!(ids, ["child", "other"]);
        assert!(display_rows(&[], &threads, &collapsed, false).is_empty());
        assert_eq!(focus_index(&[], "child", &threads), None);
    }

    #[test]
    fn repeated_toggles_keep_nested_folds_targets_and_nearest_visible_focus() {
        let threads = BTreeMap::from([
            ("root".into(), thread("root", None)),
            ("child".into(), thread("child", Some("root"))),
            ("grandchild".into(), thread("grandchild", Some("child"))),
            ("leaf".into(), thread("leaf", Some("grandchild"))),
            (
                "unselected-sibling".into(),
                thread("unselected-sibling", Some("root")),
            ),
        ]);
        let ids = vec!["leaf".into(), "child".into()];
        let mut collapsed = HashSet::from(["child".into()]);
        for _ in 0..200 {
            let flat = display_rows(&ids, &threads, &collapsed, false);
            assert_eq!(
                flat.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
                ["leaf", "child"]
            );
            let grouped = display_rows(&ids, &threads, &collapsed, true);
            assert_eq!(
                grouped.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
                ["root", "child"]
            );
            assert_eq!(focus_index(&grouped, "leaf", &threads), Some(1));
            assert_eq!(navigate(&grouped, 1, true, &mut collapsed), 1);
            let open = display_rows(&ids, &threads, &collapsed, true);
            assert_eq!(
                open.iter().map(|r| r.id.as_str()).collect::<Vec<_>>(),
                ["root", "child", "grandchild", "leaf"]
            );
            assert_eq!(focus_index(&open, "leaf", &threads), Some(3));
            assert_eq!(navigate(&open, 1, false, &mut collapsed), 1);
        }
        assert_eq!(collapsed, HashSet::from(["child".into()]));
        assert_eq!(ids, ["leaf", "child"]);
    }

    #[test]
    fn cycles_and_self_parents_never_duplicate_or_loop() {
        let threads = BTreeMap::from([
            ("a".into(), thread("a", Some("b"))),
            ("b".into(), thread("b", Some("a"))),
            ("self".into(), thread("self", Some("self"))),
        ]);
        let result = rows(&["a".into(), "self".into()], &threads);
        assert_eq!(result.len(), 3);
        assert_eq!(
            result.iter().map(|r| &r.id).collect::<HashSet<_>>().len(),
            3
        );
    }
}
