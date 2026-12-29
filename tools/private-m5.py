"""Run a local test on a fresh, unswitched Win32 desktop. No physical input."""

import ctypes as c
from ctypes import wintypes as w
import ast
import hashlib
import importlib.util
import runpy
import os
from pathlib import Path
import subprocess as sp
import sys
import tempfile
import time
import uuid

u = c.WinDLL("user32", use_last_error=True)
kernel = c.WinDLL("kernel32", use_last_error=True)
u.CreateDesktopW.restype = w.HANDLE
u.GetThreadDesktop.restype = w.HANDLE
u.OpenInputDesktop.restype = w.HANDLE


def name(handle):
    buf = c.create_unicode_buffer(256)
    if not handle or not u.GetUserObjectInformationW(
        w.HANDLE(handle), 2, buf, c.sizeof(buf), None
    ):
        raise c.WinError(c.get_last_error())
    return buf.value


def private():
    desktop = name(u.GetThreadDesktop(kernel.GetCurrentThreadId()))
    active = u.OpenInputDesktop(0, False, 1)
    try:
        if desktop != os.environ["INV_M5_DESKTOP"] or name(active) == desktop:
            raise RuntimeError("Expected a private, non-input desktop")
    finally:
        if active:
            u.CloseDesktop(w.HANDLE(active))
    return True


class Startup(c.Structure):
    _fields_ = [
        ("cb", w.DWORD),
        ("reserved", w.LPWSTR),
        ("desktop", w.LPWSTR),
        ("title", w.LPWSTR),
        ("coords", w.DWORD * 8),
        ("show", w.WORD),
        ("padding", w.WORD),
        ("reserved2", w.LPVOID),
        ("input", w.HANDLE),
        ("output", w.HANDLE),
        ("error", w.HANDLE),
    ]


class Process(c.Structure):
    _fields_ = [
        ("process", w.HANDLE),
        ("thread", w.HANDLE),
        ("pid", w.DWORD),
        ("tid", w.DWORD),
    ]


def launch():
    desktop = "INV-Test-" + uuid.uuid4().hex
    h = u.CreateDesktopW(desktop, None, None, 0, 0x1FF, None)
    if not h:
        raise c.WinError(c.get_last_error())
    info = Startup()
    info.cb = c.sizeof(info)
    info.desktop = "WinSta0\\" + desktop
    child = Process()
    os.environ["INV_M5_DESKTOP"] = desktop
    args = [sys.executable, "-B", "-u", __file__, "--worker", *sys.argv[1:]]
    command = c.create_unicode_buffer(sp.list2cmdline(args))
    try:
        if not kernel.CreateProcessW(
            sys.executable,
            command,
            None,
            None,
            False,
            sp.CREATE_NO_WINDOW,
            None,
            None,
            c.byref(info),
            c.byref(child),
        ):
            raise c.WinError(c.get_last_error())
        kernel.CloseHandle(w.HANDLE(child.thread))
        if kernel.WaitForSingleObject(w.HANDLE(child.process), -1) != 0:
            raise c.WinError(c.get_last_error())
        code = w.DWORD()
        if not kernel.GetExitCodeProcess(w.HANDLE(child.process), c.byref(code)):
            raise c.WinError(c.get_last_error())
        return code.value
    finally:
        if child.process:
            kernel.CloseHandle(w.HANDLE(child.process))
        u.CloseDesktop(w.HANDLE(h))


def session():
    spec = importlib.util.spec_from_file_location(
        "session", Path(__file__).with_name("session-m5.py")
    )
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


def focus_state(s):
    return dict(
        active=s.gui.GetActiveWindow() == s.ed,
        focused=s.gui.GetFocus() == s.ed,
        foreground=s.gui.GetForegroundWindow() == s.ed,
    )


def editor(s):
    k = s.k
    s.ed = s.gui.CreateWindowEx(
        0,
        "EDIT",
        "",
        k.WS_OVERLAPPEDWINDOW
        | k.WS_VISIBLE
        | k.ES_MULTILINE
        | k.ES_AUTOVSCROLL
        | k.WS_VSCROLL,
        160,
        360,
        650,
        350,
        0,
        0,
        s.api.GetModuleHandle(None),
        None,
    )
    u.SetActiveWindow(s.ed)
    u.SetFocus(s.ed)
    s.gui.SendMessage(s.ed, k.EM_SETLIMITTEXT, 60000, 0)
    s.rest(0.1)
    events = []

    def listener(handle, msg, wp, lp):
        if msg == k.WM_KILLFOCUS or (
            msg == k.WM_ACTIVATE and wp & 0xFFFF == k.WA_INACTIVE
        ):
            events.append((round(s.now() - s.epoch, 3), msg))
        return s.gui.CallWindowProc(previous, handle, msg, wp, lp)

    previous = s.gui.SetWindowLong(s.ed, k.GWL_WNDPROC, listener)
    return events


def type_code(s, chunk):
    # Use the focused HWND on this thread only. No SendInput or global keys.
    for ch in chunk.replace("\n", "\r"):
        if (
            s.gui.GetFocus() != s.ed
            or s.gui.GetActiveWindow() != s.ed
            or s.pid(s.ed) != os.getpid()
        ):
            raise RuntimeError("Editor lost activation or focus")
        s.gui.SendMessage(s.ed, s.k.WM_CHAR, ord(ch), 1)


def access(exe, cycles, skin="Monochrome", *, cards=False):
    print("sha256", hashlib.sha256(exe.read_bytes()).hexdigest())
    result = sp.run(
        [
            "powershell.exe",
            "-NoProfile",
            "-File",
            str(Path(__file__).with_name("check-m4-uia.ps1")),
            "-Executable",
            str(exe),
            "-PrivateDesktop",
            "-Cycles",
            cycles,
            "-Skin",
            skin,
            *(["-Cards"] if cards else []),
        ],
        stdout=sp.PIPE,
        stderr=sp.STDOUT,
        text=True,
        creationflags=sp.CREATE_NO_WINDOW,
        timeout=160,
    )
    print(result.stdout, flush=True)
    if result.returncode:
        raise RuntimeError("UI Automation check failed")


def check_media(s, name, x, action):
    if (
        not s.player
        or s.player.poll() is not None
        or s.state() != name
        or s.selected() != "selected " + name
        or not s.check_buttons().get(action)
    ):
        s.log("media skipped", action=action)
        return False
    before = s.caret()
    s.click_local(x, 40)
    s.rest(0.25)
    s.log("media", action=action, unchanged=s.caret() == before, **focus_state(s))
    return True


def workload(s, root, losses):
    source = (s.tools / "benchmark-m5.py").read_text(encoding="utf-8")
    skin = root / "INVIsland/skins/Obsidian/skin.toml"
    original = skin.read_text(encoding="utf-8")
    if not s.panel(True) or not s.check_buttons().get("Start 5 minute focus timer"):
        raise RuntimeError("Five-minute start action unavailable")
    begin = s.now()
    s.click_local(282, 109 if s.size()[1] == round(144 * s.scale) else 38)
    if not s.wait(lambda: "Pause focus timer" in s.check_buttons(), 1):
        raise RuntimeError("Start did not advance to Pause")
    s.log("started", time=s.ui().get("time"), **focus_state(s))
    s.panel(False)
    active = focused = foreground = matching = 0
    skin_checks = []

    def snapshot(event):
        status = s.ui()
        playing, position = (
            s.sample_player() if s.player and s.player.poll() is None else (None, None)
        )
        s.log(
            event,
            elapsed=round(s.now() - begin, 3),
            time=status.get("time"),
            track=status.get("track"),
            playing=playing,
            position_ms=position,
            caret=s.caret(),
            **focus_state(s),
        )

    # One real second per insertion. Each WM_CHAR needs a live edit control
    # with focus. Never redirect a chunk or restore focus to pass an assertion.
    for i in range(300):
        s.rest(max(0, begin + i - s.now()))
        state = focus_state(s)
        active += state["active"]
        focused += state["focused"]
        foreground += state["foreground"]
        start, end = (len(source) * n // 300 for n in (i, i + 1))
        type_code(s, source[start:end])
        expected = end + source.count("\n", 0, end)
        matching += s.caret() == (expected, expected)
        if i % 15 == 0:
            snapshot("sample")
        if i == 20:
            s.panel(True)
            if check_media(s, "Desktop A", 288, "Pause media"):
                snapshot("paused")
                if not check_media(s, "Desktop A", 288, "Play media"):
                    s.command(s.player, "play")
        if i == 22:
            s.panel(False)
            snapshot("post-pause checkpoint")
        if i == 60:
            s.panel(True)
            if check_media(s, "Desktop A", 332, "Next track"):
                s.wait(lambda: s.state() == "Desktop B", 1)
            s.panel(False)
            snapshot("post-next checkpoint")
        if i in (100, 150, 200):
            text = original.replace("offset_x = 0", "offset_x = 36").replace(
                "#090A0C", "#182135"
            )
            if i == 150:
                text = original.replace("radius = 18", "radius = 50")
            if i == 200:
                text = original
            change = s.now()
            skin.write_text(text, encoding="utf-8")

            def offset():
                left, _, right, _ = s.gui.GetWindowRect(s.hw)
                return (left + right - s.screen) / 2

            if i == 150:
                s.rest(0.5)
            else:
                target = 0 if i == 200 else 36 * s.scale
                s.wait(lambda: abs(offset() - target) <= 1, 1)
            measured = offset()
            elapsed = round(1000 * (s.now() - change), 1)
            target = 0 if i == 200 else 36 * s.scale
            skin_checks.append(abs(measured - target) <= 1 and elapsed < 1000)
            s.log(
                "skin",
                step=i,
                offset_px=measured,
                elapsed_ms=elapsed,
                passed=skin_checks[-1],
                **focus_state(s),
            )
    actual = s.editor_text()
    exact = actual == source.replace("\n", "\r\n")
    parsed = True
    try:
        ast.parse(actual)
    except SyntaxError:
        parsed = False
    s.log(
        "code",
        length=len(actual),
        exact=exact,
        parsed=parsed,
        edits=300,
        caret_ok=matching,
        focused=focused,
        active=active,
        system_foreground=foreground,
        focus_losses=list(losses),
    )
    s.rest(max(0, begin + 299.6 - s.now()))
    complete = bool(s.wait(lambda: s.state() == "Focus complete", 5))
    snapshot("completion")
    if complete:
        s.rest(0.27)
        if s.check_buttons().get("Dismiss focus completion"):
            s.click_local(144, 22)
            s.rest(0.4)
    snapshot("done")
    # When no session remains, the idle clock also has an MM:SS-shaped label.
    compact = s.size() in [
        (round(x * s.scale), round(y * s.scale)) for x, y in [(96, 28), (216, 36)]
    ]
    if not (
        complete
        and exact
        and parsed
        and matching == active == focused == 300
        and not losses
        and all(skin_checks)
        and compact
        and s.state() != "Focus complete"
    ):
        raise RuntimeError("Focus workload checks failed")


def coding(exe, result):
    s = session()
    with (
        tempfile.TemporaryDirectory(dir=s.target, prefix="m5-five-") as directory,
        result.open("x", encoding="utf-8") as s.evidence,
    ):
        root = Path(directory)
        try:
            s.log(
                "run",
                sha256=hashlib.sha256(exe.read_bytes()).hexdigest(),
                started=time.strftime("%Y-%m-%dT%H:%M:%S%z"),
                private_desktop=private(),
            )
            s.app = sp.Popen(
                [exe, "--test-desktop", "--test-focus-5m"],
                cwd=exe.parent,
                env=dict(os.environ, LOCALAPPDATA=str(root)),
            )
            s.hw = s.wait(lambda: s.find("InvIsland", s.app))
            if not s.hw:
                raise RuntimeError("Private island not found")
            s.scale = s.u.GetDpiForWindow(s.hw) / 96
            s.screen = s.u.GetSystemMetrics(0)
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
                ]
            )
            s.ui()
            try:
                s.prepare_player()
            except (OSError, RuntimeError, s.queue.Empty) as exc:
                s.log("fixture unavailable", error=type(exc).__name__)
                if s.player and s.player.poll() is None:
                    s.player.terminate()
                    s.player.wait(timeout=3)
            losses = editor(s)
            s.log("editor", **focus_state(s))
            workload(s, root, losses)
        finally:
            s.cleanup()
            s.log(
                "exit",
                status=s.app.poll() if s.app else None,
                finished=time.strftime("%Y-%m-%dT%H:%M:%S%z"),
            )


if __name__ == "__main__":
    if sys.argv[1] == "--verify":
        private()
    elif sys.argv[1] == "--worker":
        log, mode, exe = sys.argv[2:5]
        with Path(log).open("x", encoding="utf-8", buffering=1) as out:
            sys.stdout = sys.stderr = out
            try:
                print("private desktop verified", private())
                sp.run([sys.executable, "-B", __file__, "--verify"], check=True)
                if mode in ("access", "cards"):
                    access(Path(exe).resolve(strict=True), *sys.argv[5:], cards=mode == "cards")
                elif mode == "editor":
                    s = session()
                    events = editor(s)
                    source = (s.tools / "benchmark-m5.py").read_text(encoding="utf-8")
                    type_code(s, source)
                    print(
                        focus_state(s),
                        s.caret(),
                        s.editor_text() == source.replace("\n", "\r\n"),
                        events,
                    )
                    s.gui.DestroyWindow(s.ed)
                elif mode == "focus":
                    coding(Path(exe).resolve(strict=True), Path(sys.argv[5]))
                elif mode == "liquid":
                    script = Path(__file__).with_name("check-liquid.ps1")
                    result = sp.run(
                        ["powershell.exe", "-NoProfile", "-File", str(script),
                         "-Executable", str(Path(exe).resolve(strict=True)), *sys.argv[5:]],
                        stdout=out, stderr=sp.STDOUT, creationflags=sp.CREATE_NO_WINDOW,
                    )
                    sys.exit(result.returncode)
                elif mode == "profile":
                    script = Path(__file__).with_name("profile-p2.py")
                    sys.argv = [str(script), exe, *sys.argv[5:]]
                    runpy.run_path(str(script), run_name="__main__")
                elif mode == "benchmark":
                    pilot = ["--pilot"] if sys.argv[6:] == ["--pilot"] else []
                    sys.argv = ["benchmark-m5.py", exe, sys.argv[5], "--private", *pilot]
                    runpy.run_path(
                        str(Path(__file__).with_name("benchmark-m5.py")),
                        run_name="__main__",
                    )
                else:
                    raise ValueError("Unknown test")
            except Exception:
                import traceback

                traceback.print_exc()
                sys.exit(1)
    else:
        sys.exit(launch())
