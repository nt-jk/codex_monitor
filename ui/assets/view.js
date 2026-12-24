// 모든 서버 문자열은 텍스트 노드로만 표시한다.
export const $ = selector => document.querySelector(selector);
export const t = (ko, en) => document.documentElement.lang === "ko" ? ko : en;
export const el = (tag, text, cls) => {
  const node = document.createElement(tag);
  if (text != null) node.textContent = text;
  if (cls) node.className = cls;
  return node;
};
export function label(node, text) {
  node.title = text;
  node.setAttribute("aria-label", text);
}
const time = new Intl.DateTimeFormat("en-GB", { timeZone: "Asia/Seoul", timeStyle: "medium" });
export const clock = value => value ? time.format(new Date(value)) : "—";
const date = seconds => {
  const d = seconds == null ? NaN : new Date((seconds + 9 * 3600) * 1000);
  return Number.isFinite(+d) ? d.toISOString().slice(5, 16).replace("T", " ") : "—";
};
const symbols = { "Working*":"●", Recent:"◷", Completed:"✓", Failed:"×", Unknown:"?", Working: "●", Ready: "✓", "Needs input": "?", Error: "×", Inactive: "○", Unavailable: "!", Stale: "~" };
const ranges = () => [t("전체 기간", "All dates"), t("오늘", "Today"), t("최근 7일", "Last 7 days"), t("최근 1개월", "Last month")];

function status(node, value) {
  node.dataset.status = value;
  node.textContent = (symbols[value] || "·") + " " + value;
}

function meter(node, value, name) {
  const percent = el("span", value == null ? "—" : value + "%", "mono");
  node.dataset.level = value == null ? "missing" : value < 20 ? "low" : value < 50 ? "medium" : "high";
  const progress = el("progress");
  progress.max = 100;
  progress.value = value ?? 0;
  progress.hidden = value == null;
  progress.setAttribute("aria-label", name);
  node.replaceChildren(progress, percent);
}

function summary(sessions) {
  const totals = new Map([["Working", 0], ["Ready", 0], ["Needs input", 0]]);
  const inferred = sessions.filter(s => s.status === "Working*").length;
  const bucket = status => status === "Working*" ? "Working" : status;
  const extra = [...new Set(sessions.map(s => bucket(s.status)).filter(name => !totals.has(name)))];
  const other = extra.length === 1 ? extra[0] : t("기타", "Other");
  for (const {status} of sessions) {
    const key = totals.has(bucket(status)) ? bucket(status) : other;
    totals.set(key, (totals.get(key) || 0) + 1);
  }
  const total = sessions.length;
  $("#summary strong").textContent = total;
  $("#summary").setAttribute("aria-label", t("세션 수 ", "Session count ") + total);
  $("#stats").replaceChildren();
  $("#segments").replaceChildren();
  let offset = 0;
  for (const [name, count] of totals) {
    const item = el("div");
    item.dataset.status = name;
    const estimated = name === "Working" && inferred > 0;
    if (estimated) item.title = t("최근 활동 추정 " + inferred + "개 포함", "Includes " + inferred + " inferred from recent activity");
    item.append(el("span", estimated ? "Working*" : name), el("b", count));
    $("#stats").append(item);
    if (!count) continue;
    const arc = $("#summary circle").cloneNode();
    const length = count / total * 100;
    const gap = count === total ? 0 : Math.min(1.4, length / 3);
    arc.dataset.status = name;
    arc.setAttribute("stroke-dasharray", (length - gap) + " 100");
    arc.setAttribute("stroke-dashoffset", -offset);
    $("#segments").append(arc);
    offset += length;
  }
}

const loadStatus = value => ({
  loading: t("조회 중…", "Loading…"), stale: t("갱신 지연", "Stale"),
  unavailable: t("조회 불가", "Unavailable"), missing: t("미제공", "Not provided")
})[value];

function quota({weekly, status}) {
  const title = t("주간 잔여량", "Weekly remaining");
  const box = $("#quota");
  box.replaceChildren();
  if (!weekly.length) {
    box.append(el("div", title), el("span", loadStatus(status)));
  }
  for (const w of weekly) {
    const line = el("div", null, "quota-title");
    const name = el("b", title);
    if (w.label) name.append(el("small", w.label));
    line.append(name);
    if (w.resetsAt != null) line.append(el("time", t("초기화 ", "Resets ") + date(w.resetsAt)));
    const bar = el("div", null, "context");
    if (w.remaining == null) bar.textContent = loadStatus("stale");
    else meter(bar, w.remaining, title + " " + w.label);
    box.append(line, bar);
  }
}

export function header(state, { editing, grouped, vertical }, desktop, matching) {
  const selected = state.scope === "selected";
  const count = state.selectedIds.length;
  $("#connection").dataset.level = state.connection;
  $("#connection").textContent = {
    ready: t("연결됨", "Connected"), loading: t("연결 중", "Connecting"),
    unavailable: t("데몬 연결 실패", "Daemon unavailable")
  }[state.connection];
  $("#timestamp").textContent = t("최근 확인  ", "Last check  ") + clock(state.updatedAt) + " KST";
  $("#refresh").disabled = state.refreshing;
  label($("#refresh"), state.refreshing ? t("갱신 중", "Updating") : t("새로고침 (r)", "Refresh (r)"));
  label($("#shortcuts"), t("단축키 도움말 (?)", "Keyboard shortcuts (?)"));
  $("h1").textContent = selected ? t("세션 모니터링", "Session monitor") : t("세션 대시보드", "Session dashboard");
  $("#count").textContent = (selected ? t(count + "개 모니터링 중", count + " monitored") : t(count + "개 선택", count + " selected")) +
    (!selected && state.outsideFilter ? (state.source === "all" ? t(" · 기간 밖 ", " · Outside range ") : t(" · 필터 밖 ", " · Outside filters ")) + state.outsideFilter : "");
  $("#switch span").textContent = selected ? t("선택 변경", "Edit selection") : t("모니터링 시작", "Start monitoring");
  $("#switch use").setAttribute("href", "/assets/icons.svg#" + (selected ? "back" : "monitor"));
  $("#switch").disabled = editing || !selected && !count;
  $("#switch").title = $("#switch span").textContent + " (m)";
  summary(state.sessions);
  quota(state.quota);
  $("#heading").replaceChildren(t("세션 목록", "Sessions"), el("small", matching));
  $("#statuses").setAttribute("aria-label", t("표시 상태", "Status filter"));
  const options = ranges();
  [...$("#range").options].forEach((el, i) => { if (el.text !== options[i]) el.text = options[i]; });
  const source = $("#source");
  source.hidden = selected;
  source.disabled = selected || editing;
  source.value = state.source;
  source.options[0].text = t("전체 유형", "All sources");
  label(source, t("실행 유형 (s)", "Source (s)"));
  if (!selected && state.execError) $("#count").textContent += t(" · EXEC 조회 실패", " · EXEC unavailable");
  $("#range").value = state.range;
  $("#range").disabled = selected || editing;
  $(".picker").hidden = selected;
  label($("#range"), t("조회 기간 (f)", "Date range (f)"));
  $("#group span").textContent = t("그룹", "Group");
  $("#vertical span").textContent = t("세로 보기", "Vertical");
  for (const [id, active, key] of [["group", grouped, "g"], ["vertical", vertical, "v"]]) {
    const button = $("#" + id);
    button.setAttribute("aria-pressed", active);
    label(button, button.textContent + " (" + key + ")");
  }
  const columns = $("#columns").children;
  columns[0].textContent = t("세션", "Session");
  columns[1].textContent = t("상태", "Status");
  columns[4].textContent = t("확인 시각", "Checked");
  $("#mode").textContent = desktop
    ? t("읽기 전용 · 창별 독립 선택", "Read only · Selection per window")
    : t("읽기 전용 · 탭 간 선택 공유", "Read only · Selection shared across tabs");
  $("#hints").replaceChildren();
  for (const [key, action] of [
    ["↑ ↓", t("이동","Move")], [selected ? "m" : "Space", t("선택", "Select")],
    ["Enter", t("상세", "Details")], ["c", t("대화", "Chat")], ["?", t("도움말","Help")]
  ]) {
    const hint = el("span");
    hint.append(el("kbd", key), action);
    $("#hints").append(hint);
  }
  const empty = $("#empty");
  empty.hidden = matching > 0;
  empty.textContent = state.sessions.length ? t("선택한 상태에 해당하는 세션이 없습니다.", "No sessions match the selected statuses.")
    : state.connection === "ready"
    ? t("이 기간에 표시할 세션이 없습니다.", "No sessions in this date range.")
    : state.connection === "loading" ? t("세션을 불러오는 중…", "Loading sessions…")
    : t("Codex 데몬에 연결할 수 없습니다. 자동으로 다시 시도합니다.", "Cannot reach the Codex daemon. Retrying automatically.");
}

// 서버의 부모 우선 순서를 이용해 일치하는 행의 조상만 참고 행으로 남긴다.
export function visibleRows(state, grouped, collapsed, sessions) {
  if (!grouped) return sessions.map(s => ({ ...s, depth: 0 }));
  const byId = new Map(sessions.map(s => [s.id, s]));
  const children = new Set();
  for (let i = state.tree.length - 1; i >= 0; i--) {
    const node = state.tree[i];
    if (byId.has(node.id) || children.has(node.id)) children.add(node.parentId);
  }
  const titles = new Map(state.sessions.map(s => [s.id, s.title]));
  const depths = new Map();
  const rows = [];
  for (const node of state.tree) {
    if (!byId.has(node.id) && !children.has(node.id)) continue;
    if (node.parentId != null && (!depths.has(node.parentId) || collapsed.has(node.parentId))) continue;
    const depth = (depths.get(node.parentId) ?? -1) + 1;
    depths.set(node.id, depth);
    const session = byId.get(node.id) ?? {reference: true, title: node.title ?? titles.get(node.id)};
    rows.push({ ...node, ...session, depth, branch: children.has(node.id) });
  }
  return rows;
}

export function list(rows, state, view) {
  const root = $("#rows");
  const existing = new Map([...root.children].map(el => [el.dataset.id, el]));
  const selected = new Set(view.pendingIds ?? state.selectedIds);
  rows.forEach((s, index) => {
    const row = existing.get(s.id) || $("#session").content.firstElementChild.cloneNode(true);
    const find = selector => row.querySelector(selector);
    const name = s.title || s.id;
    existing.delete(s.id);
    row.dataset.id = s.id;
    row.dataset.depth = Math.min(4, s.depth);
    row.classList.toggle("reference", !!s.reference);
    row.classList.toggle("chosen", state.scope === "candidates" && selected.has(s.id) && !s.reference);
    row.classList.toggle("inspected", view.detail === s.id);
    const pick = find("input");
    pick.hidden = state.scope === "selected" || !!s.reference;
    pick.checked = !s.reference && selected.has(s.id);
    pick.disabled = pick.hidden || view.editing || !s.selectable;
    pick.setAttribute("aria-label", t("선택 ", "Select ") + name);
    const fold = find(".fold");
    fold.hidden = !s.branch;
    fold.setAttribute("aria-expanded", !view.collapsed.has(s.id));
    label(fold, (view.collapsed.has(s.id) ? t("펼치기 ", "Expand ") : t("접기 ", "Collapse ")) + name);
    const title = find(".title");
    title.tabIndex = view.focus === s.id ? 0 : -1;
    title.title = name;
    title.setAttribute("aria-expanded", s.reference ? !view.collapsed.has(s.id) : view.detail === s.id);
    find("b").textContent = name;
    if (!s.reference) {
      const type = s.exec ? "exec" : "cli";
      const icon = document.createElementNS("http://www.w3.org/2000/svg", "svg");
      const use = document.createElementNS(icon.namespaceURI, "use");
      use.setAttribute("href", "/assets/icons.svg#" + type);
      icon.setAttribute("class", type);
      icon.setAttribute("aria-label", type.toUpperCase());
      icon.append(use);
      find("b").prepend(icon);
      title.title = type.toUpperCase() + " · " + name;
    }
    find("small").textContent = s.reference ? t("참고 부모", "Reference parent") :
      t("시작 ", "Started ") + date(s.createdAt);
    if (!s.reference) {
      status(find(".status"), s.status);
      find(".settings span").textContent = s.model || "—";
      find(".settings small").textContent = s.effort || "—";
      find(".settings").title = [s.model, s.effort].filter(Boolean).join(" / ");
      meter(find(".context"), s.contextRemaining, t("남은 Context", "Remaining context"));
      find("time").textContent = clock(s.checkedAt);
      label(find(".conversation"), t("대화 ", "Chat ") + name);
      find(".conversation").disabled = !s.historyAvailable;
      label(find(".inspect"), t("상세 ", "Details ") + name);
      find(".inspect").setAttribute("aria-expanded", view.detail === s.id);
    }
    // 주기 갱신 중에도 같은 버튼과 행을 유지해 키보드 포커스를 보존한다.
    if (row !== root.children[index]) root.insertBefore(row, root.children[index] || null);
  });
  existing.forEach(row => row.remove());
}

function pair(dl, key, value) {
  dl.append(el("dt", key), el("dd", value ?? "—"));
}

export function detail(s) {
  $("#detail").hidden = !s;
  if (!s) return;
  $("#detail-title").textContent = t("세션 상세", "Session details");
  label($("#back"), t("상세 닫기 (Esc)", "Close details (Esc)"));
  status($("#detail .status"), s.status);
  $("#name").textContent = s.title || s.id;
  $("#thread-id").textContent = s.title ? s.id : "";
  $("#chat span").textContent = t("대화 보기", "View conversation");
  $("#chat").disabled = !s.historyAvailable;
  const meta = $("#meta");
  meta.replaceChildren();
  pair(meta, t("유형", "Source"), s.exec ? "EXEC" : "CLI");
  if (s.exec) pair(meta, t("데몬 상태", "Daemon status"), s.officialStatus);
  pair(meta, "Model", s.model);
  pair(meta, "Effort", s.effort);
  pair(meta, t("남은 Context", "Context left"), s.contextRemaining == null ? "—" : s.contextRemaining + "%");
  pair(meta, "Context", (s.contextUsed?.toLocaleString() ?? "—") + " / " + (s.contextSize?.toLocaleString() ?? "—"));
  pair(meta, t("누적 토큰", "Total tokens"), s.totalTokens?.toLocaleString());
  pair(meta, t("시작", "Started"), date(s.createdAt));
  pair(meta, t("최근 확인", "Checked"), clock(s.checkedAt) + " KST");
  $("#waits").replaceChildren();
  if (s.waits.includes("approval")) $("#waits").append(el("p", t("승인 대기 · CLI에서 확인", "Approval requested · check the CLI")));
  if (s.waits.includes("userInput")) $("#waits").append(el("p", t("사용자 입력 대기", "Waiting for user input"), "input-wait"));
}

const kinds = {
  agent: ["하위 작업 대기", "Waiting for agents"], command: ["명령 실행", "Running commands"],
  mcp: ["MCP 실행", "MCP calls"], tool: ["도구 실행", "Tool calls"], file: ["파일 작업", "File changes"],
  image: ["이미지 생성", "Image generation"], retry: ["재시도", "Retrying"], hook: ["동기 훅", "Synchronous hook"],
  review: ["승인 심사", "Approval review"], safety: ["안전 처리", "Safety buffering"],
  verification: ["외부 확인 요청", "Verification request"], goal: ["목표 상태 변경", "Goal update"],
  startup: ["MCP 준비", "MCP startup"], environment: ["환경 연결 끊김", "Environment disconnected"],
  plan: ["계획", "Plan"], contextCompaction: ["컨텍스트 압축", "Context compaction"], sleep: ["대기", "Sleep"]
};
const kindLabel = kind => kinds[kind] ? t(...kinds[kind]) : kind;

export function activity({activity: a, queue}, session) {
  const root = $("#activity");
  root.replaceChildren();
  if (session.exec) {
    root.append(el("h4", t("최근 작업", "Recent activity")));
    const x = a.exec;
    if (!x) { root.append(el("p", loadStatus(a.status))); return; }
    const facts = el("dl");
    root.append(facts);
    if (x.started) {
      const seconds = Math.max(0, (x.completed ?? Math.floor(Date.now()/1000)) - x.started);
      const duration = [Math.floor(seconds/3600), Math.floor(seconds/60)%60, seconds%60].map(n => String(n).padStart(2, "0")).join(":");
      pair(facts, x.completed ? t("턴 소요 시간", "Turn duration") : t("턴 시작 후", "Since turn start"), duration);
    }
    if (x.latest) pair(facts, t("최근 기록", "Last item"), date(x.latest));
    if (x.recent.length) pair(facts, t("작업", "Items"), x.recent.join(" · "));
    if (x.partial) root.append(el("small", t("최근 항목 100개 기준 · ", "Latest 100 items only · ")));
    if (!x.outcome) root.append(el("small", t("최근 기록만으로 프로세스 실행 여부를 확정할 수 없습니다.", "Recent items alone cannot confirm process liveness.")));
    for (const [name, text] of [[t("메시지","Message"),x.message],[t("명령","Command"),x.command],[t("결과","Result"),x.result],[t("출력","Output"),x.output]]) {
      if (text) root.append(el("h4", name), el("p", text, "exec-text"));
    }
    return;
  }
  if (a.questions?.length) {
    const waiting = session.waits.includes("userInput");
    root.append(el("h4", waiting ? t("질문 대기 중", "Waiting for answer")
      : t("질문 기록 · 답변 미확인", "Recorded questions · reply unverified")));
    for (const q of a.questions) {
      const block = el("div", null, "question");
      block.append(el("b", q.title));
      for (const option of q.options) block.append(el("p", "• " + option));
      root.append(block);
    }
  }
  const heading = el("h4", t("활동", "Activity"));
  if (a.checkedAt) heading.append(el("time", clock(a.checkedAt)));
  const facts = el("dl");
  root.append(heading, facts);
  if (a.status === "ready") {
    for (const [kind, count] of Object.entries(a.facts)) pair(facts, kindLabel(kind), count);
    for (const event of a.events) pair(facts, kindLabel(event.kind), clock(event.at));
    if (a.recent.length) pair(facts, t("최근 기록", "Recent records"), a.recent.map(kindLabel).join(", "));
    if (a.partial) root.append(el("p", t("일부만 조회했습니다.", "Partial scan.")));
    else if (!facts.children.length) root.append(el("p", t("확인된 활동이 없습니다.", "No activity observed.")));
  } else root.append(el("p", loadStatus(a.status)));
  const line = el("dl", null, "queue");
  pair(line, t("서버 전송 큐", "Server queue"), queue.status === "ready"
    ? queue.count + (queue.partial ? "+" : "") : loadStatus(queue.status));
  if (queue.checkedAt) line.title = clock(queue.checkedAt) + " KST";
  root.append(line, el("small", t("CLI 내부의 건너뛴 질문, 만료 여부와 로컬 큐는 확인할 수 없습니다.",
    "CLI-local skips, expiry and unsent local queues are unknown.")));
}
