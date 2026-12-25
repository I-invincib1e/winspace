"""Observe only a verified island's controls, geometry and coarse foreground state during a user-run check.

Usage: python -B tools/live-m5.py PID HWND new-log.jsonl [max-seconds] [preset-minutes]
"""

import ctypes as c
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import time

import psutil
import win32gui
import win32process

u = c.WinDLL("user32")
u.SetProcessDpiAwarenessContext(c.c_void_p(-4))
pid = int(sys.argv[1])
hw = int(sys.argv[2])
app = psutil.Process(pid)
exe = Path(app.exe())
if exe.name != "inv-island.exe" or win32process.GetWindowThreadProcessId(hw)[1] != pid:
    raise RuntimeError("Wrong test window")
scale = u.GetDpiForWindow(hw) / 96
reader = subprocess.Popen(
    [
        "powershell.exe",
        "-NoProfile",
        "-File",
        str(Path(__file__).with_name("inspect-m5.ps1")),
        "-ProcessId",
        str(pid),
        "-Handle",
        str(hw),
        "-Live",
    ],
    stdin=subprocess.PIPE,
    stdout=subprocess.PIPE,
    text=True,
    creationflags=subprocess.CREATE_NO_WINDOW,
)
now = time.perf_counter
origin = now()
duration = float(sys.argv[4]) if len(sys.argv) > 4 else 780
preset = (float(sys.argv[5]) if len(sys.argv) > 5 else 5) * 60
report = origin
counts = {}
last = None
started = alert = 0
last_hw = 0
category = "other"


def foreground():
    global last_hw, category
    window = win32gui.GetForegroundWindow()
    if window != last_hw:
        last_hw = window
        category = "other"
        if window:
            owner = win32process.GetWindowThreadProcessId(window)[1]
            if owner == pid:
                category = "island"
            else:
                try:
                    name = psutil.Process(owner).name().lower().removesuffix(".exe")
                    if name in {
                        "notepad",
                        "code",
                        "cursor",
                        "rustrover64",
                        "idea64",
                        "devenv",
                        "air",
                        "air64",
                        "pycharm64",
                        "sublime_text",
                        "notepad++",
                        "zed",
                        "antigravity",
                    }:
                        category = "editor"
                    if name in {"chrome", "msedge", "firefox", "brave"}:
                        category = "browser"
                except psutil.Error:
                    pass
    return category


def log(event, **kwargs):
    print(
        json.dumps(dict(event=event, s=round(now() - origin, 3), **kwargs)),
        file=out,
        flush=True,
    )


with Path(sys.argv[3]).open("x", encoding="utf-8") as out:
    log(
        "watch",
        local=time.strftime("%Y-%m-%dT%H:%M:%S%z"),
        scale=scale,
        sha256=hashlib.sha256(exe.read_bytes()).hexdigest(),
    )
    try:
        while app.is_running() and win32gui.IsWindow(hw) and now() - origin < duration:
            if not started and now() - origin > 360:
                break
            left, top, right, bottom = win32gui.GetWindowRect(hw)
            w, h = round((right - left) / scale), round((bottom - top) / scale)
            expanded = w == 372
            timed = (w in (144, 264) and h == 36) or expanded
            request = "timer" if timed else "read"
            if w == 264 and h == 36:
                request = "combined"
            reader.stdin.write(request + "\n")
            reader.stdin.flush()
            line = reader.stdout.readline()
            if not line:
                break
            info = json.loads(line)
            buttons = {b["name"] for b in info.get("buttons", []) if b["enabled"]}
            stamp = (
                info.get("time", "")
                if not expanded
                or buttons.intersection({"Pause focus timer", "Resume focus timer"})
                else ""
            )
            complete = "Dismiss focus completion" in buttons
            media = (
                "playing"
                if "Pause media" in buttons
                else "paused"
                if "Play media" in buttons
                else "unavailable"
            )
            front = foreground()
            if stamp and not started:
                try:
                    minutes, seconds = (int(p) for p in stamp.split(":"))
                    shown = minutes * 60 + seconds
                    started = now() - max(0.0, preset - shown)
                    inferred = True
                except ValueError:
                    started = now()
                    inferred = False
                log(
                    "start",
                    time=stamp,
                    inferred=inferred,
                    local=time.strftime("%Y-%m-%dT%H:%M:%S%z"),
                )
            if started and not alert:
                counts[front] = counts.get(front, 0) + 1
            if complete and not alert:
                alert = now()
                log(
                    "alert",
                    elapsed=round(alert - started, 3) if started else None,
                    foreground=front,
                )
            state = (
                front,
                media,
                expanded,
                complete,
                "Start 5 minute focus timer" in buttons,
                "Next track" in buttons,
                bool(win32gui.IsWindowVisible(hw)),
            )
            if state != last or now() - report >= 10:
                log(
                    "sample",
                    time=stamp,
                    foreground=front,
                    media=media,
                    expanded=expanded,
                    complete=complete,
                    start5=state[4],
                    next=state[5],
                    visible=state[6],
                )
                last = state
                report = now()
            if (
                alert
                and not complete
                and now() - alert > 0.4
                and info
                and w in (96, 216, 372)
                and not stamp
            ):
                log("returned", media=media, foreground=front)
                break
            if alert and now() - alert > 70:
                break
            time.sleep(0.28)
    finally:
        log(
            "end",
            foreground_samples=counts,
            alive=app.is_running(),
            local=time.strftime("%Y-%m-%dT%H:%M:%S%z"),
        )
        reader.stdin.close()
        reader.wait(timeout=4)
