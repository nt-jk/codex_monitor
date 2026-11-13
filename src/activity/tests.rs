use super::*;
use crate::client::tests::{mock, receive, reply};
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
fn questions_are_uncertain_and_all_flags_survive_stale_or_failed_history() {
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
        assert_eq!(view.summaries.len(), 4);
        assert!(view.summaries[2].0.contains(if lang == Language::Kor {
            "처리 여부 미확인"
        } else {
            "resolution unknown"
        }));
        assert!(view.details.iter().any(|s| s.contains("어느 방향")));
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
            Ok(s) => println!(
                "thread={id} active={} questions={} partial={} legacy={legacy} ms={}",
                s.running,
                s.questions.len(),
                s.partial,
                start.elapsed().as_millis()
            ),
            Err(e) => println!("thread={id} activity_error={e}"),
        };
        match queue.activity_queue(&id).and_then(parse_queue) {
            Ok(q) => println!("queue_count={} partial={}", q.count, q.partial),
            Err(e) => println!("queue_error={e}"),
        };
    }
}
