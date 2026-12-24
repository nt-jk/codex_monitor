//! A saved exec turn may be reported as interrupted while the process is alive.
//! Observe persisted items independently of the daemon's official status.
use super::*;

#[derive(Default, Debug, serde::Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Exec {
    pub started: Option<i64>,
    pub completed: Option<i64>,
    pub latest: Option<i64>,
    pub outcome: Option<&'static str>,
    pub message: Option<String>,
    pub command: Option<String>,
    pub result: Option<String>,
    pub output: Option<String>,
    pub recent: Vec<String>,
    pub partial: bool,
    #[serde(skip)]
    fingerprint: Option<(String, String, String)>,
    #[serde(skip)]
    observed: Option<i64>,
    #[serde(skip)]
    checked: DateTime<Utc>,
}

impl Exec {
    pub fn label(&self, now: i64) -> &'static str {
        if let Some(outcome) = self.outcome {
            return outcome;
        }
        match self
            .latest
            .max(self.observed)
            .map(|t| now.saturating_sub(t))
        {
            Some(0..=30) => "Working*",
            Some(31..=120) => "Recent",
            _ => "Unknown",
        }
    }
    pub fn elapsed(&self, now: i64) -> Option<i64> {
        let end = self.completed.unwrap_or(now);
        self.started
            .filter(|&s| s <= end)
            .map(|s| end.saturating_sub(s))
    }
    fn parse(turn: &Value, entries: &[Value]) -> Result<Self> {
        let id = turn["id"]
            .as_str()
            .filter(|s| !s.is_empty())
            .context("Missing turn ID")?;
        let mut x = Self {
            started: turn["startedAt"].as_i64(),
            completed: turn["completedAt"].as_i64(),
            checked: Utc::now(),
            ..Default::default()
        };
        if x.completed
            .is_some_and(|end| end > 0 && x.started.is_none_or(|s| end >= s))
        {
            x.outcome = match turn["status"].as_str() {
                Some("completed") => Some("Completed"),
                Some("failed") => Some("Failed"),
                _ => None,
            };
        } else {
            x.completed = None;
        }
        for entry in entries {
            ensure!(entry["turnId"] == id, "Wrong turn");
            let item = &entry["item"];
            let kind = item["type"].as_str().context("Missing item type")?;
            for key in ["completedAtMs", "startedAtMs"] {
                x.latest = x.latest.max(
                    entry[key]
                        .as_i64()
                        .or_else(|| item[key].as_i64())
                        .map(|ms| ms / 1000),
                );
            }
            if x.fingerprint.is_none()
                && let Some(key) = item["id"].as_str()
            {
                x.fingerprint = Some((
                    id.into(),
                    key.into(),
                    item["status"].as_str().unwrap_or("").into(),
                ));
            }
            match kind {
                "agentMessage" if x.message.is_none() => {
                    x.message = item["text"].as_str().map(short)
                }
                "commandExecution" if x.command.is_none() => {
                    x.command = item["command"].as_str().map(short);
                    x.result = item["status"].as_str().map(short);
                    if let Some(exit) = item["exitCode"].as_i64() {
                        x.result = Some(format!("Exit {exit}"));
                    }
                    x.output = item["aggregatedOutput"]
                        .as_str()
                        .filter(|s| !s.is_empty())
                        .map(short);
                }
                _ => {}
            }
            if x.recent.len() < 4
                && matches!(
                    kind,
                    "agentMessage"
                        | "fileChange"
                        | "commandExecution"
                        | "mcpToolCall"
                        | "userMessage"
                        | "toolCall"
                        | "contextCompaction"
                )
            {
                x.recent.push(kind.into());
            }
        }
        Ok(x)
    }
}

fn fetch_exec<S: Read + Write>(c: &mut Client<S>, id: &str, preview: bool) -> Result<Exec> {
    let page = c.activity_turn(id, false)?;
    let Some(turn) = newest(&page)? else {
        return Ok(Exec {
            checked: Utc::now(),
            ..Default::default()
        });
    };
    let key = turn["id"]
        .as_str()
        .filter(|s| !s.is_empty())
        .context("Missing turn ID")?;
    let mut page = if preview {
        let turn_only = Exec::parse(turn, &[])?;
        if turn_only.outcome.is_some() {
            return Ok(turn_only);
        }
        c.latest_item(id, key)?
    } else {
        c.activity_items(id, key, None)?
    };
    if preview {
        let data = page["data"].as_array_mut().context("Missing items")?;
        ensure!(data.len() <= 1, "Oversized preview");
        // Discard message, command and output before parsing or caching candidate status.
        for entry in data {
            if let Some(item) = entry["item"].as_object_mut() {
                item.retain(|k, _| {
                    matches!(
                        k.as_str(),
                        "type" | "id" | "status" | "startedAtMs" | "completedAtMs"
                    )
                });
            }
        }
    }
    let items = page["data"].as_array().context("Missing items")?;
    ensure!(items.len() <= 100, "Oversized item page");
    let check = c.activity_turn(id, false)?;
    let latest = newest(&check)?.context("Missing turn")?;
    ensure!(
        latest["id"] == key && latest["status"] == turn["status"],
        "Turn changed"
    );
    let mut observation = Exec::parse(latest, items)?;
    observation.partial = page["nextCursor"].is_string();
    Ok(observation)
}

pub(super) fn lane(path: PathBuf, preview: bool) -> Lane<Exec> {
    let (send, requests) = mpsc::channel::<String>();
    let (replies, recv) = mpsc::channel();
    std::thread::spawn(move || {
        let mut client = None;
        while let Ok(id) = requests.recv() {
            let result = (|| {
                if client.is_none() {
                    client = Some(Client::connect_activity(&path, false)?);
                }
                fetch_exec(client.as_mut().unwrap(), &id, preview)
            })();
            if result.is_err() {
                client = None;
            }
            if replies
                .send(Reply {
                    id,
                    result,
                    interval: 10,
                })
                .is_err()
            {
                break;
            }
        }
    });
    Lane {
        send,
        recv,
        busy: false,
        entries: BTreeMap::new(),
        started: Instant::now(),
    }
}

impl Monitor {
    pub(crate) fn exec(&self, id: &str) -> Option<&Exec> {
        let snapshot = self.exec.entries.get(id)?.result.as_ref().ok()?;
        ((Utc::now() - snapshot.checked).num_seconds() <= 30).then_some(snapshot)
    }
    pub(crate) fn exec_failed(&self, id: &str) -> bool {
        self.exec.entries.contains_key(id) && self.exec(id).is_none()
    }
    pub(crate) fn exec_status(&self, id: &str) -> Option<&Exec> {
        let preview = self
            .preview
            .entries
            .get(id)
            .and_then(|e| e.result.as_ref().ok());
        self.exec(id)
            .into_iter()
            .chain(preview)
            .max_by_key(|x| x.checked)
    }
    pub(crate) fn needs_preview(&self, id: &str, updated: Option<i64>, now: DateTime<Utc>) -> bool {
        if self
            .exec(id)
            .is_some_and(|x| (now - x.checked).num_seconds() < 10)
        {
            return false;
        }
        let Some(Ok(x)) = self.preview.entries.get(id).map(|e| &e.result) else {
            return true;
        };
        // Idle history needs no repeated item scans unless the state index changes.
        let since = (now - x.checked).num_seconds();
        updated.is_none_or(|at| {
            at >= x.checked.timestamp() || now.timestamp().saturating_sub(at) <= 120
        }) || since >= 300
    }
    pub(crate) fn preview_failed(&self, id: &str) -> bool {
        self.preview
            .entries
            .get(id)
            .is_some_and(|e| e.result.is_err())
    }
    pub(crate) fn poll_exec(
        &mut self,
        ids: &[String],
        requested: &[String],
        candidates: &[String],
    ) {
        let merge = |new: &mut Exec, old: &Exec| {
            new.observed = if old.fingerprint.is_some()
                && new.fingerprint.is_some()
                && old.fingerprint != new.fingerprint
            {
                Some(new.checked.timestamp())
            } else {
                old.observed
            };
        };
        self.exec.poll_with(ids, requested, merge);
        self.preview.poll_with(ids, candidates, merge);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    #[test]
    fn preview_reads_only_latest_item_and_discards_content() {
        use crate::client::tests::{mock, receive, reply};
        let (mut c, worker) = mock(|mut ws| {
            for stage in 0..3 {
                let req = receive(&mut ws);
                assert_eq!(req["params"]["limit"], 1);
                if stage == 1 {
                    assert_eq!(req["method"], "thread/items/list");
                    reply(
                        &mut ws,
                        req["id"].clone(),
                        json!({"data":[{"turnId":"t","completedAtMs":100000,"item":{"type":"commandExecution","id":"cmd","command":"secret","aggregatedOutput":"secret","exitCode":0,"status":"completed"}}]}),
                    );
                } else {
                    assert_eq!(req["method"], "thread/turns/list");
                    assert_eq!(req["params"]["itemsView"], "notLoaded");
                    reply(
                        &mut ws,
                        req["id"].clone(),
                        json!({"data":[{"id":"t","status":"interrupted","startedAt":90}]}),
                    );
                }
            }
        });
        let x = fetch_exec(&mut c, "a", true).unwrap();
        worker.join().unwrap();
        assert_eq!(x.label(109), "Working*");
        assert!(x.command.is_none() && x.output.is_none());
        assert_eq!(x.result.as_deref(), Some("completed"));
        assert!(!serde_json::to_string(&x).unwrap().contains("secret"));
    }
    #[test]
    fn closed_detail_expires_without_losing_candidate_status() {
        let mut m = Monitor::new(PathBuf::from("unused"));
        let now = Utc::now();
        let insert = |age| Entry {
            next: Instant::now(),
            result: Ok(Exec {
                checked: now - chrono::Duration::seconds(age),
                latest: Some(now.timestamp() - age),
                ..Default::default()
            }),
        };
        m.exec.entries.insert("id".into(), insert(15));
        assert!(m.needs_preview("id", None, now));
        m.preview.entries.insert("id".into(), insert(1));
        m.exec.entries.insert("id".into(), insert(35));
        assert!(m.exec("id").is_none());
        assert_eq!(
            m.exec_status("id").unwrap().label(now.timestamp()),
            "Working*"
        );
    }
    #[test]
    fn activity_is_independent_of_interrupted_status() {
        let turn = json!({"id":"t","status":"interrupted","startedAt":100,"completedAt":null});
        let items = json!([
            {"turnId":"t","completedAtMs":150000,"item":{"type":"commandExecution","id":"cmd","command":"echo hi","exitCode":0,"aggregatedOutput":"hi"}},
            {"turnId":"t","item":{"type":"agentMessage","id":"msg","text":"working"}},
            {"turnId":"t","item":{"type":"reasoning","text":"hidden"}}
        ]);
        let x = Exec::parse(&turn, items.as_array().unwrap()).unwrap();
        assert_eq!(x.label(160), "Working*");
        assert_eq!(x.label(200), "Recent");
        assert_eq!(x.label(271), "Unknown");
        assert_eq!(x.elapsed(160), Some(60));
        assert_eq!(x.command.as_deref(), Some("echo hi"));
        assert_eq!(x.message.as_deref(), Some("working"));
        assert_eq!(x.result.as_deref(), Some("Exit 0"));
        assert!(!serde_json::to_string(&x).unwrap().contains("hidden"));
        assert!(Exec::parse(&turn, &[json!({"turnId":"other"})]).is_err());
    }
    #[test]
    fn only_recorded_outcomes_with_valid_end_are_terminal() {
        for (status, end, want) in [
            ("completed", 200, "Completed"),
            ("failed", 200, "Failed"),
            ("interrupted", 200, "Unknown"),
            ("completed", 99, "Unknown"),
        ] {
            let x = Exec::parse(
                &json!({"id":"t","status":status,"startedAt":100,"completedAt":end}),
                &[],
            )
            .unwrap();
            assert_eq!(x.label(250), want);
        }
    }
    #[test]
    #[ignore = "Existing local daemon and at least one saved exec required"]
    fn live_exec_read_only() {
        let path = crate::client::default_socket().unwrap();
        let mut c = Client::connect(&path).unwrap();
        let (list, _) = c.exec_page(None).unwrap();
        let t = c.read_thread(&list.first().unwrap().id).unwrap();
        assert!(t.is_exec());
        let mut activity = Client::connect_activity(&path, false).unwrap();
        let x = fetch_exec(&mut activity, &t.id, false).unwrap();
        let u = crate::rollout::context(&t).unwrap();
        println!(
            "official={} observed={} command={} message={} context={} total={}",
            t.label(),
            x.label(Utc::now().timestamp()),
            x.command.is_some(),
            x.message.is_some(),
            u.as_ref()
                .is_some_and(|u| u.usage.context_remaining_percent().is_some()),
            u.is_some_and(|u| u.usage.total.is_some())
        );
    }
}
