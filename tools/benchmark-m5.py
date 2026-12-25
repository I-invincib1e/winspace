"""Windows-only release benchmark. Requires Python 3 and psutil.
Run on a visible, quiet desktop with media closed. Only drives the child HWND.
"""

import argparse
import ctypes as c
import hashlib
import json
import math
import os
from pathlib import Path
import statistics
import subprocess
import tempfile
import threading
import time
from ctypes import wintypes as w

import psutil

u = c.WinDLL("user32", use_last_error=True)
u.SetProcessDpiAwarenessContext(c.c_void_p(-4))
u.WindowFromPoint.argtypes = [w.POINT]
clock = time.perf_counter
sleep = time.sleep


def pid(hwnd):
    value = w.DWORD()
    u.GetWindowThreadProcessId(hwnd, c.byref(value))
    return value.value


def wait_for(check, timeout=5):
    end = clock() + timeout
    while clock() < end:
        result = check()
        if result:
            return result
        sleep(0.002)
    raise TimeoutError(check.__name__)


def shape(h):
    r = w.RECT()
    if not u.GetWindowRect(h, c.byref(r)):
        raise c.WinError()
    return r.right - r.left, r.bottom - r.top


def child_window(process):
    h = u.FindWindowW("InvIsland", None)
    if h and pid(h) == process.pid and u.IsWindowVisible(h) and shape(h)[0] > 2:
        return h
    if process.poll() is not None:
        raise RuntimeError("Process exited during launch. Close any existing island.")


def post(h, process, msg, wp, lp):
    assert h and pid(h) == process.pid
    if not u.PostMessageW(h, msg, wp, lp):
        raise c.WinError()


def toggle(h, process):
    # A body click at the left of either layout, away from every button.
    for msg in [513, 514]:
        post(h, process, msg, int(msg == 513), 15 * 65537)


def frame_reader(process, frames):
    for line in process.stderr:
        if line.startswith(b"frame,"):
            frames.append(tuple(map(int, line.strip().split(b",")[1:])))


def startup(exe, env, frames, private=False):
    start = clock()
    process = subprocess.Popen(
        [exe, "--trace-frames"] + (["--test-desktop"] if private else []),
        cwd=exe.parent,
        env=env,
        stderr=subprocess.PIPE,
        stdout=subprocess.DEVNULL,
    )
    thread = threading.Thread(target=frame_reader, args=(process, frames), daemon=True)
    thread.start()
    try:
        h = wait_for(lambda: child_window(process))
        elapsed = (clock() - start) * 1000
        return process, h, elapsed, thread
    except Exception:
        if process.poll() is None:
            process.terminate()
        process.wait()
        raise


def idle(proc, h, frames, seconds):
    def cpu():
        t = proc.cpu_times()
        return t.user + t.system

    start_time = clock()
    start_cpu = cpu()
    memory, presentations, sizes = [], [], set()
    first = len(frames)
    visible_samples = 0
    for tick in range(seconds + 1):
        sleep(max(0, start_time + tick - clock()))
        # Windows psutil USS counts private resident pages via QueryWorkingSet.
        memory.append(proc.memory_full_info().uss / (1024 * 1024))
        sizes.add(shape(h))
        visible_samples += bool(u.IsWindowVisible(h))
        if tick == 60:
            presentations = frames[first:]
        if tick and tick % 60 == 0:
            print("idle", tick, "s", len(frames) - first, "submissions", flush=True)
    delta_cpu = cpu() - start_cpu
    elapsed = clock() - start_time
    return dict(
        elapsed_s=elapsed,
        cpu_s=delta_cpu,
        logical=os.cpu_count(),
        cpu_pct=100 * delta_cpu / elapsed / os.cpu_count(),
        private_mib=memory,
        median_mib=statistics.median(memory),
        peak_mib=max(memory),
        first_60s_submissions=presentations,
        total_submissions=len(frames) - first,
        sizes=sorted(sizes),
        visible_samples=visible_samples,
    )


def motion(h, process, frames, count):
    traces = []
    interruptions = []
    while len(traces) < count * 2:
        cycle = len(traces) // 2
        pair = []
        for expand in [True, False]:
            start = len(frames)
            toggle(h, process)

            def settled():
                return (
                    len(frames) > start
                    and frames[-1][3] == 0
                    and (frames[-1][1] == 372) == expand
                )

            try:
                wait_for(settled, 2)
            except TimeoutError:
                # A real outside click, hover or visibility change may interrupt
                # a scripted toggle. Preserve it and resync from compact.
                interruptions.append(
                    dict(
                        cycle=cycle, expand=expand, size=shape(h), frames=frames[start:]
                    )
                )
                print("interrupted", cycle, expand, shape(h), flush=True)
                if len(interruptions) > 10:
                    raise
                wait_for(lambda: u.IsWindowVisible(h), 60)
                sleep(0.6)
                if frames[-1][1] == 372:
                    toggle(h, process)
                    sleep(0.55)
                break
            pair.append(frames[start:])
            sleep(0.045)
        if len(pair) == 2:
            traces.extend(pair)
        if len(pair) == 2 and (cycle + 1) % 10 == 0:
            print("completed cycles", cycle + 1, flush=True)
    # Consecutive successful submissions in a transition only. No dwell gaps.
    first = traces[:60]
    intervals = [
        (b[0] - a[0]) / 1000 for trace in first for a, b in zip(trace, trace[1:])
    ]
    if not intervals:
        raise RuntimeError("No motion samples. Check Windows animation settings.")
    return dict(
        total_cycles=count,
        measured_cycles=len(first) // 2,
        intervals=len(intervals),
        median_ms=statistics.median(intervals),
        p95_ms=sorted(intervals)[math.ceil(0.95 * len(intervals)) - 1],
        over_33_ms=sum(dt > 33 for dt in intervals),
        first_transitions=first,
        interruptions=interruptions,
    )


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument(
        "--private", action="store_true", help="launched by private-m5.py"
    )
    parser.add_argument(
        "--pilot", action="store_true", help="motion only, no idle windows"
    )
    args = parser.parse_args()
    if args.private and not os.environ.get("INV_M5_DESKTOP"):
        parser.error("Use private-m5.py to create the test desktop")
    exe = args.exe.resolve(strict=True)
    if u.FindWindowW("InvIsland", None):
        raise RuntimeError("Close the existing island before benchmarking")
    data = dict(
        sha256=hashlib.sha256(exe.read_bytes()).hexdigest(),
        started=time.strftime("%Y-%m-%dT%H:%M:%S%z"),
        private_desktop=args.private,
        launches_ms=[],
    )
    args.output.parent.mkdir(parents=True, exist_ok=True)

    def save():
        args.output.write_text(json.dumps(data, indent=2), encoding="utf-8")

    with tempfile.TemporaryDirectory(prefix="inv-m5-") as root:
        env = dict(os.environ, LOCALAPPDATA=root)
        for n in range(1 if args.pilot else 5):
            frames = []
            process, h, elapsed, reader = startup(exe, env, frames, args.private)
            try:
                data["launches_ms"].append(elapsed)
                print("visible", n + 1, round(elapsed, 2), "ms", flush=True)
                save()
                if n < 4 and not args.pilot:
                    sleep(0.35)
                    continue
                proc = psutil.Process(process.pid)
                data["dpi"] = u.GetDpiForWindow(h)
                data["launch_median_ms"] = statistics.median(data["launches_ms"])
                sleep(0.8 if args.pilot else 60)
                print("baseline", shape(h), flush=True)
                if not args.pilot:
                    data["before"] = idle(proc, h, frames, 300)
                    save()
                data["motion"] = motion(h, process, frames, 30 if args.pilot else 100)
                print(
                    "motion",
                    {
                        k: v
                        for k, v in data["motion"].items()
                        if k not in ("first_transitions", "interruptions")
                    },
                    flush=True,
                )
                save()
                if not args.pilot:
                    data["after"] = idle(proc, h, frames, 300)
                    save()
            finally:
                if process.poll() is None:
                    post(h, process, 16, 0, 0)
                    try:
                        process.wait(timeout=5)
                    except subprocess.TimeoutExpired:
                        process.terminate()
                        process.wait()
                        raise
                reader.join(timeout=2)
                assert process.returncode == 0
        data["finished"] = time.strftime("%Y-%m-%dT%H:%M:%S%z")
        save()


if __name__ == "__main__":
    main()
