"""Opt-in browser tests and a synthetic dashboard. See docs/TEST_PLAN.md."""
import contextlib
import json
import os
from pathlib import Path
import signal
import subprocess
import sys
import tempfile
from threading import Event, Thread
import time

from websockets.exceptions import ConnectionClosed
from websockets.sync.server import unix_serve


ROOT = Path(__file__).resolve().parents[1]
APP = ROOT / "target/release/codex-monitor"
GROUP = 0
STOP = signal.SIGINT
if os.name == "nt":
    APP = APP.with_suffix(".exe")
    GROUP = subprocess.CREATE_NEW_PROCESS_GROUP
    STOP = signal.CTRL_BREAK_EVENT


def mock_server(handler, path):
    if os.name != "nt":
        return unix_serve(handler, path=str(path))
    # Windows CPython lacks a sockaddr_un encoder. Bind through Winsock,
    # keeping the same AF_UNIX transport and peer validation as production.
    import ctypes
    import socket
    import struct

    encoded = str(path).encode("utf-8")
    if len(encoded) >= 108:
        raise ValueError("Use a shorter checkout path for AF_UNIX tests")
    address = struct.pack("H108s", 1, encoded)
    winsock = ctypes.WinDLL("ws2_32")
    winsock.accept.restype = ctypes.c_size_t

    class UnixListener(socket.socket):
        def accept(self):
            # CPython also cannot decode the peer address. Don't request it.
            fd = winsock.accept(ctypes.c_size_t(self.fileno()), None, None)
            if fd == ctypes.c_size_t(-1).value:
                raise ctypes.WinError(winsock.WSAGetLastError())
            return socket.socket(1, socket.SOCK_STREAM, fileno=fd), None

    listener = UnixListener(1, socket.SOCK_STREAM)
    try:
        if winsock.bind(ctypes.c_size_t(listener.fileno()), address, len(address)):
            raise ctypes.WinError(winsock.WSAGetLastError())
        listener.listen()
        return unix_serve(handler, sock=listener)
    except BaseException:
        listener.close()
        raise


# No captured session or account values.
SAMPLES = {
    "atlas": ("지도 검색 응답 속도 개선", "active", None, 78, "high"),
    "index": ("검색 인덱스 점검", "idle", "atlas", 92, "medium"),
    "forms": ("결제 폼 접근성 검토", "active", None, 43, "xhigh"),
    "cli": ("CLI 테스트 자동화", "idle", None, 67, "high"),
    "cache": ("캐시 정책과 만료 시간 조정", "active", "demo-parent", 14, "medium"),
    "import": ("데이터 가져오기 오류 분석", "systemError", None, 0, "low"),
    "guide": ("사용자 가이드 번역", "idle", None, None, "medium"),
}
HTML = "<img src=x onerror=alert(1)>"
QUESTION = "어떤 항목부터 살펴볼까요?"


class Demo:
    show_exec = False
    completed = False
    empty = offline = missing_quota = answered = unverified = False
    start = int(time.time())
    long_name = False

    def __init__(self):
        self.history = Event()
        self.history.set()
        self.reading = Event()
        self.unexpected = []
        self.scans = []

    def exec_thread(self):
        return {"id":"demo-exec","name":"Batch","createdAt": self.start, "source":"exec",
                "model":"test-model","reasoningEffort":"persistent","status":{"type":"notLoaded"}}

    def handle(self, ws):
        with contextlib.suppress(ConnectionClosed):
            for frame in ws:
                req = json.loads(frame)
                method = req["method"]
                if method == "initialized":
                    continue
                params = req.get("params", {})
                key = params.get("threadId")
                if method == "initialize":
                    result = {"userAgent": "codex/0.167.0"}
                elif method == "thread/list":
                    assert params["useStateDbOnly"] and params["sourceKinds"] == ["exec"]
                    result = {"data": [self.exec_thread()] if self.show_exec else []}
                elif method == "thread/loaded/list":
                    if self.offline:
                        ws.close()
                        return
                    result = {"data": [] if self.empty else list(SAMPLES)}
                elif method == "account/rateLimits/read":
                    bucket = {"usedPercent": 32, "windowDurationMins": 10080, "resetsAt": self.start + 108000}
                    result = {"rateLimits": {} if self.missing_quota else {"secondary": bucket}}
                elif method == "thread/read" and key == "demo-exec":
                    ws.send(json.dumps({"method":"thread/tokenUsage/updated","params":{
                        "threadId":key,"turnId":"demo","tokenUsage":{"modelContextWindow":112000,
                        "last":{"inputTokens":21800,"outputTokens":200,"totalTokens":22000},
                        "total":{"totalTokens":345678}}}}))
                    result = {"thread": self.exec_thread()}
                elif method == "thread/read":
                    if key == "demo-parent":
                        ws.send(json.dumps({"id": req["id"], "error": {"code": -1, "message": "missing"}}))
                        continue
                    name, status, parent, remaining, effort = SAMPLES[key]
                    if self.long_name and key == "atlas":
                        name = HTML + "아주긴세션이름" * 32
                    if remaining is not None:
                        used = 112000 - 1000 * remaining
                        ws.send(json.dumps({"method": "thread/tokenUsage/updated", "params": {
                            "threadId": key, "turnId": "demo", "tokenUsage": {
                                "modelContextWindow": 112000,
                                "last": {"inputTokens": used, "outputTokens": 0, "totalTokens": used}}}}))
                    flags = ["waitingOnUserInput"] if key == "forms" and not (self.answered or self.unverified) else []
                    age = 8 * 86400 if key == "guide" else list(SAMPLES).index(key) * 360
                    result = {"thread": {"id": key, "createdAt": self.start - age,
                              "status": {"type": status, "activeFlags": flags}, "name": name,
                              "parentThreadId": parent, "model": "gpt-5.4" if key in ("cli", "guide") else "gpt-5.5",
                              "reasoningEffort": effort}}
                elif key == "demo-exec" and method == "thread/turns/list" and params["limit"] == 1:
                    result = {"data":[{"id":"demo","status":"interrupted","startedAt":self.start}]}
                    if self.completed:
                        result["data"][0].update(status="completed", completedAt=int(time.time()))
                elif key == "demo-exec" and method == "thread/items/list":
                    result = {"data":[{"turnId":"demo","completedAtMs":int(time.time()*1000),
                        "item":{"type":"commandExecution","id":"cmd","command":"echo test","exitCode":0,"aggregatedOutput":HTML}},
                        {"turnId":"demo","item":{"type":"agentMessage","id":"note","text":"Processing"}}][:params["limit"]]}
                elif method == "thread/queue/list":
                    result = {"data": [{"id": "one"}] if key == "forms" else []}
                elif method == "thread/turns/list" and params["limit"] == 1:
                    self.scans.append(key)
                    result = {"data": [{"id": "demo", "status": "inProgress"}]}
                elif method == "thread/items/list":
                    items = [{"type": "commandExecution", "id": "cmd", "status": "inProgress"},
                             {"type": "plan", "id": "plan"}]
                    if key == "forms":
                        items.append({"type": "agentMessage", "id": "msg", "questions": [
                            {"title": QUESTION, "options": ["키보드 이동", "색상 대비"]}]})
                        if self.answered:
                            reply = '<send_user_message_question_reply>[{"questionItemId":"msg","answer":"demo"}]</send_user_message_question_reply>'
                            items.append({"type": "userMessage", "id": "answer", "content": [{"type": "text", "text": reply}]})
                    result = {"data": [{"turnId": "demo", "item": item} for item in items]}
                elif method == "thread/turns/list" and params["limit"] == 20:
                    self.reading.set()
                    self.history.wait(timeout=5)
                    text = "Earlier" if params["cursor"] else key + " " + HTML
                    result = {"data": [{"items": [
                        {"type": "userMessage", "content": [{"type": "text", "text": "샘플을 보여 주세요."}]},
                        {"type": "agentMessage", "text": text}]}], "nextCursor": None if params["cursor"] else "old"}
                else:
                    self.unexpected.append(method)
                    raise AssertionError(method)
                ws.send(json.dumps({"id": req["id"], "result": result}))


@contextlib.contextmanager
def serve(demo, external=True):
    base = ROOT / "target/portable-tests"
    base.mkdir(exist_ok=True)
    with tempfile.TemporaryDirectory(dir=base) as tmp:
        socket = Path(tmp) / "demo.sock"
        with mock_server(demo.handle, socket) as server:
            worker = Thread(target=server.serve_forever, daemon=True)
            worker.start()
            args = [APP, "web", "--socket", socket]
            if external:
                args.extend(["--ui", ROOT / "ui"])
            else:
                args.append("--lang=eng")
            with subprocess.Popen(args, cwd=tmp, stdout=subprocess.PIPE, text=True, creationflags=GROUP,
                                  env={**os.environ, "CODEX_HOME": tmp}) as process:
                try:
                    link = process.stdout.readline().strip()
                    assert link.startswith("http://127.0.0.1:")
                    yield link
                finally:
                    demo.history.set()
                    if process.poll() is None:
                        process.send_signal(STOP)
                    assert process.wait(timeout=5) == 0
                    assert not demo.unexpected
                    server.shutdown()
                    worker.join(timeout=2)


def exercise(browser, external):
    from playwright.sync_api import expect

    demo = Demo()
    demo.empty = demo.missing_quota = True
    with serve(demo, external=external) as link:
        ctx = browser.new_context(viewport={"width": 1320, "height": 900})
        errors, requests = [], []
        ctx.on("request", lambda request: requests.append(request.url))
        ctx.on("page", lambda p: p.on("pageerror", lambda error: errors.append(str(error))))
        page = ctx.new_page()
        page.set_default_timeout(6000)
        page.goto(link, wait_until="domcontentloaded")
        get = page.locator
        press = page.keyboard.press

        def korean(key, **options):
            page.dispatch_event("body", "keydown", {"key": key, "bubbles": True, **options})

        def refresh():
            get("#refresh").click()

        def fits():
            assert page.evaluate("document.documentElement.scrollWidth <= innerWidth")
            assert page.evaluate("Array.from(document.querySelectorAll('.grid, .toolbar, .overview')).every(e=>e.scrollWidth <= e.clientWidth+1)")

        expect(get("#connection")).to_have_attribute("data-level", "ready")
        expect(get("#empty")).to_be_visible()
        expect(get("#quota")).to_contain_text("미제공" if external else "Not provided")
        expect(get("#range")).to_have_value("all")
        expect(get("#switch")).to_be_disabled()
        demo.empty = demo.missing_quota = False
        refresh()
        expect(get("#rows li")).to_have_count(8)
        expect(get("#quota")).to_contain_text("68%")
        assert get("[data-id=forms] .context progress").evaluate(
            "bar => Math.abs(bar.getBoundingClientRect().height - .4 * parseFloat(getComputedStyle(document.documentElement).fontSize)) < .1")
        expect(get("[data-id=import] .context")).to_have_text("0%")
        expect(get("[data-id=guide] .context")).to_have_text("—")
        expect(get(".reference")).to_contain_text("demo-parent")
        assert not demo.scans
        press("ArrowLeft")
        expect(get("[data-id=index]")).to_have_count(0)
        press("ArrowRight")
        press("ArrowRight")
        press("Space")
        expect(get("[data-id=index] input")).to_be_checked()
        expect(get("#switch")).to_be_enabled()
        assert get("#statuses label").all_text_contents() == [
            "ALL", "Working", "Ready", "Input", "Completed", "Error", "Failed",
            "Inactive", "Recent", "Stale", "Unavailable", "Unknown", "Working*"]
        all_box = get("#statuses input").first
        toggle = get("#status-toggle")
        expect(toggle).to_be_hidden()
        expect(all_box).to_be_visible()
        all_box.uncheck()
        expect(get("#statuses input:checked")).to_have_count(0)
        expect(get("#rows li")).to_have_count(8)
        expect(get("#empty")).to_be_hidden()
        expect(toggle).to_contain_text("0/12")
        warning = get("#status-warning")
        expect(warning).to_be_visible()
        expect(warning).to_have_css("color", "rgb(255, 101, 101)")
        get("#switch").click()
        press("v")
        expect(get("main.monitor")).to_have_count(0)
        expect(all_box).to_be_focused()
        get("#statuses input[value=Ready]").check()
        expect(warning).to_be_hidden()
        get("#statuses input[value=Ready]").uncheck()
        expect(warning).to_be_visible()
        expect(get("#rows li")).to_have_count(8)
        get("#statuses input[value=Ready]").check()
        expect(get("[data-id=atlas].reference")).to_be_visible()
        expect(get("[data-id=index] input")).to_be_checked()
        get('#statuses input[value="Needs input"]').press("Space")
        expect(get("#rows li:not(.reference)")).to_have_count(4)
        expect(get("[data-id=forms]")).to_be_visible()
        all_box.click()
        expect(get("#rows li")).to_have_count(8)
        get("[data-id=index] .title").focus()
        press("ArrowLeft")
        expect(get("[data-id=atlas] .title")).to_be_focused()
        press("g")
        expect(get(".reference")).to_have_count(0)
        korean("ㅎ")
        korean("ㅎ", isComposing=True)
        korean("ㅎ", repeat=True)
        expect(get(".reference")).to_have_count(1)
        press("?")
        expect(get("#help")).to_be_visible()
        assert "ㅍ" not in get("#help").inner_text()
        korean("ㅂ")
        get("[data-id=guide] input").check()
        expect(get("#count")).to_contain_text("2")
        expect(get("#range")).to_be_enabled()
        korean("ㄹ")
        expect(get("#range")).to_have_value("today")
        expect(get("#range")).to_be_enabled()
        press("f")
        expect(get("#range")).to_have_value("7d")
        expect(get("#count")).to_contain_text("기간 밖 1" if external else "Outside range 1")
        expect(get("#switch")).to_be_enabled()
        korean("ㅍ")
        expect(get("main.monitor.vertical")).to_be_visible()
        expect(get("#switch")).to_be_enabled()
        assert get("#rows li").evaluate_all("rows=>rows.map(s=>s.dataset.id)") == ["index", "guide"]
        press("v")
        expect(get("main.vertical")).to_have_count(0)
        press("g")
        expect(get(".reference")).to_contain_text(SAMPLES["atlas"][0])
        press("m")
        expect(get("#range")).to_be_visible()
        get("#range").select_option("all")
        expect(get("#range")).to_have_value("all")
        get("[data-id=forms] .title").click()
        expect(get("#activity")).to_contain_text(QUESTION)
        expect(get(".queue dd")).to_have_text("1")
        assert set(demo.scans) == {"forms"}
        tab = ctx.new_page()
        tab.goto(link, wait_until="domcontentloaded")
        expect(tab.locator("#rows input:checked")).to_have_count(2)
        expect(tab.locator("#detail")).not_to_be_visible()
        tab.locator("[data-id=forms] .title").click()
        expect(tab.locator("#activity")).to_contain_text(QUESTION)
        assert len(demo.scans) == 2  # One shared scan including the final turn check
        demo.unverified = True
        refresh()
        expect(get("#activity")).to_contain_text("답변 미확인" if external else "reply unverified")
        demo.answered = True
        korean("ㄱ")
        expect(get("#activity")).not_to_contain_text(QUESTION)
        expect(get(".queue dd")).to_have_text("1")
        expect(tab.locator("#activity")).not_to_contain_text(QUESTION)
        tab.close()
        press("ArrowDown")
        expect(get("#thread-id")).to_have_text("cli")
        press("ArrowUp")
        expect(get("#thread-id")).to_have_text("forms")
        korean("ㅊ")
        expect(get("#messages")).to_contain_text(HTML)
        expect(get("#messages img")).to_have_count(0)
        press("n")
        expect(get("#messages")).to_contain_text("Earlier")
        korean("ㅔ")
        expect(get("#messages")).to_contain_text("forms")
        korean("ㅜ")
        expect(get("#messages")).to_contain_text("Earlier")
        press("p")
        expect(get("#messages")).to_contain_text("forms")
        press("Escape")
        expect(get("#detail")).to_be_visible()
        press("q")
        expect(get("#detail")).not_to_be_visible()
        demo.history.clear()
        demo.reading.clear()
        get("[data-id=atlas] .conversation").click()
        expect(get("#history")).to_be_visible()
        assert demo.reading.wait(timeout=2)
        get("#close").click()
        demo.history.set()
        get("[data-id=index] .conversation").click()
        expect(get("#messages")).to_contain_text("index")
        expect(get("#messages")).not_to_contain_text("atlas")
        korean("ㅂ")

        demo.long_name = True
        refresh()
        expect(get("[data-id=atlas] b")).to_contain_text(HTML)
        expect(get("#rows img")).to_have_count(0)
        for width in (1320, 1060, 860, 640, 375, 320):
            page.set_viewport_size({"width": width, "height": 840})
            fits()
            if width <= 1060:
                expect(all_box).to_be_hidden()
                expect(toggle).to_have_text("상태 전체" if external else "Status All")
                toggle.click()
                expect(all_box).to_be_visible()
                assert get("#statuses").evaluate("e => e.scrollWidth <= e.clientWidth")
                toggle.click()
        page.emulate_media(forced_colors="active")
        get("[data-id=atlas] .title").click()
        expect(get("#detail")).to_be_visible()
        expect(get("#list")).not_to_be_visible()
        fits()
        get("#chat").click()
        expect(get("#messages")).to_contain_text("atlas")
        fits()
        get("#close").click()
        get("#back").click()
        page.emulate_media(forced_colors="none")
        page.set_viewport_size({"width": 1280, "height": 920})
        page.evaluate('document.documentElement.style.fontSize = "200%"')
        fits()
        page.evaluate('document.documentElement.style.fontSize = ""')
        get("[data-id=atlas] .title").focus()
        press("Enter")
        expect(get("#detail")).to_be_visible()
        expect(get("#list")).to_be_visible()
        fits()
        demo.offline = True
        refresh()
        expect(get("#connection")).to_have_attribute("data-level", "unavailable")
        expect(get("[data-id=atlas] .status")).to_contain_text("Unavailable")
        expect(get("#chat")).to_be_disabled()
        demo.offline = False
        refresh()
        expect(get("#connection")).to_have_attribute("data-level", "ready")
        expect(get("#rows input:checked")).to_have_count(2)
        expect(get("#chat")).to_be_enabled()
        press("Escape")
        korean("ㅡ")
        expect(get("main.monitor")).to_be_visible()
        expect(get("#switch")).to_be_enabled()
        press("m")
        expect(get("#source")).to_be_visible()
        demo.show_exec = True
        refresh()
        expect(get("[data-id=demo-exec] svg.exec")).to_be_visible()
        expect(get("[data-id=atlas] svg.cli")).to_be_visible()
        press("s")
        expect(get("#source")).to_have_value("cli")
        expect(get("[data-id=demo-exec]")).to_have_count(0)
        korean("ㄴ")
        expect(get("#source")).to_have_value("exec")
        expect(get("#rows li")).to_have_count(1)
        expect(get("[data-id=demo-exec] .status")).to_contain_text("Working*")
        expect(get('#stats [data-status="Working"] b')).to_have_text("1")
        expect(get("[data-id=demo-exec] input")).not_to_be_checked()
        get("[data-id=demo-exec] input").click()
        expect(get("[data-id=demo-exec] input")).to_be_checked()
        get("[data-id=demo-exec] .title").click()
        expect(get("#activity")).to_contain_text("echo test")
        expect(get("#activity")).to_contain_text("Processing")
        expect(get("#activity")).to_contain_text(HTML)
        expect(get("#activity img")).to_have_count(0)
        expect(get("[data-id=demo-exec] .status")).to_contain_text("Working*")
        refresh()
        expect(get("#meta")).to_contain_text("345,678")
        expect(get("#meta")).to_contain_text("Inactive")
        expect(get("[data-id=demo-exec] .context")).to_contain_text("90%")
        press("v")
        expect(get("main.monitor.vertical")).to_be_visible()
        expect(get("#rows input:checked")).to_have_count(3)
        expect(get("[data-id=demo-exec] svg.exec")).to_be_visible()
        expect(all_box).to_be_hidden()
        toggle.press("Enter")
        all_box.uncheck()
        toggle.click()
        expect(all_box).to_be_visible()
        expect(warning).to_be_visible()
        press("m")
        expect(get("main.monitor.vertical")).to_be_visible()
        get("#statuses input[value=Completed]").check()
        expect(warning).to_be_hidden()
        toggle.click()
        expect(toggle).to_contain_text("1/12")
        expect(all_box).to_be_hidden()
        expect(get("#rows li")).to_have_count(0)
        demo.completed = True
        refresh()
        expect(get("[data-id=demo-exec] .status")).to_contain_text("Completed", timeout=15000)
        expect(get("#rows li")).to_have_count(1)
        toggle.click()
        all_box.click()
        expect(get("#rows input:checked")).to_have_count(3)
        assert page.evaluate("!localStorage.length && !sessionStorage.length && !document.cookie")
        assert all(url.startswith(link.split("#")[0]) for url in requests)
        assert not errors, errors
        ctx.close()
        print("Dashboard checks passed", "external (ko)" if external else "embedded (en)")


if __name__ == "__main__":
    if sys.argv[1:] == ["--demo"]:
        with serve(Demo()) as url:
            print(url, flush=True)
            with contextlib.suppress(KeyboardInterrupt):
                while True:
                    time.sleep(1)
    else:
        from playwright.sync_api import sync_playwright

        with sync_playwright() as playwright:
            chrome = playwright.chromium.launch(channel="chrome", headless=True, chromium_sandbox=True)
            exercise(chrome, True)
            exercise(chrome, False)
            chrome.close()
