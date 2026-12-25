"""Exercise a running --test-focus-5m verified build with a disposable foreground EDIT.

Usage: python -B tools/foreground-m5.py PID HWND new-build-log.jsonl [previous-build-log.jsonl] [--require-music]
Keep the input desktop idle. Only the owned EDIT receives WM_CHAR messages.
The island receives named timer actions only. No media commands are sent.
The output filename must identify the verified build. An interrupted trial may
be restarted with its previous JSONL as argument 4.
"""

import argparse
import ast
from contextlib import contextmanager
import hashlib
import json
import os
from pathlib import Path
import runpy
import time

import psutil


helpers = runpy.run_path(str(Path(__file__).with_name("private-m5.py")))
s = helpers["session"]()
gui = s.gui
hashes = {
    "rc2": "4220aebaa92c702ca6e2ab1bc4e5404c17a8c9151eb6fd061d2f0464db83eb51",
    "rc3": "14c78b0599955f471f9dba79fbf0c10f8a2fd805797ea71d3cc850bfe5a876f0",
}
build = None
digest = None


def build_path(path):
    return Path(path).name.lower().replace(".", "")


def local():
    return time.strftime("%Y-%m-%dT%H:%M:%S%z")


def focus():
    return helpers["focus_state"](s)


def foreground_window():
    hwnd = gui.GetForegroundWindow()
    return {
        "foreground_hwnd": hwnd,
        "foreground_pid": s.pid(hwnd),
        "foreground_class": gui.GetClassName(hwnd) if hwnd else "",
    }


def guard():
    if s.pid(s.ed) != os.getpid() or not all(focus().values()) or losses:
        s.log(
            "lost",
            island_foreground=gui.GetForegroundWindow() == s.hw,
            island_visible=bool(gui.IsWindowVisible(s.hw)),
            losses=list(losses),
            idle_ms=(s.c.windll.kernel32.GetTickCount() - s.api.GetLastInputInfo())
            & 0xFFFFFFFF,
            **focus(),
            **foreground_window(),
        )
        raise RuntimeError("Scratch editor lost foreground, activation or focus")
    if s.pid(s.hw) != s.app.pid or not s.app.is_running():
        raise RuntimeError(f"Verified {build} build is no longer present")


def probe(request="timer"):
    s.command(s.reader, request)
    row = s.reader.stdout.readline()
    if not row:
        raise RuntimeError("Control reader closed")
    return json.loads(row)


def snapshot(event):
    guard()
    combined = s.size() == (round(264 * s.scale), round(36 * s.scale))
    info = probe("combined" if combined else "timer")
    enabled = [b["name"] for b in info.get("buttons", []) if b["enabled"]]
    s.log(
        event,
        size=s.size(),
        time=info.get("time"),
        buttons=enabled,
        caret=s.caret(),
        **focus(),
    )
    return enabled


def expanded():
    return s.size()[0] == round(372 * s.scale)


def has_media(buttons):
    return any(name in ("Pause media", "Play media") for name in buttons)


def scaled(width, height):
    return (round(width * s.scale), round(height * s.scale))


def pointer_idle():
    return not any(s.api.GetAsyncKeyState(v) & 0x8000 for v in (1, 2, 4, 5, 6))


def away_from_expanded(point):
    screen_w = s.u.GetSystemMetrics(0)
    center = screen_w // 2
    half_w = round(186 * s.scale) + 12
    top_y = round(8 * s.scale)
    max_y = top_y + round(144 * s.scale) + 12
    return not (center - half_w <= point[0] <= center + half_w and point[1] <= max_y)


@contextmanager
def over_pill():
    guard()
    start = gui.GetCursorPos()
    if not away_from_expanded(start):
        raise RuntimeError("Pointer started inside top-centre expanded island zone")
    left, top, right, bottom = gui.GetWindowRect(s.hw)
    target = ((left + right) // 2, (top + bottom) // 2)
    if gui.WindowFromPoint(target) != s.hw or not pointer_idle():
        raise RuntimeError("Pointer unavailable or island obstructed")
    try:
        if not s.u.SetCursorPos(*target):
            raise RuntimeError("Cannot move pointer")
        yield
        if gui.GetCursorPos() != target:
            raise RuntimeError("Pointer moved during hover")
    finally:
        if gui.GetCursorPos() == target and pointer_idle():
            s.u.SetCursorPos(*start)


def short_visit():
    guard()
    start = s.now()
    with over_pill():
        s.rest(0.085)
        seen = expanded()
    duration = round((s.now() - start) * 1000, 1)
    seen = seen or bool(s.wait(expanded, 0.52))
    s.log("short hover", ms=duration, expanded=seen, **focus())
    guard()
    return duration < 250 and not seen


def sustained(start_timer=False, require_music=False):
    start = s.now()
    with over_pill():
        if not s.wait(expanded, 1.2):
            raise RuntimeError("Sustained hover did not expand")
        delay = round((s.now() - start) * 1000, 1)
        s.rest(0.16)
        buttons = snapshot("expanded")
        if require_music and (s.size() != scaled(372, 144) or not has_media(buttons)):
            raise RuntimeError("Expected expanded media and focus panel")
        if start_timer:
            if "Start 5 minute focus timer" not in buttons:
                raise RuntimeError("Five-minute start unavailable")
            guard()
            begin = s.now()
            if not probe("start5").get("invoked"):
                raise RuntimeError("Five-minute start not invoked")
            if not s.wait(lambda: "Pause focus timer" in s.check_buttons(), 1):
                raise RuntimeError("No running timer after start")
            started_buttons = snapshot("started")
            if require_music and not has_media(started_buttons):
                raise RuntimeError("Media controls disappeared after starting timer")
    leave = s.now()
    if not s.wait(lambda: not expanded(), 1.5):
        raise RuntimeError("Panel stayed expanded after leaving")
    s.log(
        "sustained hover",
        expand_ms=delay,
        collapse_ms=round((s.now() - leave) * 1000, 1),
        **focus(),
    )
    guard()
    if start_timer:
        return begin


def send(text):
    for ch in text.replace("\n", "\r"):
        guard()
        gui.SendMessage(s.ed, s.k.WM_CHAR, ord(ch), 1)


def coding(require_music=False):
    source = (s.tools / "benchmark-m5.py").read_text(encoding="utf-8")
    short = [short_visit()]
    begin = sustained(True, require_music=require_music)
    matched = 0
    music_samples = 0
    sample_count = 0
    for i in range(300):
        s.rest(max(0, begin + i - s.now()))
        guard()
        a, b = (len(source) * j // 300 for j in (i, i + 1))
        send(source[a:b])
        pos = b + source.count("\n", 0, b)
        if s.caret() != (pos, pos):
            raise RuntimeError("Unexpected selection in scratch editor")
        matched += 1
        if i % 15 == 0:
            buttons = snapshot("sample")
            sample_count += 1
            media_ok = has_media(buttons)
            if media_ok:
                music_samples += 1
            if require_music:
                if not media_ok:
                    raise RuntimeError("Expected active media control during countdown")
                if i >= 15 and s.size() != scaled(264, 36):
                    raise RuntimeError("Expected compact media + focus layout")
        if i == 60:
            short.append(short_visit())
        if i == 120:
            sustained(require_music=require_music)
    actual = s.editor_text()
    exact = actual == source.replace("\n", "\r\n")
    if not exact:
        raise RuntimeError("Scratch buffer mismatch")
    ast.parse(actual)
    s.log(
        "code",
        chars=len(actual),
        exact=exact,
        parsed=True,
        foreground_edits=matched,
        matching_carets=matched,
        music_samples=music_samples,
        sample_count=sample_count,
        losses=list(losses),
        **focus(),
    )
    s.rest(max(0, begin + 299.6 - s.now()))
    if not s.wait(lambda: "Dismiss focus completion" in s.check_buttons(), 5):
        raise RuntimeError("Completion not observed")
    s.log("completion", elapsed=round(s.now() - begin, 3), **focus())
    guard()
    if not probe("done").get("invoked"):
        raise RuntimeError("Dismissal unavailable")
    expected_compact = (
        [scaled(216, 36)] if require_music else [scaled(96, 28), scaled(216, 36)]
    )
    s.rest(0.25)
    s.wait(lambda: s.size() in expected_compact, 1.25)
    buttons = snapshot("done")
    compact = s.size() in expected_compact
    if not compact or "Dismiss focus completion" in buttons:
        raise RuntimeError("Unexpected view after Done")
    if require_music and not has_media(buttons):
        raise RuntimeError("Media controls did not return after Done")
    send("\n# Done\n")
    guard()
    if (
        s.editor_text() != actual + "\r\n# Done\r\n"
        or s.caret() != (len(actual) + 10,) * 2
    ):
        raise RuntimeError("Post-Done typing mismatch")
    s.log(
        "verified",
        post_done=True,
        require_music=require_music,
        music_samples=music_samples,
        sample_count=sample_count,
        short_hover=short,
        losses=list(losses),
        local=local(),
        **focus(),
    )
    if not all(short):
        raise RuntimeError("Short hover check failed")


def quiet():
    idle_ms = (
        s.c.windll.kernel32.GetTickCount() - s.api.GetLastInputInfo()
    ) & 0xFFFFFFFF
    return idle_ms >= 4000 and pointer_idle()


def clear_interrupted(path):
    rows = [
        json.loads(line) for line in Path(path).read_text(encoding="utf-8").splitlines()
    ]
    ready = rows[0]
    started = next((e for e in rows if e["event"] == "started"), None)
    if (
        not started
        or started["time"] != "05:00"
        or ready.get("sha256") != hashes[build]
        or ("build" in ready and ready["build"] != build)
        or build not in build_path(path)
        or rows[-1]["event"] != "stopped"
        or rows[-1]["reason"] != "Scratch editor lost foreground, activation or focus"
    ):
        raise RuntimeError(
            "No interrupted five-minute test for this build in supplied log"
        )
    epoch = time.mktime(time.strptime(ready["local"][:19], "%Y-%m-%dT%H:%M:%S"))
    if s.app.create_time() > epoch:
        raise RuntimeError("Not the same instance")
    with over_pill():
        if not s.wait(expanded, 1.2):
            raise RuntimeError("Cannot check interrupted test")
        s.rest(0.15)
        guard()
        state = probe()
        remain = state.get("time")
        if not remain or not any(
            b["enabled"] and b["name"] == "Pause focus timer" for b in state["buttons"]
        ):
            raise RuntimeError("No running test to restart")
        seconds = int(remain[:2]) * 60 + int(remain[-2:])
        expected = epoch + started["s"] + 300 - time.time()
        if not 0 < expected < 300 or abs(expected - seconds) > 2:
            raise RuntimeError("Different countdown, leaving it alone")
        guard()
        if not probe("cancel-test").get("invoked"):
            raise RuntimeError("Interrupted test still active")
        s.log("cleared interrupted trial", remaining=remain, **focus())
    s.rest(0.8)


def run(args):
    global losses, build, digest
    s.app = psutil.Process(args.pid)
    s.hw = args.hwnd
    exe = Path(s.app.exe())
    digest = hashlib.sha256(exe.read_bytes()).hexdigest()
    build = next((name for name, value in hashes.items() if value == digest), None)
    if (
        s.pid(s.hw) != s.app.pid
        or gui.GetClassName(s.hw) != "InvIsland"
        or build is None
    ):
        raise RuntimeError("Wrong verified build process or window")
    if build not in build_path(args.output):
        raise RuntimeError("Output filename must identify the verified build")
    s.scale = s.u.GetDpiForWindow(s.hw) / 96
    s.reader = s.pipe(
        [
            "powershell.exe",
            "-NoProfile",
            "-File",
            str(s.tools / "inspect-m5.ps1"),
            "-ProcessId",
            str(s.app.pid),
            "-Handle",
            str(s.hw),
            "-Live",
            "-FocusActions",
        ]
    )
    try:
        s.log(
            "ready",
            build=build,
            sha256=digest,
            scale=s.scale,
            local=local(),
            visible=bool(gui.IsWindowVisible(s.hw)),
            require_music=args.require_music,
        )
        if not s.wait(quiet, 45):
            raise RuntimeError("Desktop input continued")
        s.origin = gui.GetForegroundWindow()
        losses = helpers["editor"](s)
        # Keep the visible scratch editor below the pill, away from screen centre.
        x, y, _, bottom = s.api.GetMonitorInfo(s.api.MonitorFromPoint((0, 0)))["Work"]
        gui.SetWindowPos(
            s.ed,
            0,
            x + 16,
            max(y, bottom - 200),
            420,
            180,
            s.k.SWP_NOACTIVATE | s.k.SWP_NOZORDER,
        )
        if not s.owner_focus() and quiet():
            s.activate(s.ed)
        # A full-screen app can suppress the island until the editor is in
        # front. Wait for automatic recovery; never inject a foreground recheck.
        guard()
        if not s.wait(lambda: gui.IsWindowVisible(s.hw), 2):
            s.log("hidden during setup", **focus(), **foreground_window())
        if not s.wait(lambda: gui.IsWindowVisible(s.hw) and probe("read"), 3):
            raise RuntimeError("Island did not recover automatically")
        if args.previous is not None:
            clear_interrupted(args.previous)
        allowed = (
            [scaled(216, 36)]
            if args.require_music
            else [scaled(96, 28), scaled(216, 36)]
        )
        if s.size() not in allowed:
            s.log(
                "unavailable",
                size=s.size(),
                visible=bool(gui.IsWindowVisible(s.hw)),
                **focus(),
            )
            raise RuntimeError(
                "Expected the compact player"
                if args.require_music
                else "Expected the idle clock or compact player"
            )
        buttons = snapshot("editor")
        if args.require_music and not has_media(buttons):
            raise RuntimeError("Expected an active media control before starting")
        coding(require_music=args.require_music)
    finally:
        if s.ed and gui.IsWindow(s.ed) and s.pid(s.ed) == os.getpid():
            if s.owner_focus() and gui.IsWindow(s.origin):
                s.activate(s.origin, click=False)
            gui.DestroyWindow(s.ed)
        s.reader.stdin.close()
        s.reader.wait(timeout=5)
        s.log(
            "end",
            build=build,
            sha256=digest,
            local=local(),
            island_running=s.app.is_running(),
        )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pid", type=int)
    parser.add_argument("hwnd", type=int)
    parser.add_argument("output", type=Path)
    parser.add_argument("previous", nargs="?", type=Path)
    parser.add_argument("--require-music", action="store_true")
    arguments = parser.parse_args()
    losses = []
    with arguments.output.open("x", encoding="utf-8") as s.evidence:
        try:
            run(arguments)
        except RuntimeError as exc:
            s.log("stopped", reason=str(exc))
            raise
