// 인증 정보는 HTTP 경로와 브라우저 저장소에 쓰지 않는다.
const key = location.hash.slice(1);
const $ = (selector) => document.querySelector(selector);
const dialog = $("#history");
const t = (ko, en) => document.documentElement.lang === "ko" ? ko : en;
const time = new Intl.DateTimeFormat("en-GB", { timeZone: "Asia/Seoul", timeStyle: "medium" });
const clock = (value) => value ? time.format(new Date(value)) : "—";
const percent = (value) => value == null ? "—" : value + "%";
const icons = { Working: "●", Ready: "✓", "Needs input": "?", Error: "×", Inactive: "○", Unavailable: "!", Stale: "~" };
let state;
let editing = false;
let pageRequest;
let historyId;

async function request(path, options = {}) {
  const headers = { Authorization: "Bearer " + key };
  if (options.body) headers["Content-Type"] = "application/json";
  const response = await fetch("/api/" + path, { ...options, headers, credentials: "omit", redirect: "error" });
  if (!response.ok) throw new Error(String(response.status));
  return response;
}

function update(next) {
  if (state && next.revision <= state.revision) return;
  state = next;
  if (dialog.open && !state.sessions.some(s => s.id === historyId && s.historyAvailable)) {
    dialog.close();
  }
  document.documentElement.lang = state.language;
  render();
}

function render() {
  const selected = state.scope === "selected";
  const count = state.selectedIds.length;
  const connected = state.connection === "ready";
  $("#connection").dataset.level = state.connection;
  $("#connection").textContent = {
    ready: t("연결됨", "Connected"), loading: t("연결 중", "Connecting"),
    unavailable: t("데몬 연결 실패", "Daemon unavailable")
  }[state.connection];
  $("#heading").textContent = selected ? t("모니터링", "Monitoring") : t("세션 선택", "Select sessions");
  $("#quota").textContent = t("주간 잔여량  ", "Weekly remaining  ") + (state.quota.weekly.map(w =>
    w.label + " " + (w.remaining == null ? t("갱신 지연", "Stale") : percent(w.remaining))
  ).join(" · ") || { loading: "…", unavailable: t("조회 실패", "Unavailable"), missing: "—" }[state.quota.status]);
  $("#range").setAttribute("aria-label", t("조회 기간", "Date range"));
  const ranges = [t("전체 기간", "All dates"), t("오늘", "Today"), t("최근 7일", "Last 7 days"), t("최근 1개월", "Last month")];
  [...$("#range").options].forEach((el, i) => { el.text = ranges[i]; });
  $("#range").value = state.range;
  $("#range").disabled = selected || editing;
  $("#count").textContent = t("선택 " + count + "개", count + " selected") +
    (state.outsideFilter && !selected ? t(" · 기간 밖 ", " · Outside range ") + state.outsideFilter : "");
  $("#switch").textContent = selected ? t("선택 변경", "Edit selection") : t("모니터링", "Monitor");
  $("#switch").disabled = editing || !selected && !count;
  $("#refresh span").textContent = state.refreshing ? t("갱신 중", "Updating") : t("새로고침", "Refresh");
  $("#refresh").disabled = state.refreshing;
  $("#mode").textContent = t("읽기 전용 · 이 실행의 모든 탭에서 선택 공유", "Read only · Selection shared across tabs");
  $("#timestamp").textContent = t("최근 조회 ", "Last check ") + clock(state.updatedAt) + " KST";
  const columns = $("#columns").children;
  columns[0].textContent = t("세션", "Session");
  columns[1].textContent = t("상태", "Status");
  columns[3].textContent = t("확인 시각", "Checked");
  $("#empty").textContent = state.sessions.length ? "" : connected
    ? t("이 기간에 표시할 세션이 없습니다.", "No sessions in this date range.")
    : state.connection === "loading" ? t("세션을 불러오는 중…", "Loading sessions…")
    : t("실행 중인 Codex 데몬에 연결할 수 없습니다. 자동으로 다시 시도합니다.", "Cannot reach the Codex daemon. Retrying automatically.");
  // 불필요한 DOM 교체를 피해 자동 갱신 중에도 포커스와 스크롤을 유지한다.
  const rows = $("#rows");
  const existing = new Map([...rows.children].map(el => [el.dataset.id, el]));
  state.sessions.forEach((session, index) => {
    const row = existing.get(session.id) || $("#session").content.firstElementChild.cloneNode(true);
    row.dataset.id = session.id;
    existing.delete(session.id);
    const pick = row.querySelector("input");
    pick.checked = state.selectedIds.includes(session.id);
    pick.disabled = selected || editing || !session.selectable;
    const name = session.title || session.id;
    row.querySelector("b").textContent = name;
    row.querySelector("b").title = name;
    row.querySelector("small").textContent = [session.model, session.effort].filter(Boolean).join(" · ") || "—";
    const status = row.querySelector(".status");
    status.dataset.status = session.status;
    status.textContent = (icons[session.status] || "·") + " " + session.status;
    const progress = row.querySelector("progress");
    progress.hidden = session.contextRemaining == null;
    progress.value = session.contextRemaining ?? 0;
    progress.dataset.level = progress.value < 20 ? "low" : progress.value < 50 ? "medium" : "high";
    progress.setAttribute("aria-label", t("남은 Context", "Remaining context"));
    row.querySelector(".context span").textContent = percent(session.contextRemaining);
    row.querySelector("time").textContent = clock(session.checkedAt);
    const open = row.querySelector("button");
    open.textContent = t("대화", "Chat");
    open.disabled = !session.historyAvailable;
    open.onclick = () => openHistory(session.id, name);
    if (row !== rows.children[index]) rows.insertBefore(row, rows.children[index] || null);
  });
  existing.forEach(row => row.remove());
}

async function select(change) {
  if (editing) return;
  editing = true;
  $("#notice").textContent = "";
  const body = JSON.stringify({
    threadIds: state.selectedIds, range: state.range, scope: state.scope,
    selectionVersion: state.selectionVersion, ...change
  });
  render();
  try {
    update(await (await request("selection", { method: "PUT", body })).json());
  } catch (error) {
    $("#notice").textContent = error.message === "409"
      ? t("다른 탭에서 선택이 바뀌었습니다. 다시 선택하세요.", "Selection changed in another tab. Please try again.")
      : t("선택을 변경할 수 없습니다.", "Could not change selection.");
  } finally {
    editing = false;
    render();
  }
}

$("#rows").onchange = ({ target }) => {
  const id = target.closest("li").dataset.id;
  select({ threadIds: target.checked ? [...state.selectedIds, id] : state.selectedIds.filter(item => item !== id) });
};
$("#range").onchange = event => select({ range: event.target.value });
$("#switch").onclick = () => select({ scope: state.scope === "selected" ? "candidates" : "selected" });
$("#refresh").onclick = async () => {
  $("#notice").textContent = "";
  try {
    await request("refresh", { method: "POST" });
  } catch {
    $("#notice").textContent = t("갱신 요청 실패", "Refresh failed");
  }
};

function openHistory(id, name) {
  historyId = id;
  const seen = new Set();
  const older = $("#older");
  const messages = $("#messages");
  $("#title").textContent = name;
  $("#close").textContent = t("닫기", "Close");
  older.textContent = t("이전 대화", "Older messages");
  dialog.showModal();
  async function load(cursor) {
    pageRequest?.abort();
    const controller = pageRequest = new AbortController();
    const params = new URLSearchParams({ threadId: id });
    if (cursor) params.set("cursor", cursor);
    older.hidden = true;
    messages.textContent = t("불러오는 중…", "Loading…");
    try {
      const page = await (await request("history?" + params, { signal: controller.signal })).json();
      if (controller.signal.aborted) return;
      messages.textContent = page.messages.length ? "" : t("표시할 메시지가 없습니다.", "No messages to show.");
      for (const message of page.messages) {
        const sender = document.createElement("b");
        sender.textContent = message.role === "user" ? t("사용자", "You") : "Codex";
        const text = document.createElement("p");
        text.textContent = message.text + (message.truncated ? t("\n[일부 생략]", "\n[Truncated]") : "");
        messages.append(sender, text);
      }
      messages.scrollTop = messages.scrollHeight;
      if (page.nextCursor && !seen.has(page.nextCursor)) {
        seen.add(page.nextCursor);
        older.hidden = false;
        older.onclick = () => load(page.nextCursor);
      }
    } catch (error) {
      if (!controller.signal.aborted) messages.textContent = error.message === "501"
        ? t("대화 조회를 지원하지 않습니다.", "History is unsupported.")
        : t("대화를 읽을 수 없습니다.", "Could not read history.");
    }
  }
  load();
}

$("#close").onclick = () => dialog.close();
dialog.onclose = () => {
  pageRequest?.abort();
  historyId = null;
  $("#messages").replaceChildren();
  $("#older").onclick = null;
  $("#title").textContent = "";
};

// 서버가 보낸 한 줄 JSON 이벤트만 읽는다. 연결을 다시 열면 최신 전체 상태부터 온다.
async function connect() {
  while (true) {
    const controller = new AbortController();
    try {
      if (!/^[0-9a-f]{32}$/.test(key)) throw new Error("403");
      const response = await request("events", { signal: controller.signal });
      const reader = response.body.pipeThrough(new TextDecoderStream()).getReader();
      let buffer = "";
      while (true) {
        const { value, done } = await reader.read();
        if (done) break;
        buffer += value;
        const lines = buffer.split("\n");
        buffer = lines.pop();
        for (const line of lines) {
          if (!line.startsWith("data:")) continue;
          update(JSON.parse(line.slice(5)));
          $("#panel").hidden = false;
          $("#panel").inert = false;
          if ($("#connection").dataset.level === "offline") render();
        }
      }
    } catch (error) {
      if (error.message === "403") {
        $("#panel").hidden = true;
        dialog.close();
        $("#connection").dataset.level = "unavailable";
        $("#connection").textContent = t("접근 거부", "Access denied");
        $("#notice").textContent = "터미널에 표시된 전체 주소를 여세요. Open the full link printed in your terminal.";
        return;
      }
    } finally {
      controller.abort();
    }
    $("#panel").inert = true;
    $("#connection").dataset.level = "offline";
    $("#connection").textContent = t("다시 연결 중", "Reconnecting");
    await new Promise(resolve => setTimeout(resolve, 2000));
  }
}
connect();
