"""Check automatic island restoration after foreground full-screen transitions.

Usage: python -B tools/recovery-m5.py PID HWND new-build-log.jsonl [--cycles 5]
Uses only windows owned by this process and the running verified island.
It never posts the island's foreground recheck message. Keep the input desktop idle.
"""

import argparse
import hashlib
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


def foreground():
    hwnd = gui.GetForegroundWindow()
    role = "other"
    if hwnd and hwnd == s.ed:
        role = "editor"
    elif hwnd and hwnd == s.hw:
        role = "island"
    elif hwnd and hwnd == s.fs:
        role = "fullscreen_fixture"
    return {
        "foreground_role": role,
        "foreground_hwnd": hwnd,
        "foreground_pid": s.pid(hwnd),
        "foreground_class": gui.GetClassName(hwnd) if hwnd else "",
    }


def editor_focus():
    return helpers["focus_state"](s)


def pointer_idle():
    return not any(s.api.GetAsyncKeyState(v) & 0x8000 for v in (1, 2, 4, 5, 6))


def quiet():
    idle_ms = (
        s.c.windll.kernel32.GetTickCount() - s.api.GetLastInputInfo()
    ) & 0xFFFFFFFF
    return idle_ms >= 4000 and pointer_idle()


def island_visible():
    return bool(gui.IsWindowVisible(s.hw))


def island_point():
    left, top, right, bottom = gui.GetWindowRect(s.hw)
    return (left + right) // 2, (top + bottom) // 2


def hit(point):
    owner = gui.WindowFromPoint(point)
    if owner == s.hw:
        return "island"
    if owner and s.fs and gui.GetAncestor(owner, 2) == s.fs:
        return "fullscreen_fixture"
    if owner and s.ed and gui.GetAncestor(owner, 2) == s.ed:
        return "editor"
    return "other"


def wait_for(test, seconds):
    start = s.now()
    while s.now() - start < seconds:
        if test():
            return True
        s.rest(0.02)
    return False


def snap(cycle, phase, **values):
    s.log("recovery", cycle=cycle, phase=phase, **values)


def set_fixture(x, y, width, height, show):
    if show and not gui.IsWindowVisible(s.fs):
        gui.ShowWindow(s.fs, s.k.SW_SHOWNOACTIVATE)
    gui.SetWindowPos(
        s.fs,
        0,
        x,
        y,
        width,
        height,
        s.k.SWP_NOZORDER | s.k.SWP_NOACTIVATE,
    )
    s.rest(0.05)


def full_screen_fixture(cycle):
    screen_w, screen_h = s.u.GetSystemMetrics(0), s.u.GetSystemMetrics(1)
    t = s.now()
    set_fixture(0, 0, screen_w, screen_h, True)
    activated = s.activate(s.fs)
    hidden = wait_for(lambda: not island_visible(), 2)
    elapsed = round((s.now() - t) * 1000, 1)
    snap(
        cycle,
        "fullscreen fixture",
        activated=activated,
        hidden=hidden,
        elapsed_ms=elapsed,
        island_hit=hit(island_point()),
        losses=len(s.events),
        **editor_focus(),
        **foreground(),
    )
    return activated and hidden


def editor_foreground(cycle, phase):
    t = s.now()
    activated = s.activate(s.ed)
    if activated and gui.GetFocus() != s.ed:
        s.u.SetFocus(s.ed)
    settled = wait_for(
        lambda: bool(gui.GetFocus() == s.ed and all(editor_focus().values())), 0.6
    )
    visible = wait_for(island_visible, 2.5)
    elapsed = round((s.now() - t) * 1000, 1)
    snap(
        cycle,
        phase,
        activated=activated,
        settled=settled,
        visible=visible,
        elapsed_ms=elapsed,
        island_hit=hit(island_point()),
        losses=len(s.events),
        **editor_focus(),
        **foreground(),
    )
    return activated, settled, visible


def run(args):
    global build, digest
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
    s.origin = gui.GetForegroundWindow()
    s.fs = 0
    results = []
    try:
        s.log(
            "ready",
            build=build,
            sha256=digest,
            scale=s.scale,
            local=time.strftime("%Y-%m-%dT%H:%M:%S%z"),
            visible=island_visible(),
        )
        if not wait_for(quiet, 45):
            raise RuntimeError("Desktop input continued")
        s.events = helpers["editor"](s)
        s.fs = gui.CreateWindowEx(
            0,
            "STATIC",
            "",
            s.k.WS_POPUP,
            0,
            0,
            s.u.GetSystemMetrics(0),
            s.u.GetSystemMetrics(1),
            0,
            0,
            s.api.GetModuleHandle(None),
            None,
        )
        if not s.fs:
            raise RuntimeError("Cannot create full-screen fixture")
        # Keep the scratch editor below the pill, away from screen centre.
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
        activated, settled, visible = editor_foreground(0, "initial editor")
        if not (activated and settled):
            raise RuntimeError("Scratch editor did not reach foreground")
        if not visible:
            raise RuntimeError("Island hidden with editor in front before testing")
        for cycle in range(1, args.cycles + 1):
            s.events.clear()
            if not full_screen_fixture(cycle):
                results.append(False)
                s.activate(s.ed)
                wait_for(island_visible, 2.5)
                continue
            after_losses = len(s.events)
            # Return to a windowed editor from foreground full screen.
            activated, settled, visible = editor_foreground(cycle, "foreground return")
            losses_during = len(s.events) - after_losses
            results.append(activated and settled and visible and losses_during == 0)
            # Re-enter full screen, then leave full-screen mode while the fixture
            # stays in the foreground.
            if not full_screen_fixture(cycle):
                results[-1] = False
                continue
            screen_w, screen_h = s.u.GetSystemMetrics(0), s.u.GetSystemMetrics(1)
            t = s.now()
            set_fixture(screen_w - 520, screen_h - 320, 480, 270, False)
            visible = wait_for(island_visible, 2.5)
            elapsed = round((s.now() - t) * 1000, 1)
            snap(
                cycle,
                "resize return",
                visible=visible,
                elapsed_ms=elapsed,
                island_hit=hit(island_point()),
                **editor_focus(),
                **foreground(),
            )
            if not (
                visible
                and foreground()["foreground_role"] == "fullscreen_fixture"
                and hit(island_point()) == "island"
            ):
                results[-1] = False
            # Leave the editor in front for the next round.
            s.activate(s.ed)
            if s.u.GetFocus() != s.ed:
                s.u.SetFocus(s.ed)
            if not wait_for(
                lambda: island_visible() and all(editor_focus().values()), 2.5
            ):
                results[-1] = False
            snap(
                cycle,
                "cycle result",
                passed=bool(results[-1]),
                **editor_focus(),
                **foreground(),
            )
        passed = len(results) == args.cycles and all(results)
        s.log("result", cycles=args.cycles, passed=passed, results=results)
        if not passed:
            raise RuntimeError("Automatic restoration failed")
    finally:
        if s.fs and gui.IsWindow(s.fs):
            gui.DestroyWindow(s.fs)
        if s.ed and gui.IsWindow(s.ed):
            if gui.GetForegroundWindow() == s.ed and gui.IsWindow(s.origin):
                s.activate(s.origin, click=False)
            gui.DestroyWindow(s.ed)
        s.log(
            "end",
            build=build,
            sha256=digest,
            local=time.strftime("%Y-%m-%dT%H:%M:%S%z"),
            island_running=s.app.is_running(),
        )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("pid", type=int)
    parser.add_argument("hwnd", type=int)
    parser.add_argument("output", type=Path)
    parser.add_argument("--cycles", type=int, default=5)
    arguments = parser.parse_args()
    if arguments.cycles < 1:
        raise SystemExit("At least one cycle required")
    with arguments.output.open("x", encoding="utf-8") as s.evidence:
        try:
            run(arguments)
        except RuntimeError as exc:
            s.log("stopped", reason=str(exc))
            raise
