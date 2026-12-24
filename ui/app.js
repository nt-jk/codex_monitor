import { $, t, el, header, visibleRows, list, detail, activity } from "./assets/view.js";
import { openHistory, checkHistory, dialogKey } from "./assets/dialogs.js";

// 독립 창은 문서 초기화 시 키를 받는다. 웹 모드는 기존 링크를 사용한다.
const desktop = typeof window.__codexMonitorKey === "string";
document.documentElement.classList.toggle("desktop", desktop);
const key = desktop ? window.__codexMonitorKey : location.hash.slice(1);
if (desktop) delete window.__codexMonitorKey;
const view = { editing: false, vertical: false, grouped: true, collapsed: new Set(), focus: null, detail: null };
let state, rows = [], online = false;
let detailId, detailRequest, detailTimer, detailVersion;
const current = () => rows.find(row => row.id === view.focus);
const focusedTitle = () => $('#rows .title[tabindex="0"]');
const notice = text => { $("#notice").textContent = text; };

const statuses = ["Working", "Ready", "Needs input", "Completed", "Error", "Failed",
  "Inactive", "Recent", "Stale", "Unavailable", "Unknown", "Working*"];
const hiddenStatuses = new Set();
const noStatusChecked = () => hiddenStatuses.size === statuses.length;
const statusToggle = $("#status-toggle");
statusToggle.onclick = () => {
  if (noStatusChecked()) return;
  statusToggle.ariaExpanded = statusToggle.ariaExpanded === "true" ? "false" : "true";
};
const boxes = ["ALL", ...statuses].map(name => {
  const box = el("input");
  box.type = "checkbox";
  box.autocomplete = "off";
  box.checked = true;
  box.value = name;
  const label = el("label");
  label.append(box, name === "Needs input" ? "Input" : name);
  $("#statuses").append(label);
  box.onchange = () => {
    for (const status of name === "ALL" ? statuses : [name]) {
      if (box.checked) hiddenStatuses.delete(status);
      else hiddenStatuses.add(status);
    }
    for (const item of boxes.slice(1)) item.checked = !hiddenStatuses.has(item.value);
    boxes[0].checked = hiddenStatuses.size === 0;
    boxes[0].indeterminate = hiddenStatuses.size > 0 && hiddenStatuses.size < statuses.length;
    const warning = $("#status-warning");
    warning.hidden = !noStatusChecked();
    if (!warning.hidden) {
      warning.textContent = t("상태를 하나 이상 체크하세요.", "Check at least one status.");
    }
    render();
  };
  return box;
});

async function request(path, options = {}) {
  const headers = { Authorization: "Bearer " + key };
  if (options.body) headers["Content-Type"] = "application/json";
  const response = await fetch("/api/" + path, { ...options, headers, credentials: "omit", redirect: "error" });
  if (!response.ok) throw new Error(String(response.status));
  return response;
}

function stopDetail() {
  clearTimeout(detailTimer);
  detailRequest?.abort();
  detailId = detailVersion = detailRequest = null;
  $("#activity").replaceChildren();
}

// 독립된 상세 조회는 열린 동안에만 유지한다. 닫히거나 다른 대상을 열면 이전 결과를 버린다.
async function pollDetail() {
  const id = detailId = view.detail;
  const controller = detailRequest = new AbortController();
  let delay = 2000;
  try {
    const query = new URLSearchParams({threadId: id});
    const data = await (await request("detail?" + query, { signal: controller.signal })).json();
    if (controller.signal.aborted || data.threadId !== id) return;
    const s = rows.find(s => s.id === id);
    const turn = data.activity.exec;
    const clockTick = turn?.started && !turn.completed ? Math.floor(Date.now() / 1000) : null;
    const version = JSON.stringify([s.waits, data, clockTick]);
    if (detailVersion !== version) {
      activity(data, s);
      detailVersion = version;
    }
    if ([data.activity.status, data.queue.status].includes("loading")) delay = 400;
  } catch {
    if (controller.signal.aborted) return;
    detailVersion = null;
    $("#activity").textContent = t("추가 정보 조회 실패 · 다시 시도 중", "Details unavailable · retrying");
  }
  detailTimer = setTimeout(pollDetail, delay);
}

function update(next) {
  if (!online || state && next.revision <= state.revision) return;
  if (state?.scope !== next.scope) {
    view.detail = null;
    view.grouped = next.scope === "candidates";
    view.vertical = next.scope === "selected" && !!view.startVertical;
    view.collapsed.clear();
  }
  state = next;
  checkHistory(state.sessions);
  document.documentElement.lang = state.language;
  render();
}

function render() {
  if (!online) return;
  const previous = rows.find(s => s.id === view.detail);
  const hadFocus = $("#rows").contains(document.activeElement) || $("#detail").contains(document.activeElement);
  const filtering = hiddenStatuses.size > 0 && !noStatusChecked();
  const matching = filtering ? state.sessions.filter(s => !hiddenStatuses.has(s.status)) : state.sessions;
  rows = visibleRows(state, view.grouped, view.collapsed, matching);
  const parents = new Map(state.tree.map(n => [n.id, n.parentId]));
  const visible = new Set(rows.map(s => s.id));
  while (view.focus != null && !visible.has(view.focus)) view.focus = parents.get(view.focus);
  view.focus ??= rows[0]?.id;
  const inspected = rows.find(s => s.id === view.detail && !s.reference);
  if (!inspected) view.detail = null;
  $("main").hidden = false;
  $("main").classList.toggle("vertical", view.vertical);
  $("main").classList.toggle("monitor", state.scope === "selected");
  $("#workspace").classList.toggle("split", !!inspected);
  header(state, view, desktop, matching.length);
  statusToggle.classList.toggle("filtered", filtering);
  const count = hiddenStatuses.size ? `${statuses.length - hiddenStatuses.size}/${statuses.length}` : t("전체", "All");
  $("#status-toggle span").textContent = t("상태 ", "Status ") + count;
  list(rows, state, view);
  detail(inspected);
  if (!inspected?.historyAvailable || detailId !== inspected.id ||
      previous?.status !== inspected.status || String(previous?.waits) !== String(inspected.waits)) {
    stopDetail();
  }
  if (inspected && !detailRequest) {
    $("#activity").textContent = inspected.historyAvailable
      ? t("추가 정보 조회 중…", "Loading details…") : t("추가 정보 조회 불가", "Details unavailable");
    if (inspected.historyAvailable) pollDetail();
  }
  if (hadFocus && document.activeElement === document.body) focusedTitle()?.focus({preventScroll: true});
}

async function select(change) {
  if (view.editing || !online) return;
  view.editing = true;
  view.pendingIds = change.threadIds;
  notice("");
  const body = JSON.stringify({
    threadIds: state.selectedIds, source: state.source, range: state.range, scope: state.scope,
    selectionVersion: state.selectionVersion, ...change
  });
  render();
  try {
    update(await (await request("selection", { method: "PUT", body })).json());
  } catch (error) {
    notice(error.message === "409"
      ? t("선택이 바뀌었습니다. 다시 선택하세요.", "Selection changed. Please try again.")
      : t("선택을 변경할 수 없습니다.", "Could not change selection."));
  } finally {
    view.editing = false;
    view.pendingIds = null;
    render();
  }
}

function toggle(s) {
  if (state.scope === "selected" || !s?.selectable) return;
  const ids = state.selectedIds;
  select({threadIds: ids.includes(s.id) ? ids.filter(id => id !== s.id) : [...ids, s.id]});
}

function switchMode(vertical) {
  if (view.editing) return;
  if (noStatusChecked()) {
    boxes[0].focus();
    return;
  }
  if (state.scope === "candidates") {
    if (!state.selectedIds.length) return notice(t("먼저 세션을 선택하세요.", "Select a session first."));
    view.startVertical = vertical;
    select({scope: "selected"}).finally(() => { view.startVertical = false; });
  } else if (vertical) {
    view.vertical = !view.vertical;
    render();
  } else select({scope: "candidates"});
}

function fold(s) {
  if (!s?.branch) return;
  if (view.collapsed.has(s.id)) view.collapsed.delete(s.id);
  else view.collapsed.add(s.id);
  render();
}

function inspect(s) {
  if (!s) return;
  if (s.reference) return fold(s);
  const opening = view.detail !== s.id;
  view.detail = opening ? s.id : null;
  render();
  if (!opening) focusedTitle()?.focus();
  else if ($("#list").offsetWidth === 0) {
    $("#back").focus({preventScroll: true});
    $("#detail").scrollIntoView({block: "start"});
  }
}

function moveTo(s) {
  if (!s) return;
  view.focus = s.id;
  if (view.detail) view.detail = s.reference ? null : s.id;
  render();
  if ($("#list").offsetWidth) focusedTitle()?.focus();
}

$("#rows").onfocusin = event => {
  const row = event.target.closest("li");
  if (row && view.focus !== row.dataset.id) {
    if (focusedTitle()) focusedTitle().tabIndex = -1;
    view.focus = row.dataset.id;
    row.querySelector(".title").tabIndex = 0;
  }
};
$("#rows").onclick = event => {
  const row = event.target.closest("li");
  if (!row) return;
  view.focus = row.dataset.id;
  const s = current();
  if (event.target.closest("input")) toggle(s);
  else if (event.target.closest(".fold")) fold(s);
  else if (event.target.closest(".conversation")) openHistory(s, request);
  else inspect(s);
};
$("#source").onchange = event => select({ source: event.target.value });
$("#range").onchange = event => select({ range: event.target.value });
$("#switch").onclick = () => switchMode(false);
$("#vertical").onclick = () => switchMode(true);
$("#group").onclick = () => { view.grouped = !view.grouped; render(); };
$("#back").onclick = () => { view.detail = null; render(); focusedTitle()?.focus(); };
$("#chat").onclick = () => openHistory(rows.find(s => s.id === view.detail), request);
$("#refresh").onclick = async () => {
  notice("");
  try {
    await request("refresh", {method: "POST"});
    if (detailRequest) {
      stopDetail();
      render();
    }
  } catch { notice(t("갱신 요청 실패", "Refresh failed")); }
};

// 브라우저의 조합키는 유지한다. 독립 창에서는 화면을 다시 불러올 수 있다.
const dubeolsik = { "ㄴ":"s", "ㅂ":"q", "ㄱ":"r", "ㄹ":"f", "ㅎ":"g", "ㅊ":"c", "ㅍ":"v", "ㅡ":"m", "ㅜ":"n", "ㅔ":"p" };
document.addEventListener("keydown", event => {
  if (event.isComposing || event.altKey || event.defaultPrevented) return;
  const raw = event.key === "Process" && /^Key[A-Z]$/.test(event.code) ? event.code.slice(3).toLowerCase() : event.key;
  const key = dubeolsik[raw] || raw;
  if (event.ctrlKey || event.metaKey) {
    if (desktop && key === "r" && !event.shiftKey && !event.repeat) {
      event.preventDefault();
      location.reload();
    }
    return;
  }
  if (event.repeat && !key.startsWith("Arrow")) return;
  if (dialogKey(key, request)) { event.preventDefault(); return; }
  if (!online || !state || $("dialog[open]") || event.target.matches("textarea, [contenteditable]")) return;
  if (event.target.matches("select") && (key.startsWith("Arrow") || ["Escape", "Enter", " "].includes(key))) return;
  const s = current();
  switch (key) {
    case "r": $("#refresh").click(); break;
    case "g": $("#group").click(); break;
    case "v": switchMode(true); break;
    case "m": switchMode(false); break;
    case "c": openHistory(view.detail ? rows.find(row => row.id === view.detail) : s, request); break;
    case "s": {
      const picker = $("#source");
      if (!picker.disabled) select({source: picker.options[(picker.selectedIndex + 1) % picker.length].value});
      break;
    }
    case "f": {
      const picker = $("#range");
      if (!picker.disabled) select({range: picker.options[(picker.selectedIndex + 1) % picker.length].value});
      break;
    }
    case "q": case "Escape":
      if (view.detail) $("#back").click();
      else if (state.scope === "selected") switchMode(false);
      else notice("");
      break;
    case "ArrowUp": case "ArrowDown":
      moveTo(rows[rows.indexOf(s) + (key === "ArrowDown" ? 1 : -1)]);
      break;
    case "ArrowRight": case "ArrowLeft":
      if (!s || !view.grouped) return;
      if (s.branch && view.collapsed.has(s.id) === (key === "ArrowRight")) fold(s);
      else moveTo(rows.find(row => key === "ArrowRight" ? row.parentId === s.id : row.id === s.parentId));
      break;
    case "Enter":
      if (event.target.closest("button")) return;
      inspect(s);
      break;
    case " ":
      if (event.target.closest("input, button:not(.title)")) return;
      toggle(s);
      break;
    default: return;
  }
  event.preventDefault();
});

// 연결을 다시 열면 최신 전체 상태부터 온다. 이전 화면의 상세나 대화는 재사용하지 않는다.
async function connect() {
  while (true) {
    const controller = new AbortController();
    try {
      if (!/^[0-9a-f]{32}$/.test(key)) throw new Error("403");
      const response = await request("events", { signal: controller.signal });
      const reader = response.body.pipeThrough(new TextDecoderStream()).getReader();
      let buffer = "";
      while (true) {
        const {value, done} = await reader.read();
        if (done) break;
        buffer += value;
        const lines = buffer.split("\n");
        buffer = lines.pop();
        for (const line of lines) {
          if (!line.startsWith("data:")) continue;
          const next = JSON.parse(line.slice(5));
          if (!online) {
            online = true;
            $("main").inert = false;
            if (next.revision === state?.revision) render();
          }
          update(next);
        }
      }
    } catch (error) {
      if (error.message === "403") {
        $("main").hidden = true;
        $("#connection").dataset.level = "unavailable";
        $("#connection").textContent = t("접근 거부", "Access denied");
        notice(desktop ? t("창을 닫고 앱을 다시 실행하세요.", "Close the window and restart the app.")
          : "터미널에 표시된 전체 주소를 여세요. Open the full link printed in your terminal.");
        return;
      }
    } finally {
      controller.abort();
      online = false;
      stopDetail();
      checkHistory([]);
      $("main").inert = true;
      $("#refresh").disabled = true;
    }
    $("#connection").dataset.level = "offline";
    $("#connection").textContent = t("다시 연결 중", "Reconnecting");
    await new Promise(resolve => setTimeout(resolve, 2000));
  }
}
// 최소화 동안 WebView 타이머가 멈춰도 Rust 모니터는 계속 동작한다.
// 복귀할 때 서버가 가진 최신 상태를 읽고 먼저 도착한 더 새 SSE 응답은 유지한다.
if (desktop) document.addEventListener("visibilitychange", async () => {
  if (document.hidden || !online) return;
  try {
    update(await (await request("snapshot")).json());
  } catch { /* 연결 오류 및 복구는 기존 SSE 루프가 처리한다. */ }
});
connect();
