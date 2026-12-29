"""Phase 2 / Phase 3 CPU, memory, allocation, GDI handle, and animation profiler.
Runs on Windows using Python 3 stdlib + Win32 ctypes (no third-party deps).
Zero personal data is read or emitted; track changes use synthetic payloads.
Supports both legacy (`0.1` / `--cards`) and `--liquid` profiling modes.
"""

import argparse
import ctypes as c
from ctypes import wintypes as w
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
import winreg

u = c.WinDLL("user32", use_last_error=True)
k = c.WinDLL("kernel32", use_last_error=True)
psapi = c.WinDLL("psapi", use_last_error=True)

u.SetProcessDpiAwarenessContext(c.c_void_p(-4))
u.WindowFromPoint.argtypes = [w.POINT]
k.OpenProcess.restype = w.HANDLE
k.OpenProcess.argtypes = [w.DWORD, w.BOOL, w.DWORD]
k.CloseHandle.argtypes = [w.HANDLE]
k.GetProcessTimes.argtypes = [
    w.HANDLE,
    c.POINTER(w.FILETIME),
    c.POINTER(w.FILETIME),
    c.POINTER(w.FILETIME),
    c.POINTER(w.FILETIME),
]
u.GetGuiResources.argtypes = [w.HANDLE, w.DWORD]
u.GetGuiResources.restype = w.DWORD

clock = time.perf_counter
sleep = time.sleep


class PROCESS_MEMORY_COUNTERS_EX(c.Structure):
    _fields_ = [
        ("cb", w.DWORD),
        ("PageFaultCount", w.DWORD),
        ("PeakWorkingSetSize", c.c_size_t),
        ("WorkingSetSize", c.c_size_t),
        ("QuotaPeakPagedPoolUsage", c.c_size_t),
        ("QuotaPagedPoolUsage", c.c_size_t),
        ("QuotaPeakNonPagedPoolUsage", c.c_size_t),
        ("QuotaNonPagedPoolUsage", c.c_size_t),
        ("PagefileUsage", c.c_size_t),
        ("PeakPagefileUsage", c.c_size_t),
        ("PrivateUsage", c.c_size_t),
    ]


class MEMORYSTATUSEX(c.Structure):
    _fields_ = [
        ("dwLength", w.DWORD),
        ("dwMemoryLoad", w.DWORD),
        ("ullTotalPhys", c.c_uint64),
        ("ullAvailPhys", c.c_uint64),
        ("ullTotalPageFile", c.c_uint64),
        ("ullAvailPageFile", c.c_uint64),
        ("ullTotalVirtual", c.c_uint64),
        ("ullAvailVirtual", c.c_uint64),
        ("ullAvailExtendedVirtual", c.c_uint64),
    ]


class DEVMODEW(c.Structure):
    _fields_ = [
        ("dmDeviceName", w.WCHAR * 32),
        ("dmSpecVersion", w.WORD),
        ("dmDriverVersion", w.WORD),
        ("dmSize", w.WORD),
        ("dmDriverExtra", w.WORD),
        ("dmFields", w.DWORD),
        ("dmPositionX", w.LONG),
        ("dmPositionY", w.LONG),
        ("dmDisplayOrientation", w.DWORD),
        ("dmDisplayFixedOutput", w.DWORD),
        ("dmColor", c.c_short),
        ("dmDuplex", c.c_short),
        ("dmYResolution", c.c_short),
        ("dmTTOption", c.c_short),
        ("dmCollate", c.c_short),
        ("dmFormName", w.WCHAR * 32),
        ("dmLogPixels", w.WORD),
        ("dmBitsPerPel", w.DWORD),
        ("dmPelsWidth", w.DWORD),
        ("dmPelsHeight", w.DWORD),
        ("dmDisplayFlags", w.DWORD),
        ("dmDisplayFrequency", w.DWORD),
    ]


class DISPLAY_DEVICEW(c.Structure):
    _fields_ = [
        ("cb", w.DWORD),
        ("DeviceName", w.WCHAR * 32),
        ("DeviceString", w.WCHAR * 128),
        ("StateFlags", w.DWORD),
        ("DeviceID", w.WCHAR * 128),
        ("DeviceKey", w.WCHAR * 128),
    ]


def enumerate_gpus():
    """Merge active display adapters with WDDM discrete GPUs from the Display class registry."""
    gpus = []
    seen = set()

    def add_gpu(name):
        cleaned = (name or "").strip()
        if cleaned and cleaned not in seen:
            seen.add(cleaned)
            gpus.append(cleaned)

    dd = DISPLAY_DEVICEW(cb=c.sizeof(DISPLAY_DEVICEW))
    i = 0
    while u.EnumDisplayDevicesW(None, i, c.byref(dd), 0):
        if dd.StateFlags & 1:
            add_gpu(dd.DeviceString)
        i += 1

    class_path = r"SYSTEM\CurrentControlSet\Control\Class\{4d36e968-e325-11ce-bfc1-08002be10318}"
    try:
        with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, class_path) as key:
            idx = 0
            while True:
                try:
                    sub = winreg.EnumKey(key, idx)
                    idx += 1
                except OSError:
                    break
                try:
                    with winreg.OpenKey(key, sub) as subkey:
                        desc, _ = winreg.QueryValueEx(subkey, "DriverDesc")
                        add_gpu(desc)
                except OSError:
                    pass
    except OSError:
        pass
    return gpus


def host_environment():
    cpu_name = "unknown"
    try:
        with winreg.OpenKey(
            winreg.HKEY_LOCAL_MACHINE,
            r"HARDWARE\DESCRIPTION\System\CentralProcessor\0",
        ) as key:
            cpu_name = winreg.QueryValueEx(key, "ProcessorNameString")[0].strip()
    except OSError:
        pass

    os_info = {}
    try:
        with winreg.OpenKey(
            winreg.HKEY_LOCAL_MACHINE,
            r"SOFTWARE\Microsoft\Windows NT\CurrentVersion",
        ) as key:
            for field in ("ProductName", "DisplayVersion", "CurrentBuildNumber", "UBR"):
                try:
                    os_info[field] = winreg.QueryValueEx(key, field)[0]
                except OSError:
                    pass
    except OSError:
        pass

    mem = MEMORYSTATUSEX(dwLength=c.sizeof(MEMORYSTATUSEX))
    k.GlobalMemoryStatusEx(c.byref(mem))

    dm = DEVMODEW(dmSize=c.sizeof(DEVMODEW))
    u.EnumDisplaySettingsW(None, -1, c.byref(dm))
    gpus = enumerate_gpus()
    discrete_gpus = [g for g in gpus if any(tag in g.upper() for tag in ("NVIDIA", "RTX", "GTX", "ARC", "RX "))]

    animate = w.BOOL(0)
    u.SystemParametersInfoW(0x1042, 0, c.byref(animate), 0)  # SPI_GETCLIENTAREAANIMATION

    power = "unknown"
    try:
        out = subprocess.check_output(["powercfg", "/getactivescheme"], text=True, timeout=5)
        power = out.strip()
    except Exception:
        pass

    dpi = u.GetDpiForSystem()
    return dict(
        cpu=cpu_name,
        logical_processors=os.cpu_count(),
        ram_gib=round(mem.ullTotalPhys / (1024**3), 2),
        os=os_info,
        display=f"{dm.dmPelsWidth}x{dm.dmPelsHeight}@{dm.dmDisplayFrequency}Hz",
        dpi=dpi,
        scale_pct=round(dpi * 100 / 96),
        gpus=gpus,
        discrete_gpu=discrete_gpus[0] if discrete_gpus else None,
        power_scheme=power,
        client_area_animation=bool(animate.value),
    )


def pid_of(hwnd):
    val = w.DWORD()
    u.GetWindowThreadProcessId(hwnd, c.byref(val))
    return val.value


def shape(hwnd):
    r = w.RECT()
    if not u.GetWindowRect(hwnd, c.byref(r)):
        raise c.WinError()
    return r.right - r.left, r.bottom - r.top


def wait_for(check, timeout=6.0):
    end = clock() + timeout
    while clock() < end:
        res = check()
        if res:
            return res
        sleep(0.002)
    raise TimeoutError("Timed out waiting for condition")


def find_island(proc):
    hwnd = u.FindWindowW("InvIsland", None)
    if hwnd and pid_of(hwnd) == proc.pid and u.IsWindowVisible(hwnd) and shape(hwnd)[0] > 2:
        return hwnd
    if proc.poll() is not None:
        raise RuntimeError(f"Process exited prematurely with {proc.returncode}")
    return None


def post(hwnd, proc, msg, wp, lp):
    assert hwnd and pid_of(hwnd) == proc.pid
    if not u.PostMessageW(hwnd, msg, wp, lp):
        raise c.WinError()


def body_click(hwnd, proc):
    for msg in (513, 514):
        post(hwnd, proc, msg, int(msg == 513), 15 * 65537)


def ft_sec(ft):
    return ((ft.dwHighDateTime << 32) | ft.dwLowDateTime) * 1e-7


class ProcessMonitor:
    def __init__(self, pid):
        self.handle = k.OpenProcess(0x0400 | 0x0010, False, pid)
        if not self.handle:
            raise c.WinError()
        self.ws_buf_len = 8192

    def close(self):
        if self.handle:
            k.CloseHandle(self.handle)
            self.handle = None

    def cpu_seconds(self):
        creation, exit_t, kernel_t, user_t = w.FILETIME(), w.FILETIME(), w.FILETIME(), w.FILETIME()
        if not k.GetProcessTimes(
            self.handle, c.byref(creation), c.byref(exit_t), c.byref(kernel_t), c.byref(user_t)
        ):
            raise c.WinError()
        return ft_sec(kernel_t) + ft_sec(user_t)

    def sample(self):
        pmc = PROCESS_MEMORY_COUNTERS_EX(cb=c.sizeof(PROCESS_MEMORY_COUNTERS_EX))
        if not psapi.GetProcessMemoryInfo(self.handle, c.byref(pmc), pmc.cb):
            raise c.WinError()
        uss_mib = None
        while True:
            buf = (c.c_size_t * self.ws_buf_len)()
            if psapi.QueryWorkingSet(self.handle, c.byref(buf), c.sizeof(buf)):
                cnt = buf[0]
                priv_pages = sum(1 for i in range(1, cnt + 1) if not (buf[i] & 0x100))
                uss_mib = priv_pages * 4096 / (1024 * 1024)
                break
            err = c.get_last_error()
            if err == 24:  # ERROR_BAD_LENGTH
                self.ws_buf_len = max(self.ws_buf_len * 2, buf[0] + 1024)
                continue
            break
        return dict(
            uss_mib=uss_mib,
            ws_mib=pmc.WorkingSetSize / (1024 * 1024),
            commit_mib=pmc.PrivateUsage / (1024 * 1024),
            gdi=u.GetGuiResources(self.handle, 0),
            gdi_peak=u.GetGuiResources(self.handle, 2),
            user=u.GetGuiResources(self.handle, 1),
        )


PROFILE_COLS = []
VIEW_IDLE = 1
VIEW_MUSIC = 2
VIEW_FOCUS = 3
VIEW_MUSIC_AND_FOCUS = 4
VIEW_EXPANDED = 5


class IslandRunner:
    def __init__(self, exe: Path, profile=True, stdin_mode=True, *, cards=False, liquid=False):
        self.exe = exe
        self.profile = profile
        self.liquid = liquid
        self.tempdir = tempfile.TemporaryDirectory(prefix="inv-p2-")
        args = [str(exe), "--test-desktop", "--trace-frames"]
        if liquid:
            args.append("--liquid")
        elif cards:
            args.append("--cards")
        if profile:
            args.append("--profile")
        if stdin_mode:
            args.append("--profile-stdin")
        self.frames = []
        self.profiles = []
        self.header = []
        self.notes = []
        self.lock = threading.Lock()
        self.proc = subprocess.Popen(
            args,
            cwd=exe.parent,
            env=dict(os.environ, LOCALAPPDATA=self.tempdir.name),
            stdin=subprocess.PIPE if stdin_mode else subprocess.DEVNULL,
            stdout=subprocess.DEVNULL,
            stderr=subprocess.PIPE,
        )
        self.reader = threading.Thread(target=self._read_stderr, daemon=True)
        self.reader.start()
        self.t0 = clock()
        self.hwnd = wait_for(lambda: find_island(self.proc), timeout=6.0)
        self.launch_ms = (clock() - self.t0) * 1000.0
        self.mon = ProcessMonitor(self.proc.pid)

    def _read_stderr(self):
        for raw in self.proc.stderr:
            line = raw.decode("utf-8", errors="replace").strip()
            if not line:
                continue
            with self.lock:
                if line.startswith("frame,"):
                    self.frames.append(tuple(map(int, line.split(",")[1:])))
                elif line.startswith("profile_hdr,"):
                    self.header = line.split(",")[1:]
                elif line.startswith("profile,"):
                    vals = list(map(int, line.split(",")[1:]))
                    if self.header and len(vals) == len(self.header):
                        self.profiles.append(dict(zip(self.header, vals)))
                else:
                    self.notes.append(line)

    def send(self, cmd: str):
        assert self.proc.stdin is not None
        self.proc.stdin.write((cmd + "\n").encode("utf-8"))
        self.proc.stdin.flush()

    def counts(self):
        with self.lock:
            return len(self.frames), len(self.profiles)

    def slice_frames(self, start_f, start_p):
        with self.lock:
            return list(self.frames[start_f:]), list(self.profiles[start_p:])

    def last_frame(self):
        with self.lock:
            return self.frames[-1] if self.frames else None

    def settled(self, start, width=None, *, view=None, dpi=None):
        # The frame timestamp precedes UIA publication and the profile line.
        # Wait for both or we can lose the cost of the last (largest) frame.
        with self.lock:
            if len(self.frames) <= start:
                return False
            if self.frames[-1][3] != 0:
                return False
            if self.profile and len(self.profiles) != len(self.frames):
                return False
            if not self.liquid and width is not None and self.frames[-1][1] != width:
                return False
            if self.profile:
                p = self.profiles[-1]
                if view is not None and p["view"] != view:
                    return False
                if dpi is not None and p["dpi"] != dpi:
                    return False
            return True

    def wait_layout(self, command, width=None, *, view=None, dpi=None):
        start, _ = self.counts()
        self.send(command)
        wait_for(lambda: self.settled(start, width, view=view, dpi=dpi))

    def close(self):
        try:
            if self.proc.poll() is None:
                if self.proc.stdin:
                    try:
                        self.send("quit")
                    except OSError:
                        post(self.hwnd, self.proc, 16, 0, 0)
                else:
                    post(self.hwnd, self.proc, 16, 0, 0)
                try:
                    self.proc.wait(timeout=5)
                except subprocess.TimeoutExpired:
                    self.proc.terminate()
                    self.proc.wait(timeout=3)
            self.reader.join(timeout=2)
        finally:
            self.mon.close()
            self.tempdir.cleanup()


def pct(sorted_vals, q):
    if not sorted_vals:
        return None
    idx = max(0, math.ceil(q * len(sorted_vals)) - 1)
    return sorted_vals[idx]


def summarize(vals):
    if not vals:
        return None
    s = sorted(vals)
    return dict(
        n=len(s),
        min=round(s[0], 3),
        median=round(statistics.median(s), 3),
        mean=round(statistics.fmean(s), 3),
        p95=round(pct(s, 0.95), 3),
        max=round(s[-1], 3),
    )


def summarize_profiles(profs):
    if not profs:
        return {}
    keys = [
        "total_us",
        "update_us",
        "geo_us",
        "surf_us",
        "text_us",
        "raster_us",
        "backdrop_us",
        "shapes_us",
        "ink_us",
        "submit_us",
        "uia_us",
        "alloc_n",
        "realloc_n",
        "alloc_b",
        "upd_alloc",
        "txt_alloc",
        "rst_alloc",
        "uia_alloc",
        "gdi_pre",
        "gdi_mid",
        "gdi_post",
        "gdi_peak",
        "user_obj",
    ]
    out = {}
    for key in keys:
        vals = [p[key] for p in profs if key in p]
        if vals:
            out[key] = summarize(vals)
    if "total_us" in out:
        total_ms_vals = [p["total_us"] / 1000.0 for p in profs if "total_us" in p]
        out["total_ms"] = summarize(total_ms_vals)
        over = sum(v > 6.944 for v in total_ms_vals)
        out["over_6_94_ms"] = dict(
            count=over,
            total=len(total_ms_vals),
            pct=round(100.0 * over / max(len(total_ms_vals), 1), 2),
        )
    if "raster_us" in out:
        out["raster_ms"] = summarize([p["raster_us"] / 1000.0 for p in profs if "raster_us" in p])
    if "alloc_b" in out:
        out["alloc_kb"] = summarize([p["alloc_b"] / 1024.0 for p in profs if "alloc_b" in p])
    return out


def interval_stats(traces):
    intervals = [
        (b[0] - a[0]) / 1000.0 for trace in traces for a, b in zip(trace, trace[1:])
    ]
    if not intervals:
        return {}
    s = sorted(intervals)
    over_6_94 = sum(dt > 6.944 for dt in s)
    return dict(
        intervals=len(s),
        median_ms=round(statistics.median(s), 3),
        mean_ms=round(statistics.fmean(s), 3),
        p95_ms=round(pct(s, 0.95), 3),
        max_ms=round(s[-1], 3),
        over_6_94_ms=over_6_94,
        over_6_94_pct=round(100.0 * over_6_94 / len(s), 2),
        over_16_7_ms=sum(dt > 16.7 for dt in s),
        over_33_ms=sum(dt > 33.0 for dt in s),
    )


def run_open_close(
    runner: IslandRunner,
    cycles: int,
    compact_w: int,
    expanded_w: int,
    use_stdin=False,
    *,
    compact_view: int = VIEW_IDLE,
    expanded_view: int = VIEW_EXPANDED,
):
    traces = []
    profs = []
    mem_samples = []
    cpu0 = runner.mon.cpu_seconds()
    t0 = clock()
    mem_samples.append(runner.mon.sample())
    for c_idx in range(cycles):
        for expand in (True, False):
            f0, p0 = runner.counts()
            if use_stdin:
                runner.send("pointer click")
            else:
                body_click(runner.hwnd, runner.proc)
            target_w = expanded_w if expand else compact_w
            target_v = expanded_view if expand else compact_view
            if runner.liquid:
                wait_for(lambda: runner.settled(f0, view=target_v), timeout=3.0)
            else:
                wait_for(lambda: runner.settled(f0, target_w), timeout=3.0)
            f_slice, p_slice = runner.slice_frames(f0, p0)
            traces.append(f_slice)
            profs.extend(p_slice)
            sleep(0.03)
        if (c_idx + 1) % 10 == 0:
            mem_samples.append(runner.mon.sample())
    elapsed = clock() - t0
    cpu_delta = runner.mon.cpu_seconds() - cpu0
    mem_samples.append(runner.mon.sample())
    if runner.liquid:
        settled_expanded = [p for p in profs if p["anim"] == 0 and p["view"] == expanded_view]
        settled_compact = [p for p in profs if p["anim"] == 0 and p["view"] == compact_view]
        expanded_heights = sorted(
            {round(p["h_px"] * 96 / p["dpi"]) - 40 for p in settled_expanded}
        )
    else:
        settled_expanded = [
            p for p in profs if p["anim"] == 0 and round(p["w_px"] * 96 / p["dpi"]) == expanded_w
        ]
        settled_compact = [
            p for p in profs if p["anim"] == 0 and round(p["w_px"] * 96 / p["dpi"]) == compact_w
        ]
        expanded_heights = sorted({trace[-1][2] for trace in traces[::2]})
    return dict(
        cycles=cycles,
        liquid=runner.liquid,
        expanded_heights_dip=expanded_heights,
        dpi_values=sorted({p["dpi"] for p in profs}),
        cover_frames=sum(p["cover"] for p in profs),
        elapsed_s=round(elapsed, 3),
        cpu_s=round(cpu_delta, 6),
        cpu_pct=round(100.0 * cpu_delta / max(elapsed, 1e-6) / os.cpu_count(), 4),
        motion=interval_stats(traces),
        phases=summarize_profiles(profs),
        anim_phases=summarize_profiles([p for p in profs if p["reason"] == 1]),
        settled_expanded_phases=summarize_profiles(settled_expanded),
        settled_compact_phases=summarize_profiles(settled_compact),
        mem_before=mem_samples[0],
        mem_after=mem_samples[-1],
        uss_series=[round(m["uss_mib"], 3) for m in mem_samples if m["uss_mib"] is not None],
        commit_series=[round(m["commit_mib"], 3) for m in mem_samples],
        gdi_series=[m["gdi"] for m in mem_samples],
    )


def measure_cover(runner, dpi, cycles):
    if runner.liquid:
        runner.wait_layout(f"dpi {dpi}", view=VIEW_MUSIC_AND_FOCUS, dpi=dpi)
    else:
        runner.wait_layout(f"dpi {dpi}", 264)
    trial = run_open_close(
        runner,
        cycles,
        264,
        372,
        use_stdin=True,
        compact_view=VIEW_MUSIC_AND_FOCUS,
        expanded_view=VIEW_EXPANDED,
    )
    if trial["dpi_values"] != [dpi]:
        raise RuntimeError(f"Unexpected DPI during {dpi} trial: {trial['dpi_values']}")
    if trial["cover_frames"] != trial["phases"]["total_us"]["n"]:
        raise RuntimeError(f"Missing cover at {dpi} DPI")
    return trial


def compare_renderers(before, after, environment, *, compare_cards=False, compare_liquid=False, liquid=False):
    """Repeat the same synthetic scene in both orders with fresh processes."""
    runs = []
    for label, exe in [("A", before), ("B", after), ("B", after), ("A", before)]:
        print(f"Render comparison {len(runs) + 1}/4 ({label})...", flush=True)
        cards = compare_cards and label == "B"
        use_liquid = (compare_liquid and label == "B") or (liquid and not compare_liquid)
        r = IslandRunner(exe, cards=cards, liquid=use_liquid)
        try:
            sleep(0.4)
            r.send("track 1 1 1 1")
            r.wait_layout("timer start", 264, view=VIEW_MUSIC_AND_FOCUS)
            native = environment["dpi"]
            trials = {
                str(dpi): measure_cover(r, dpi, 30 if dpi == native else 15)
                for dpi in sorted({96, 120, 144, native})
            }
            r.wait_layout(f"dpi {native}", 264, view=VIEW_MUSIC_AND_FOCUS, dpi=native)
            r.wait_layout("skin monochrome", 264, view=VIEW_MUSIC_AND_FOCUS)
            trials["monochrome"] = run_open_close(
                r, 30, 264, 372, use_stdin=True, compact_view=VIEW_MUSIC_AND_FOCUS, expanded_view=VIEW_EXPANDED
            )
            if compare_cards:
                expected = 188 if cards else 144
                if any(t["expanded_heights_dip"] != [expected] for t in trials.values()):
                    raise RuntimeError(f"Expected {expected} DIP pinned height for {label}")
            runs.append(dict(build=label, cards=cards, liquid=use_liquid, trials=trials))
        finally:
            r.close()
    return runs


def run_idle_on(r: IslandRunner, warmup_s: int, idle_s: int):
    sleep(warmup_s)
    f0, p0 = r.counts()
    t0 = clock()
    cpu0 = r.mon.cpu_seconds()
    samples = []
    first_60s_submissions = 0
    for i in range(idle_s + 1):
        sleep(max(0.0, t0 + i - clock()))
        samples.append(r.mon.sample())
        if i == 60:
            first_60s_submissions = r.counts()[0] - f0
    elapsed = clock() - t0
    cpu_delta = r.mon.cpu_seconds() - cpu0
    frames, profs = r.slice_frames(f0, p0)
    uss = [s["uss_mib"] for s in samples if s["uss_mib"] is not None]
    commit = [s["commit_mib"] for s in samples]
    gdi = [s["gdi"] for s in samples]
    return dict(
        warmup_s=warmup_s,
        idle_s=idle_s,
        elapsed_s=round(elapsed, 3),
        cpu_s=round(cpu_delta, 6),
        cpu_pct=round(100.0 * cpu_delta / elapsed / os.cpu_count(), 5),
        uss_median_mib=round(statistics.median(uss), 3) if uss else None,
        uss_peak_mib=round(max(uss), 3) if uss else None,
        commit_median_mib=round(statistics.median(commit), 3),
        commit_peak_mib=round(max(commit), 3),
        gdi_min=min(gdi),
        gdi_max=max(gdi),
        gdi_peak=max(s["gdi_peak"] for s in samples),
        first_60s_submissions=first_60s_submissions,
        submissions=len(frames),
        phases=summarize_profiles(profs),
    )


def run_idle(exe: Path, warmup_s: int, idle_s: int, use_profile: bool, *, liquid=False):
    r = IslandRunner(exe, profile=use_profile, stdin_mode=use_profile, liquid=liquid)
    try:
        res = run_idle_on(r, warmup_s, idle_s)
        res["launch_ms"] = round(r.launch_ms, 2)
        return res
    finally:
        r.close()


def run_timer_ticks(runner: IslandRunner, ticks: int, label: str):
    f0, p0 = runner.counts()
    cpu0 = runner.mon.cpu_seconds()
    t0 = clock()
    wait_for(lambda: runner.counts()[1] >= p0 + ticks, timeout=ticks + 5.0)
    elapsed = clock() - t0
    cpu_delta = runner.mon.cpu_seconds() - cpu0
    frames, profs = runner.slice_frames(f0, p0)
    return dict(
        label=label,
        ticks_observed=len(frames),
        elapsed_s=round(elapsed, 3),
        cpu_s=round(cpu_delta, 6),
        cpu_pct=round(100.0 * cpu_delta / max(elapsed, 1e-6) / os.cpu_count(), 4),
        phases=summarize_profiles(profs),
    )


def run_track_changes(runner: IslandRunner, changes: int, expanded: bool):
    if expanded:
        runner.wait_layout("pointer click", 372, view=VIEW_EXPANDED)
    f0, p0 = runner.counts()
    cpu0 = runner.mon.cpu_seconds()
    t0 = clock()
    cover_profs = []
    placeholder_profs = []
    for i in range(changes):
        sf, sp = runner.counts()
        cover = 1 if i % 2 == 0 else 0
        artist = 1 if i % 3 != 2 else 0
        runner.send(f"track {i + 1} {cover} {1 if i % 2 == 0 else 0} {artist}")
        if runner.liquid:
            wait_for(lambda: runner.settled(sf, view=VIEW_EXPANDED if expanded else VIEW_MUSIC), timeout=2.0)
        else:
            wait_for(lambda: runner.settled(sf, 372 if expanded else 216), timeout=2.0)
        _, p_slice = runner.slice_frames(sf, sp)
        if cover:
            cover_profs.extend(p_slice)
        else:
            placeholder_profs.extend(p_slice)
        sleep(0.02)
    elapsed = clock() - t0
    cpu_delta = runner.mon.cpu_seconds() - cpu0
    _, all_profs = runner.slice_frames(f0, p0)
    if expanded:
        runner.wait_layout("pointer click", 216, view=VIEW_MUSIC)
    return dict(
        expanded=expanded,
        changes=changes,
        elapsed_s=round(elapsed, 3),
        cpu_s=round(cpu_delta, 6),
        cpu_pct=round(100.0 * cpu_delta / max(elapsed, 1e-6) / os.cpu_count(), 4),
        all=summarize_profiles(all_profs),
        with_cover=summarize_profiles(cover_profs),
        placeholder=summarize_profiles(placeholder_profs),
    )


def run_reversals(runner: IslandRunner, delay_ms: int, cycles: int, expanded_w: int, compact_w: int):
    traces = []
    profs = []
    reversal_jumps = []
    mid_anim = 0
    for _ in range(cycles):
        f0, p0 = runner.counts()
        runner.send("pointer click")
        sleep(delay_ms / 1000.0)
        f_mid = runner.counts()[0]
        lf_mid = runner.last_frame()
        if lf_mid and lf_mid[3] == 1:
            mid_anim += 1
        runner.send("pointer click")
        if runner.liquid:
            wait_for(
                lambda: runner.settled(f_mid, view=VIEW_MUSIC_AND_FOCUS),
                timeout=2.0,
            )
        else:
            wait_for(
                lambda: (lf := runner.last_frame()) is not None
                and lf[3] == 0
                and lf[1] == compact_w
                and runner.counts()[0] > f_mid,
                timeout=2.0,
            )
        f_slice, p_slice = runner.slice_frames(f0, p0)
        traces.append(f_slice)
        profs.extend(p_slice)
        rev_idx = f_mid - f0
        if 0 < rev_idx < len(f_slice):
            reversal_jumps.append(
                dict(
                    before_w=f_slice[rev_idx - 1][1],
                    before_h=f_slice[rev_idx - 1][2],
                    at_rev_w=f_slice[rev_idx][1],
                    at_rev_h=f_slice[rev_idx][2],
                )
            )
        sleep(0.03)
    return dict(
        delay_ms=delay_ms,
        cycles=cycles,
        mid_anim_reversals=mid_anim,
        motion=interval_stats(traces),
        phases=summarize_profiles(profs),
        sample_jumps=reversal_jumps[:5],
    )


def run_track_mid_resize(runner: IslandRunner, cycles: int):
    traces = []
    profs = []
    for i in range(cycles):
        f0, p0 = runner.counts()
        runner.send("pointer click")
        sleep(0.09)
        runner.send(f"track {i + 20} {1 if i % 2 == 0 else 0} 1 1")
        if runner.liquid:
            wait_for(lambda: runner.settled(f0 + 1, view=VIEW_EXPANDED), timeout=2.0)
        else:
            wait_for(
                lambda: (lf := runner.last_frame()) is not None
                and lf[3] == 0
                and lf[1] == 372
                and runner.counts()[0] > f0 + 1,
                timeout=2.0,
            )
        # Collapse back
        f1 = runner.counts()[0]
        runner.send("pointer click")
        if runner.liquid:
            wait_for(lambda: runner.settled(f1, view=VIEW_MUSIC_AND_FOCUS), timeout=2.0)
        else:
            wait_for(
                lambda: (lf := runner.last_frame()) is not None
                and lf[3] == 0
                and lf[1] == 264
                and runner.counts()[0] > f1,
                timeout=2.0,
            )
        f_slice, p_slice = runner.slice_frames(f0, p0)
        traces.append(f_slice)
        profs.extend(p_slice)
        sleep(0.03)
    return dict(
        cycles=cycles,
        motion=interval_stats(traces),
        phases=summarize_profiles(profs),
    )


def print_phase_block(prefix, phases):
    for k in (
        "total_ms",
        "raster_ms",
        "total_us",
        "update_us",
        "geo_us",
        "surf_us",
        "text_us",
        "raster_us",
        "backdrop_us",
        "shapes_us",
        "ink_us",
        "submit_us",
        "uia_us",
        "alloc_n",
        "realloc_n",
        "alloc_kb",
        "alloc_b",
        "gdi_mid",
        "gdi_peak",
    ):
        v = phases.get(k)
        if v:
            print(f"{prefix}{k:12s} med={v['median']:8.3f} mean={v['mean']:8.3f} p95={v['p95']:8.3f} max={v['max']:8.3f}")
    if "over_6_94_ms" in phases:
        o = phases["over_6_94_ms"]
        print(f"{prefix}> 6.94 ms:   {o['count']}/{o['total']} ({o['pct']:.2f}%)")


def print_summary(path: Path):
    data = json.loads(path.read_text(encoding="utf-8"))
    print("Environment:", data.get("environment"))
    print("Mode: liquid=", data.get("liquid", False))
    if "runs" in data:
        for run in data["runs"]:
            for name, trial in run["trials"].items():
                phases = trial.get("anim_phases") or trial.get("phases", {})
                expanded = trial.get("settled_expanded_phases", {})
                meds = {
                    k: phases[k]["p95"]
                    for k in ("total_ms", "raster_ms", "backdrop_us", "shapes_us", "text_us", "submit_us", "uia_us", "alloc_n", "alloc_kb")
                    if k in phases
                }
                exp_meds = {
                    key: expanded[key]["median"]
                    for key in ("total_us", "backdrop_us", "shapes_us", "text_us")
                    if key in expanded
                }
                print(
                    run["build"],
                    f"liquid={run.get('liquid', False)}",
                    name,
                    "motion",
                    trial["motion"],
                    "anim_p95",
                    meds,
                    "over_6_94_ms",
                    phases.get("over_6_94_ms"),
                    "expanded_med",
                    exp_meds,
                )
        return
    print("Launches ms:", data.get("launches_ms"), "median:", data.get("launch_median_ms"))
    for name, sec in data.items():
        if not isinstance(sec, dict) or name == "environment":
            continue
        print(f"=== {name} ===")
        if name == "dpi_comparison_media_focus":
            for dpi, sub in sec.items():
                p = sub.get("anim_phases") or sub.get("phases", {})
                print(f"  DPI {dpi} motion={sub.get('motion')}")
                print_phase_block("    ", p)
            continue
        for k in ("cycles", "elapsed_s", "cpu_s", "cpu_pct", "ticks_observed", "changes", "mid_anim_reversals", "uss_median_mib", "uss_peak_mib", "commit_median_mib", "gdi_min", "gdi_max", "gdi_peak", "first_60s_submissions", "submissions", "motion", "uss_series", "commit_series", "gdi_series", "sample_jumps"):
            if k in sec:
                print(f"  {k}: {sec[k]}")
        for subk in ("anim_phases", "phases", "settled_expanded_phases", "all", "with_cover", "placeholder"):
            if subk in sec and sec[subk]:
                print(f"  [{subk}]")
                print_phase_block("    ", sec[subk])


def save_report(report, output):
    report["finished"] = time.strftime("%Y-%m-%dT%H:%M:%S%z")
    output.parent.mkdir(parents=True, exist_ok=True)
    output.write_text(json.dumps(report, indent=2), encoding="utf-8")
    print(f"Saved profile report to {output}", flush=True)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("profile_exe", type=Path)
    parser.add_argument("output", type=Path, nargs="?")
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--baseline-exe", type=Path, default=None)
    mode.add_argument(
        "--compare-exe", type=Path,
        help="Compare two profile builds in A, B, B, A order (render workloads only)",
    )
    mode.add_argument(
        "--compare-cards", action="store_true",
        help="Compare the same build with standard (A) and --cards (B) pinned panels",
    )
    mode.add_argument(
        "--compare-liquid", action="store_true",
        help="Compare the same build (or --compare-exe) with 0.1 (A) and --liquid (B) in A, B, B, A order",
    )
    parser.add_argument("--liquid", action="store_true", help="Profile the experimental --liquid pipeline")
    parser.add_argument("--idle-seconds", type=int, default=300)
    parser.add_argument("--warmup-seconds", type=int, default=60)
    parser.add_argument("--summarize", action="store_true")
    args = parser.parse_args()
    if args.summarize:
        print_summary(args.profile_exe)
        return
    if args.output is None:
        parser.error("output path is required unless --summarize is set")

    if u.FindWindowW("InvIsland", None):
        raise RuntimeError("Close any existing InvIsland window before profiling")

    profile_exe = args.profile_exe.resolve(strict=True)
    report = dict(
        started=time.strftime("%Y-%m-%dT%H:%M:%S%z"),
        private_desktop=bool(os.environ.get("INV_M5_DESKTOP")),
        liquid=args.liquid,
        environment=host_environment(),
        profile_exe=str(profile_exe),
        profile_sha256=hashlib.sha256(profile_exe.read_bytes()).hexdigest(),
    )
    if args.compare_exe or args.compare_cards or args.compare_liquid:
        other = profile_exe if (args.compare_cards or args.compare_liquid) else args.compare_exe.resolve(strict=True)
        report["compare_sha256"] = hashlib.sha256(other.read_bytes()).hexdigest()
        report["runs"] = compare_renderers(
            profile_exe,
            other,
            report["environment"],
            compare_cards=args.compare_cards,
            compare_liquid=args.compare_liquid,
            liquid=args.liquid,
        )
        save_report(report, args.output)
        return

    # 1. Baseline parity check on untouched RC3 (if supplied) vs profile build
    if args.baseline_exe:
        base_exe = args.baseline_exe.resolve(strict=True)
        report["baseline_exe"] = str(base_exe)
        report["baseline_sha256"] = hashlib.sha256(base_exe.read_bytes()).hexdigest()
        print("Running baseline RC3 30-cycle parity...", flush=True)
        r = IslandRunner(base_exe, profile=False, stdin_mode=False)
        try:
            sleep(0.5)
            report["rc3_parity_30_idle"] = run_open_close(r, 30, 96, 372, use_stdin=False)
            report["rc3_parity_30_idle"]["launch_ms"] = round(r.launch_ms, 2)
        finally:
            r.close()

    # 2. Idle baseline (full PRD 60s warmup + 300s idle by default)
    print(f"Running idle ({args.warmup_seconds}s warmup + {args.idle_seconds}s idle)...", flush=True)
    report["idle"] = run_idle(
        profile_exe, args.warmup_seconds, args.idle_seconds, use_profile=True, liquid=args.liquid
    )

    # 3. Instrumented workloads in one clean session (preserving natural DPI 120)
    print("Running instrumented open/close, 100 expansions, timer, tracks, reversals...", flush=True)
    r = IslandRunner(profile_exe, profile=True, stdin_mode=True, liquid=args.liquid)
    try:
        sleep(0.4)
        report["launches_ms"] = [round(r.launch_ms, 2)]

        # 3a. 30 cycles Idle (96x28 <-> 372x76) Obsidian
        print("  30 cycles Idle (Obsidian)...", flush=True)
        report["cycles_30_idle_obsidian"] = run_open_close(
            r, 30, 96, 372, use_stdin=True, compact_view=VIEW_IDLE, expanded_view=VIEW_EXPANDED
        )

        # 3b. Synthetic Media + Focus + Cover setup
        r.send("track 1 1 1 1")
        r.wait_layout("timer start", 264, view=VIEW_MUSIC_AND_FOCUS)

        # 3c. 30 cycles Music+Focus (264x36 <-> 372x144) Obsidian
        print("  30 cycles Music+Focus+Cover (Obsidian)...", flush=True)
        report["cycles_30_media_focus_obsidian"] = measure_cover(r, report["environment"]["dpi"], 30)

        # 3d. 100 expansions Music+Focus (264x36 <-> 372x144) Obsidian
        print("  100 expansions Music+Focus+Cover (Obsidian)...", flush=True)
        report["expansions_100_media_focus_obsidian"] = measure_cover(r, report["environment"]["dpi"], 100)

        # 3e. Timer ticks across Compact Music+Focus, Expanded, and Compact Focus-only
        print("  Timer ticks...", flush=True)
        report["timer_ticks_compact_media_focus"] = run_timer_ticks(r, 15, "MusicAndFocus")
        r.wait_layout("pointer click", 372, view=VIEW_EXPANDED)
        report["timer_ticks_expanded_media_focus"] = run_timer_ticks(r, 15, "Expanded")
        r.wait_layout("pointer click", 264, view=VIEW_MUSIC_AND_FOCUS)
        r.wait_layout("clear_media", 144, view=VIEW_FOCUS)
        report["timer_ticks_compact_focus_only"] = run_timer_ticks(r, 15, "Focus")
        r.wait_layout("timer cancel", 96, view=VIEW_IDLE)

        # 3f. Track changes (30 compact + 30 expanded)
        print("  Track changes (compact & expanded)...", flush=True)
        # Use a distinct ID so the first measured track is a real change.
        r.wait_layout("track 0 1 1 1", 216, view=VIEW_MUSIC)
        report["track_changes_compact"] = run_track_changes(r, 30, expanded=False)
        report["track_changes_expanded"] = run_track_changes(r, 30, expanded=True)

        # 3g. Preserve P2.1 delays for the early, middle and late reversals.
        print("  Rapid reversals (22ms, 90ms, 155ms)...", flush=True)
        r.send("track 2 1 1 1")
        r.wait_layout("timer start", 264, view=VIEW_MUSIC_AND_FOCUS)
        report["reversals_10pct_22ms"] = run_reversals(r, 22, 10, 372, 264)
        report["reversals_50pct_90ms"] = run_reversals(r, 90, 10, 372, 264)
        report["reversals_90pct_155ms"] = run_reversals(r, 155, 10, 372, 264)
        report["track_during_resize"] = run_track_mid_resize(r, 10)

        # 3h. DPI scaling comparison (100%=96, 125%=120, 150%=144) on 15 cycles Media+Focus Obsidian
        print("  DPI scaling comparison (96, 120, 144)...", flush=True)
        # The final track-change trial requests a placeholder. Restore the
        # cover explicitly before measuring the artwork workload.
        r.wait_layout("track 1 1 1 1", 264, view=VIEW_MUSIC_AND_FOCUS)
        report["dpi_comparison_media_focus"] = {
            str(dpi): measure_cover(r, dpi, 15) for dpi in (96, 120, 144)
        }
        r.wait_layout(f"dpi {report['environment']['dpi']}", 264, view=VIEW_MUSIC_AND_FOCUS, dpi=report["environment"]["dpi"])

        # 3i. Monochrome skin comparison (solid surface, no artwork, instant transitions -> compare render cost)
        print("  Monochrome comparison...", flush=True)
        r.wait_layout("skin monochrome", 264, view=VIEW_MUSIC_AND_FOCUS)
        report["cycles_30_media_focus_monochrome"] = run_open_close(
            r, 30, 264, 372, use_stdin=True, compact_view=VIEW_MUSIC_AND_FOCUS, expanded_view=VIEW_EXPANDED
        )
        r.send("skin obsidian")
        r.send("clear_media")
        r.send("timer cancel")
        sleep(0.2)

        # 3j. Post-workload idle verification (memory retention, GDI leaks, zero continuous redraw)
        print(f"  Post-workload idle (5s settle + {args.idle_seconds}s idle)...", flush=True)
        report["idle_after_workloads"] = run_idle_on(r, 5, args.idle_seconds)
    finally:
        r.close()

    # 4. Measure 4 additional launches for 5-launch startup median
    print("Measuring startup across 4 more launches...", flush=True)
    for _ in range(4):
        lr = IslandRunner(profile_exe, profile=True, stdin_mode=True, liquid=args.liquid)
        try:
            report["launches_ms"].append(round(lr.launch_ms, 2))
        finally:
            lr.close()
        sleep(0.2)
    report["launch_median_ms"] = round(statistics.median(report["launches_ms"]), 2)
    save_report(report, args.output)


if __name__ == "__main__":
    main()
