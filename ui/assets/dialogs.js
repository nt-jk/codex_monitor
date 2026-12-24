import { $, el, label, t } from "./view.js";

const help = $("#help");
const dialog = $("#history");
const messages = $("#messages");
let threadId, controller;
let cursors, next;

export function showHelp() {
  if (help.open) return help.close();
  $("#help-title").textContent = t("키보드 단축키", "Keyboard shortcuts");
  label($("#dismiss"), t("닫기", "Close"));
  const list = $("#keys");
  list.replaceChildren();
  for (const [key, ko, en] of [
    ["↑ ↓", "세션 이동", "Move between sessions"],
    ["← →", "그룹 접기·펼치기 또는 부모·자식으로 이동", "Fold, expand or move to parent or child"],
    ["Space", "세션 선택·해제", "Toggle selection"],
    ["Enter", "세션 상세 열기·닫기", "Toggle details"],
    ["m", "모니터링·선택 전환", "Switch monitor / selection"],
    ["v", "세로 모니터링·목록 전환", "Vertical monitor / list"],
    ["g", "그룹 전환", "Toggle groups"],
    ["s", "유형 필터 · ❯ CLI / ⚙ EXEC · Working* 최근 활동 추정", "Source · ❯ CLI / ⚙ EXEC · Working* recent activity only"],
    ["f", "조회 기간 변경", "Cycle date range"],
    ["c", "최근 대화 열기", "Open conversation"],
    ["n p", "이전·다음 대화 페이지", "Older / newer messages"],
    ["r", "새로고침", "Refresh"],
    ["Esc q", "닫기·돌아가기", "Close or go back"],
    ["?", "단축키 도움말", "Keyboard shortcuts"]
  ]) {
    const keys = el("dd");
    for (const part of key.split(" ")) keys.append(el("kbd", part));
    list.append(el("dt", t(ko, en)), keys);
  }
  help.showModal();
}

async function load(request) {
  const current = controller = new AbortController();
  const params = new URLSearchParams({ threadId });
  if (cursors.length > 1) params.set("cursor", cursors.at(-1));
  next = null;
  $("#older").disabled = $("#newer").disabled = true;
  $("#page").textContent = t(cursors.length + "페이지", "Page " + cursors.length);
  messages.textContent = t("불러오는 중…", "Loading…");
  try {
    const page = await (await request("history?" + params, { signal: current.signal })).json();
    if (current.signal.aborted) return;
    messages.textContent = page.messages.length ? "" : t("표시할 메시지가 없습니다.", "No messages to show.");
    for (const m of page.messages) {
      const entry = el("article", null, m.role);
      entry.append(el("b", m.role === "user" ? t("사용자", "You") : "Codex"),
        el("p", m.text + (m.truncated ? t("\n[일부 생략]", "\n[Truncated]") : "")));
      messages.append(entry);
    }
    if (page.nextCursor && cursors.includes(page.nextCursor)) {
      messages.append(el("small", t("반복된 페이지를 건너뜁니다.", "Repeated page skipped.")));
    } else next = page.nextCursor;
    messages.scrollTop = messages.scrollHeight;
  } catch (error) {
    if (!current.signal.aborted) messages.textContent = error.message === "501"
      ? t("대화 조회를 지원하지 않습니다.", "History is unsupported.")
      : t("대화 조회 실패 · r로 다시 시도", "Could not read history · press r to retry");
  } finally {
    if (!current.signal.aborted) {
      controller = null;
      $("#older").disabled = !next;
      $("#newer").disabled = cursors.length < 2;
    }
  }
}

export function openHistory(s, request) {
  if (!s?.historyAvailable || dialog.open) return;
  threadId = s.id;
  cursors = [null];
  $("#title").textContent = s.title || s.id;
  label($("#close"), t("닫기", "Close"));
  $("#older").textContent = t("이전 대화", "Older");
  $("#newer").textContent = t("다음 대화", "Newer");
  $("#older").onclick = () => { cursors.push(next); load(request); };
  $("#newer").onclick = () => { cursors.pop(); load(request); };
  dialog.showModal();
  messages.focus();
  load(request);
}

function closeHistory() {
  controller?.abort();
  controller = cursors = threadId = next = null;
  messages.replaceChildren();
  $("#title").textContent = "";
  dialog.close();
}

export function checkHistory(sessions) {
  if (dialog.open && !sessions.some(s => s.id === threadId && s.historyAvailable)) closeHistory();
}

export function dialogKey(key, request) {
  const close = key === "Escape" || key === "q";
  if (key === "?") showHelp();
  else if (help.open && close) help.close();
  else if (!help.open && dialog.open) {
    if (close) closeHistory();
    else if (key === "n") $("#older").click();
    else if (key === "p") $("#newer").click();
    else if (key === "r" && !controller) load(request);
    else return false;
  } else return false;
  return true;
}

$("#close").onclick = closeHistory;
dialog.oncancel = event => { event.preventDefault(); closeHistory(); };
$("#dismiss").onclick = () => help.close();
$("#shortcuts").onclick = showHelp;
