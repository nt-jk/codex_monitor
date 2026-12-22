use super::*;
use crate::client::tests::{mock, receive, reply};
use crate::{i18n::Language, tui::activity_view::make_view};
use serde_json::json;
use tungstenite::Message;

fn active() -> Thread {
    serde_json::from_value(json!({"id":"t","createdAt":0,"status":{"type":"active","activeFlags":["waitingOnApproval","waitingOnUserInput"]}})).unwrap()
}
fn question() -> Value {
    json!({"id":"q","type":"agentMessage","text":"","questions":[{"title":"어느 방향?","options":["왼쪽","오른쪽"]}]})
}
fn turn(id: &str, status: &str) -> Value {
    json!({"data":[{"id":id,"status":status,"items":[]}]})
}

#[test]
fn all_wait_flags_survive_stale_or_failed_history_without_duplicate_question_wait() {
    let mut s = ActivitySnapshot::empty(false);
    s.turn = Some("a".into());
    s.running = true;
    s.add_items(
        &[
            question(),
            question(),
            json!({"id":"cmd","type":"commandExecution","status":"inProgress"}),
        ],
        &mut HashSet::new(),
    )
    .unwrap();
    assert_eq!(s.questions.len(), 1);
    for lang in [Language::Kor, Language::Eng] {
        let view = make_view(Some(&active()), true, Some(&Ok(s.clone())), None, lang);
        assert_eq!(view.summaries.len(), 3);
        assert!(view.summaries[1].0.contains(if lang == Language::Kor {
            "질문 대기 중"
        } else {
            "Waiting for answer"
        }));
        assert!(view.details.iter().any(|s| s.contains("어느 방향")));
        assert!(view.summaries[1].0.contains("어느 방향?"));
        assert!(view.summaries[0].0.contains(if lang == Language::Kor {
            "CLI에서 확인"
        } else {
            "in the CLI"
        }));
    }
    s.at = Utc::now() - chrono::Duration::seconds(31);
    assert_eq!(
        make_view(Some(&active()), true, Some(&Ok(s)), None, Language::Kor)
            .summaries
            .len(),
        2
    );
    let error = Err(anyhow::anyhow!("unavailable"));
    assert_eq!(
        make_view(Some(&active()), true, Some(&error), None, Language::Kor)
            .summaries
            .len(),
        2
    );
    assert!(
        make_view(Some(&active()), false, Some(&error), None, Language::Kor)
            .summaries
            .is_empty()
    );
}

#[test]
fn answered_question_record_does_not_keep_a_current_wait_indicator() {
    let mut snapshot = ActivitySnapshot::empty(false);
    snapshot.running = true;
    snapshot
        .add_items(&[question()], &mut HashSet::new())
        .unwrap();
    let mut thread = active();
    thread.status = Status::Active {
        active_flags: vec![],
    };
    for lang in [Language::Kor, Language::Eng] {
        let waiting = make_view(Some(&thread), true, Some(&Ok(snapshot.clone())), None, lang);
        assert_eq!(waiting.summaries.len(), 1);
        assert!(waiting.summaries[0].0.contains(if lang == Language::Kor {
            "질문 기록 · 답변 미확인"
        } else {
            "Recorded questions · reply unverified"
        }));
        assert!(waiting.summaries[0].0.contains("어느 방향?"));
        let mut answered = snapshot.clone();
        answered
            .add_items(
                &[answer("reply", &[&snapshot.questions[0].id])],
                &mut HashSet::new(),
            )
            .unwrap();
        let working = make_view(Some(&thread), true, Some(&Ok(answered)), None, lang);
        assert!(!working.confirmed);
        assert!(working.summaries.is_empty());
        assert!(!working.details.iter().any(|s| s.contains("어느 방향")));
    }
}

fn answer(id: &str, question_ids: &[&str]) -> Value {
    let replies: Vec<_> = question_ids
        .iter()
        .map(|id| json!({"questionItemId":id,"question":"어느 방향?","answer":"왼쪽"}))
        .collect();
    json!({"type":"userMessage","id":id,"content":[{"type":"text","text":format!("<send_user_message_question_reply>\n{}\n</send_user_message_question_reply>", json!(replies))}]})
}

#[test]
fn continued_work_without_reply_is_not_a_confirmed_question_wait() {
    let mut snapshot = ActivitySnapshot::empty(false);
    snapshot.running = true;
    snapshot.add_items(&[
        question(),
        json!({"id":"continued","type":"agentMessage","text":"not test; continuing without an answer"}),
        json!({"id":"cmd","type":"commandExecution","status":"inProgress"}),
    ], &mut HashSet::new()).unwrap();
    let mut thread = active();
    for lang in [Language::Kor, Language::Eng] {
        thread.status = Status::Active {
            active_flags: vec![],
        };
        let view = make_view(Some(&thread), true, Some(&Ok(snapshot.clone())), None, lang);
        assert!(!view.confirmed);
        assert_eq!(view.summaries.len(), 2);
        assert!(view.summaries.iter().all(|(_, attention)| !attention));
        assert!(!view.summaries[0].0.contains(if lang == Language::Kor {
            "질문 대기 중"
        } else {
            "Waiting for answer"
        }));
        assert!(
            view.details
                .iter()
                .any(|s| s.contains(if lang == Language::Kor {
                    "만료 여부는 확인할 수 없음"
                } else {
                    "expiry state is unknown"
                }))
        );
        // Only the actual status flag confirms input wait, regardless of work.
        thread.status = Status::Active {
            active_flags: vec!["waitingOnUserInput".into()],
        };
        let view = make_view(Some(&thread), true, Some(&Ok(snapshot.clone())), None, lang);
        assert!(view.confirmed);
        assert_eq!(view.summaries.len(), 2);
        assert!(view.summaries[0].1);
        assert!(view.summaries[0].0.contains("어느 방향?"));
    }
    // A local expiry cannot be inferred from age or subsequent assistant text.
    assert_eq!(snapshot.pending_questions().count(), 1);
}

#[test]
fn replies_resolve_only_matching_question_ids_across_pages_and_replays() {
    let mut q = question();
    q["questions"]
        .as_array_mut()
        .unwrap()
        .push(json!({"title":"두 번째?","options":null}));
    let first = json!(["request_user_input_async", "q", 0]).to_string();
    for reverse in [false, true] {
        let mut s = ActivitySnapshot::empty(false);
        let mut seen = HashSet::new();
        let mut pages = vec![vec![q.clone()], vec![answer("reply", &[&first])]];
        if reverse {
            pages.reverse();
        }
        for page in pages {
            s.add_items(&page, &mut seen).unwrap();
        }
        assert_eq!(s.pending_questions().count(), 1);
        assert_eq!(s.pending_questions().next().unwrap().title, "두 번째?");
        // Polling the same items again cannot restore an answered question.
        s.add_items(&[q.clone()], &mut seen).unwrap();
        assert_eq!(s.pending_questions().count(), 1);
        // Legacy desktop clients resolve the complete source message ID.
        s.add_items(&[answer("legacy", &["q"])], &mut seen).unwrap();
        assert_eq!(s.pending_questions().count(), 0);
    }
    let mut s = ActivitySnapshot::empty(false);
    s.add_items(
        &[q, answer("unrelated", &["different-message"])],
        &mut HashSet::new(),
    )
    .unwrap();
    assert_eq!(s.pending_questions().count(), 2);
}

#[test]
fn question_reply_parser_rejects_ordinary_text_and_non_user_items() {
    let valid = answer("reply", &["q"]);
    assert_eq!(
        answered_question_ids(&valid["content"]).unwrap(),
        HashSet::from(["q".to_string()])
    );
    for text in [
        "왼쪽",
        &format!("example: {}", valid["content"][0]["text"].as_str().unwrap()),
    ] {
        assert!(
            answered_question_ids(&json!([{"type":"text","text":text}]))
                .unwrap()
                .is_empty()
        );
    }
    for text in [
        "<send_user_message_question_reply>not json</send_user_message_question_reply>",
        "<send_user_message_question_reply>[{\"questionItemId\":\"q\"}]</send_user_message_question_reply>",
    ] {
        assert!(answered_question_ids(&json!([{"type":"text","text":text}])).is_err());
    }
    let mut assistant = valid.clone();
    assistant["type"] = json!("agentMessage");
    let mut s = ActivitySnapshot::empty(false);
    s.add_items(&[question(), assistant], &mut HashSet::new())
        .unwrap();
    assert_eq!(s.pending_questions().count(), 1);
}

#[test]
fn polling_same_running_turn_removes_answered_question_and_keeps_new_question() {
    for legacy in [false, true] {
        let (mut client, server) = mock(move |mut ws| {
            for stage in 0..3 {
                let mut items = vec![question()];
                if stage > 0 {
                    items.insert(0, answer("reply", &["q"]));
                }
                if stage == 2 {
                    let mut next_question = question();
                    next_question["id"] = json!("new-question");
                    items.push(next_question);
                }
                let r = receive(&mut ws);
                assert_eq!(
                    r["params"]["itemsView"],
                    if legacy { "full" } else { "notLoaded" }
                );
                if legacy {
                    reply(
                        &mut ws,
                        r["id"].clone(),
                        json!({"data":[{"id":"a","status":"inProgress","itemsView":"full","items":items}]}),
                    );
                } else {
                    reply(&mut ws, r["id"].clone(), turn("a", "inProgress"));
                    let r = receive(&mut ws);
                    assert_eq!(r["method"], "thread/items/list");
                    let entries: Vec<_> = items
                        .into_iter()
                        .map(|item| json!({"turnId":"a","item":item}))
                        .collect();
                    reply(
                        &mut ws,
                        r["id"].clone(),
                        json!({"data":entries,"nextCursor":null}),
                    );
                }
                let r = receive(&mut ws);
                reply(&mut ws, r["id"].clone(), turn("a", "inProgress"));
            }
        });
        let mut thread = active();
        thread.status = Status::Active {
            active_flags: vec![],
        };
        for expected in [1, 0, 1] {
            let snapshot = fetch(&mut client, "t", &mut legacy.clone()).unwrap();
            assert!(snapshot.running);
            assert_eq!(snapshot.pending_questions().count(), expected);
            let view = make_view(
                Some(&thread),
                true,
                Some(&Ok(snapshot.clone())),
                None,
                Language::Kor,
            );
            assert_eq!(view.summaries.len(), expected);
            if expected > 0 {
                assert!(view.summaries[0].0.starts_with("질문 기록 · 답변 미확인"));
            }
            let mut completed = snapshot;
            completed.running = false;
            assert!(
                make_view(
                    Some(&thread),
                    true,
                    Some(&Ok(completed)),
                    None,
                    Language::Kor
                )
                .summaries
                .is_empty()
            );
        }
        server.join().unwrap();
    }
}

#[test]
fn reply_id_overflow_is_an_error_instead_of_reopening_answered_questions() {
    let ids: Vec<_> = (0..301).map(|i| format!("q{i}")).collect();
    let refs: Vec<_> = ids.iter().map(String::as_str).collect();
    assert!(answered_question_ids(&answer("many", &refs)["content"]).is_err());
}

#[test]
fn paging_rechecks_turn_and_completed_tools_are_not_waits() {
    let (mut client, server) = mock(|mut ws| {
        let r = receive(&mut ws);
        assert_eq!(r["params"]["itemsView"], "notLoaded");
        reply(&mut ws, r["id"].clone(), turn("a", "inProgress"));
        for (cursor, next) in [(Value::Null, json!("older")), (json!("older"), Value::Null)] {
            let r = receive(&mut ws);
            assert_eq!(r["method"], "thread/items/list");
            assert_eq!(r["params"]["cursor"], cursor);
            reply(
                &mut ws,
                r["id"].clone(),
                json!({"data":[{"turnId":"a","item":question()},{"turnId":"a","item":{"id":"c","type":"commandExecution","status":"completed"}}],"nextCursor":next}),
            );
        }
        let r = receive(&mut ws);
        reply(&mut ws, r["id"].clone(), turn("a", "inProgress"));
    });
    let s = fetch(&mut client, "t", &mut false).unwrap();
    server.join().unwrap();
    assert_eq!(s.questions.len(), 1);
    assert!(!s.partial);
    assert!(s.facts.is_empty());
}

#[test]
fn turn_replacement_during_query_clears_old_questions() {
    let (mut client, server) = mock(|mut ws| {
        let r = receive(&mut ws);
        reply(&mut ws, r["id"].clone(), turn("old", "inProgress"));
        let r = receive(&mut ws);
        reply(
            &mut ws,
            r["id"].clone(),
            json!({"data":[{"turnId":"old","item":question()}]}),
        );
        let r = receive(&mut ws);
        reply(&mut ws, r["id"].clone(), turn("new", "inProgress"));
    });
    let s = fetch(&mut client, "t", &mut false).unwrap();
    server.join().unwrap();
    assert!(s.questions.is_empty());
    assert!(!s.running);
}

#[test]
fn only_unsupported_items_fall_back_to_bounded_latest_full_turn() {
    for code in [-32601, -32000] {
        let (mut client, server) = mock(move |mut ws| {
            let r = receive(&mut ws);
            reply(&mut ws, r["id"].clone(), turn("a", "inProgress"));
            let r = receive(&mut ws);
            ws.send(Message::Text(
                json!({"id":r["id"],"error":{"code":code,"message":"test"}})
                    .to_string()
                    .into(),
            ))
            .unwrap();
            if code == -32601 {
                let r = receive(&mut ws);
                assert_eq!(r["params"]["limit"], 1);
                assert_eq!(r["params"]["itemsView"], "full");
                reply(
                    &mut ws,
                    r["id"].clone(),
                    json!({"data":[{"id":"a","status":"inProgress","itemsView":"full","items":[question()]}]}),
                );
                let r = receive(&mut ws);
                reply(&mut ws, r["id"].clone(), turn("a", "inProgress"));
            }
        });
        let mut legacy = false;
        let result = fetch(&mut client, "t", &mut legacy);
        server.join().unwrap();
        assert_eq!(legacy, code == -32601);
        assert_eq!(result.is_ok(), code == -32601);
        if let Ok(s) = result {
            assert_eq!(s.interval(), 30);
            assert_eq!(s.questions.len(), 1);
        }
    }
}

#[test]
fn partial_scan_is_explicit_and_invalid_cursor_is_an_error() {
    for repeated in [false, true] {
        let (mut client, server) = mock(move |mut ws| {
            let r = receive(&mut ws);
            reply(&mut ws, r["id"].clone(), turn("a", "inProgress"));
            for n in 0..if repeated { 2 } else { 3 } {
                let r = receive(&mut ws);
                reply(
                    &mut ws,
                    r["id"].clone(),
                    json!({"data":[],"nextCursor":if repeated {"same".into()}else{format!("p{n}")}}),
                );
            }
            if !repeated {
                let r = receive(&mut ws);
                reply(&mut ws, r["id"].clone(), turn("a", "inProgress"));
            }
        });
        let result = fetch(&mut client, "t", &mut false);
        server.join().unwrap();
        if repeated {
            assert!(result.is_err());
        } else {
            assert!(result.unwrap().partial);
        }
    }
    assert!(parse_queue(json!({})).is_err());
    assert!(
        parse_queue(json!({"data":[],"nextCursor":"more"}))
            .unwrap()
            .partial
    );
}

#[test]
fn observed_events_end_and_expire_without_becoming_user_approvals() {
    let begin=EventNote::parse(&json!({"method":"item/autoApprovalReview/started","params":{"threadId":"t","turnId":"a","reviewId":"r","review":{"status":"inProgress"}}})).unwrap();
    let end=EventNote::parse(&json!({"method":"item/autoApprovalReview/completed","params":{"threadId":"t","turnId":"a","reviewId":"r","review":{"status":"approved"}}})).unwrap();
    assert_eq!(begin.key, end.key);
    assert!(!end.active);
    assert_ne!(begin.kind, Kind::Verification);
    let mut s = ActivitySnapshot::empty(false);
    s.running = true;
    s.turn = Some("a".into());
    s.events.push(begin);
    let mut t = active();
    t.status = Status::Active {
        active_flags: vec![],
    };
    assert_eq!(
        make_view(Some(&t), true, Some(&Ok(s.clone())), None, Language::Eng)
            .summaries
            .len(),
        1
    );
    s.events[0].at = Utc::now() - chrono::Duration::seconds(31);
    assert!(
        make_view(Some(&t), true, Some(&Ok(s)), None, Language::Eng)
            .summaries
            .is_empty()
    );
}

#[test]
fn goal_previews_show_status_and_objective_until_cleared_or_expired() {
    let thread: Thread = serde_json::from_value(json!({
        "id":"t", "createdAt":0, "status":{"type":"idle"}
    }))
    .unwrap();
    for (status, ko, en) in [
        ("active", "진행 중", "Active"),
        ("paused", "일시 정지", "Paused"),
        ("blocked", "진행 막힘", "Blocked"),
        ("usageLimited", "사용 한도 도달", "Usage limit reached"),
        ("budgetLimited", "예산 한도 도달", "Budget limit reached"),
        ("complete", "완료", "Complete"),
        ("futureStatus", "futureStatus", "futureStatus"),
    ] {
        let note = EventNote::parse(&json!({
            "method":"thread/goal/updated",
            "params":{"threadId":"t","goal":{"status":status,"objective":"문서 통합"}}
        }))
        .unwrap();
        let mut snapshot = ActivitySnapshot::empty(false);
        snapshot.events.push(note);
        for (lang, expected) in [(Language::Kor, ko), (Language::Eng, en)] {
            let view = make_view(Some(&thread), true, Some(&Ok(snapshot.clone())), None, lang);
            assert_eq!(view.summaries.len(), 1);
            assert!(view.summaries[0].0.contains(expected));
            assert!(view.summaries[0].0.contains("문서 통합"));
            assert!(!view.confirmed);
        }
        snapshot.events[0].at = Utc::now() - chrono::Duration::seconds(31);
        assert!(
            make_view(
                Some(&thread),
                true,
                Some(&Ok(snapshot.clone())),
                None,
                Language::Kor
            )
            .summaries
            .is_empty()
        );
        snapshot.events = vec![
            EventNote::parse(&json!({
                "method":"thread/goal/cleared", "params":{"threadId":"t"}
            }))
            .unwrap(),
        ];
        assert!(
            make_view(
                Some(&thread),
                true,
                Some(&Ok(snapshot)),
                None,
                Language::Kor
            )
            .summaries
            .is_empty()
        );
    }
}

#[test]
fn running_item_previews_describe_commands_tools_and_files_without_outputs() {
    let mut snapshot = ActivitySnapshot::empty(false);
    snapshot.running = true;
    snapshot.add_items(&[
        json!({"id":"c1","type":"commandExecution","status":"inProgress","command":"cargo test --locked","aggregatedOutput":"output-must-stay-hidden"}),
        json!({"id":"c2","type":"commandExecution","status":"inProgress","command":"cargo fmt --check"}),
        json!({"id":"m","type":"mcpToolCall","status":"inProgress","server":"example","tool":"search","arguments":{"body":"arguments-must-stay-hidden"}}),
        json!({"id":"d","type":"dynamicToolCall","status":"inProgress","namespace":"functions","tool":"exec"}),
        json!({"id":"f","type":"fileChange","status":"inProgress","changes":[{"path":"src/activity.rs"}]}),
        json!({"id":"done","type":"commandExecution","status":"completed","command":"completed-must-stay-hidden"}),
    ], &mut HashSet::new()).unwrap();
    let mut thread = active();
    thread.status = Status::Active {
        active_flags: vec![],
    };
    for lang in [Language::Kor, Language::Eng] {
        let view = make_view(Some(&thread), true, Some(&Ok(snapshot.clone())), None, lang);
        assert_eq!(view.summaries.len(), 4);
        for expected in [
            "cargo test --locked",
            "example/search",
            "functions/exec",
            "src/activity.rs",
        ] {
            assert!(view.summaries.iter().any(|(s, _)| s.contains(expected)));
            assert!(view.details.iter().any(|s| s.contains(expected)));
        }
        let all = format!("{:?} {:?}", view.summaries, view.details);
        for hidden in [
            "output-must-stay-hidden",
            "arguments-must-stay-hidden",
            "completed-must-stay-hidden",
        ] {
            assert!(!all.contains(hidden));
        }
    }
}

#[test]
fn event_previews_include_received_reasons_and_keep_long_text_in_details() {
    let mut thread = active();
    thread.status = Status::Active {
        active_flags: vec![],
    };
    let mut snapshot = ActivitySnapshot::empty(false);
    snapshot.running = true;
    for (notification, expected) in [
        (
            json!({"method":"error","params":{"threadId":"t","willRetry":true,"error":{"message":"Network retry"}}}),
            "Network retry",
        ),
        (
            json!({"method":"hook/started","params":{"threadId":"t","run":{"id":"h","executionMode":"sync","status":"running","statusMessage":"Checking files"}}}),
            "Checking files",
        ),
        (
            json!({"method":"item/autoApprovalReview/started","params":{"threadId":"t","reviewId":"r","review":{"status":"inProgress","rationale":"Read only command"}}}),
            "Read only command",
        ),
        (
            json!({"method":"mcpServer/startupStatus/updated","params":{"threadId":"t","name":"example-server","status":"starting"}}),
            "example-server",
        ),
    ] {
        snapshot.events = vec![EventNote::parse(&notification).unwrap()];
        for lang in [Language::Kor, Language::Eng] {
            let view = make_view(Some(&thread), true, Some(&Ok(snapshot.clone())), None, lang);
            assert_eq!(view.summaries.len(), 1);
            assert!(view.summaries[0].0.contains(expected));
        }
    }
    let objective = format!("한글\n목표\t\u{1b}{}-detail-tail", "긴 내용 ".repeat(80));
    snapshot.events = vec![
        EventNote::parse(&json!({
            "method":"thread/goal/updated",
            "params":{"threadId":"t","goal":{"status":"active","objective":objective}}
        }))
        .unwrap(),
    ];
    let view = make_view(
        Some(&thread),
        true,
        Some(&Ok(snapshot.clone())),
        None,
        Language::Kor,
    );
    let summary = &view.summaries[0].0;
    assert!(summary.contains("한글 목표"));
    assert!(summary.ends_with('…'));
    assert!(!summary.chars().any(char::is_control));
    assert!(ratatui::text::Span::raw(summary).width() <= 48);
    assert!(view.details.iter().any(|s| s.contains("-detail-tail")));
    assert!(
        make_view(
            Some(&thread),
            false,
            Some(&Ok(snapshot)),
            None,
            Language::Kor
        )
        .summaries
        .is_empty()
    );
}

#[test]
fn ten_targets_schedule_fairly_without_waiting_for_slow_results() {
    let (send, commands) = mpsc::channel();
    let (results, recv) = mpsc::channel();
    let mut lane = Lane::<ActivitySnapshot> {
        send,
        recv,
        busy: false,
        entries: BTreeMap::new(),
        started: Instant::now(),
    };
    let ids: Vec<_> = (0..10).map(|i| format!("t{i}")).collect();
    let mut seen = HashSet::new();
    for _ in 0..10 {
        lane.tick(&ids);
        let id = commands.try_recv().unwrap();
        assert!(seen.insert(id.clone()));
        let start = Instant::now();
        lane.tick(&ids);
        assert!(start.elapsed() < Duration::from_millis(100));
        assert!(commands.try_recv().is_err());
        results
            .send(Reply {
                id,
                result: Ok(ActivitySnapshot::empty(false)),
                interval: 10,
            })
            .unwrap();
    }
    lane.tick(&ids);
    assert!(commands.try_recv().is_err());
    assert_eq!(lane.entries.len(), 10);
    lane.tick(&[]);
    assert!(lane.entries.is_empty());
}

#[test]
#[ignore = "Explicit read-only additional-information probe"]
fn live_additional_information() {
    let path = crate::client::default_socket().unwrap();
    let mut c = Client::connect_activity(&path, false).unwrap();
    let ids = c.loaded_ids().unwrap();
    let mut queue = Client::connect_activity(&path, true).unwrap();
    for id in ids.into_iter().take(10) {
        let mut legacy = false;
        let start = Instant::now();
        let result = fetch(&mut c, &id, &mut legacy);
        match result {
            Ok(s) => {
                let thread = c.read_thread(&id).unwrap();
                let goals_with_objectives = c
                    .take_activity_events()
                    .iter()
                    .filter(|e| e.thread == id && e.kind == Kind::Goal && !e.context.is_empty())
                    .count();
                println!(
                    "thread={id} active={} questions={} pending_records={} status={:?} item_previews={} goal_objectives={} partial={} legacy={legacy} ms={}",
                    s.running,
                    s.questions.len(),
                    s.pending_questions().count(),
                    thread.status,
                    s.fact_details.len(),
                    goals_with_objectives,
                    s.partial,
                    start.elapsed().as_millis()
                );
            }
            Err(e) => println!("thread={id} activity_error={e}"),
        };
        match queue.activity_queue(&id).and_then(parse_queue) {
            Ok(q) => println!("queue_count={} partial={}", q.count, q.partial),
            Err(e) => println!("queue_error={e}"),
        };
    }
}

#[test]
#[ignore = "Explicit read-only question/reply identity check; prints counts only"]
fn live_question_reply_identity() {
    let mut client =
        Client::connect_activity(&crate::client::default_socket().unwrap(), false).unwrap();
    for id in client.loaded_ids().unwrap().into_iter().take(10) {
        let page = client.conversation(&id, None).unwrap();
        let mut questions = 0;
        let mut answers = 0;
        let mut matched = 0;
        for turn in page["data"].as_array().unwrap() {
            let mut snapshot = ActivitySnapshot::empty(false);
            snapshot
                .add_items(turn["items"].as_array().unwrap(), &mut HashSet::new())
                .unwrap();
            questions += snapshot.questions.len();
            answers += snapshot.answered.len();
            matched += snapshot.questions.len() - snapshot.pending_questions().count();
        }
        println!("thread={id} questions={questions} answer_ids={answers} matched={matched}");
    }
}
