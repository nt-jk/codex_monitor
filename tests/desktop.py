"""Opt-in native WebView regression test with an isolated dashboard and fake daemon."""
import contextlib
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
from threading import Thread
import time

if __name__ == "__main__" and sys.argv[1:] != ["--show-windows"]:
    sys.exit("This test opens two native windows. Run tests/desktop.py --show-windows to opt in.")

from dashboard import APP, ROOT, GROUP, STOP, Demo, mock_server


# Run inside a test copy of app.js, without production IPC, inspector or extra test routes.
# A history read signals that the first page succeeded. A detail query after reload signals
# that the new CSS, in-memory selection and authentication all survived the reload.
CHECK = r"""
async function desktopCheck() {
  const wait = async fn => {
    for (let i = 0; i < 200; i++) {
      if (await fn()) return;
      await new Promise(resolve => setTimeout(resolve, 50));
    }
    throw new Error("timeout");
  };
  await wait(() => online && state.connection === "ready");
  const rem = parseFloat(getComputedStyle(document.documentElement).fontSize);
  const bar = $('[data-id="forms"] .context progress');
  if (Math.abs(bar.getBoundingClientRect().height - .8 * rem) > .1) throw new Error("context height");
  if (!desktop || window.__codexMonitorKey || location.hash || location.search ||
      localStorage.length || sessionStorage.length || document.cookie) throw new Error("storage");
  if ((await fetch("/api/snapshot")).status !== 403) throw new Error("authentication");
  if (document.documentElement.scrollWidth > innerWidth || $("#mode").textContent.includes("탭"))
    throw new Error("layout");
  const press = key => document.body.dispatchEvent(new KeyboardEvent("keydown", {key, bubbles:true}));
  const modified = () => getComputedStyle(document.body).getPropertyValue("--test-version").trim();
  if (!state.selectedIds.length) {
    await wait(() => rows.some(row => row.status === "Completed"));
    if (state.scope !== "candidates" || rows.length !== 9 || modified()) throw new Error("initial");
    const filters = [...document.querySelectorAll("#statuses label")];
    if ($("#status-toggle").offsetWidth) $("#status-toggle").click();
    const order = "ALL Working Ready Input Completed Error Failed Inactive Recent Stale Unavailable Unknown Working*";
    if (filters.map(label => label.textContent).join(" ") !== order ||
        filters.some(label => !label.offsetWidth || !label.querySelector("input").checked) ||
        $("#statuses").scrollWidth > $("#statuses").clientWidth) throw new Error("status layout");
    filters[0].click();
    if (rows.length !== 9 || $("#status-warning").hidden || document.querySelector("#statuses input:checked"))
      throw new Error("missing status warning");
    if ($("#status-toggle").offsetWidth) $("#status-toggle").click();
    if (!$("#statuses").offsetWidth) throw new Error("closed without a status");
    filters[4].click();
    if (!$("#status-warning").hidden) throw new Error("stale status warning");
    if (rows.length !== 1 || rows[0].id !== "demo-exec") throw new Error("completed filter");
    filters[3].click();
    if (rows.length !== 2 || !rows.some(row => row.id === "forms")) throw new Error("input filter");
    if ($("#status-toggle").offsetWidth) $("#status-toggle").click();
    await select({threadIds:["forms"]});
    press("ㅍ");
    await wait(() => !view.editing && $("main.vertical.monitor") && rows.length === 1);
    if ($("#statuses").offsetWidth || !$("#status-toggle").textContent.includes("2/12"))
      throw new Error("collapsed status filter");
    $("#status-toggle").click();
    filters[3].click();
    if (rows.length || state.selectedIds[0] !== "forms") throw new Error("hidden selection");
    filters[0].click();
    if (rows.length !== 1 || rows[0].id !== "forms") throw new Error("restore selection");
    press("v");
    if ($("main.vertical")) throw new Error("vertical");
    press("ㅊ");
    await wait(() => $("#messages").textContent.includes("forms"));
    if ($("#messages img")) throw new Error("HTML");
    await wait(async () => (await (await fetch("/style.css")).text()).includes("--test-version"));
    location.reload();
  } else {
    if (modified() !== "2" || state.scope !== "selected" ||
        rows.length !== 1 || rows[0].id !== "forms") throw new Error("reload");
    press("Enter");
  }
}
desktopCheck().catch(() => { document.title = "Desktop test failed"; });
"""


def wait_for(process, check, message):
    deadline = time.monotonic() + 15
    while time.monotonic() < deadline:
        if process.poll() is not None:
            raise AssertionError(f"Desktop process exited early ({process.returncode})")
        if check():
            return
        time.sleep(0.05)
    raise AssertionError(message)


@contextlib.contextmanager
def desktop():
    demo = Demo()
    demo.show_exec = demo.completed = True
    with tempfile.TemporaryDirectory(dir=ROOT / "target", prefix="desktop-") as tmp:
        root = Path(tmp)
        socket = root / "test.sock"
        ui = root / "한글 UI"
        shutil.copytree(ROOT / "ui", ui)
        with (ui / "app.js").open("a", encoding="utf8") as out:
            out.write(CHECK)
        with mock_server(demo.handle, socket) as server:
            worker = Thread(target=server.serve_forever, daemon=True)
            worker.start()
            args = [APP, "app", "--socket", socket, "--ui", ui]
            with subprocess.Popen(args, cwd=root, creationflags=GROUP, env={**os.environ, "CODEX_HOME": tmp},
                                  stdout=subprocess.PIPE, stderr=subprocess.PIPE) as process:
                try:
                    wait_for(process, demo.reading.is_set, "WebView did not reach history")
                    with (ui / "style.css").open("a", encoding="utf8") as out:
                        out.write("\nbody { --test-version: 2; }\n")
                    wait_for(process, lambda: bool(demo.scans), "Reload did not reach detail")
                    assert set(demo.scans) == {"forms"}
                    yield process
                finally:
                    if process.poll() is None:
                        process.send_signal(STOP)
                    try:
                        stdout, stderr = process.communicate(timeout=5)
                    except subprocess.TimeoutExpired:
                        process.kill()
                        process.wait()
                        raise
                    server.shutdown()
                    worker.join(timeout=2)
                    assert not stdout and not re.search(rb"127\.0\.0\.1:|[a-f0-9]{32}", stderr)
                    assert not demo.unexpected
                    assert process.returncode == 0
                    assert not (root / "data").exists() and not (root / "logs").exists()


if __name__ == "__main__":
    with desktop() as first:
        with desktop() as second:
            assert first.poll() is None and second.poll() is None
        assert first.poll() is None
    print("Two native windows passed selection, history, reload, authentication and shutdown")
