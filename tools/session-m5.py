"""Release acceptance on Windows. Use only with the silent M5 fixtures.
Run from the workspace root. No input is sent to the user's own editor/player.
"""

import argparse
import ast
import ctypes as c
from ctypes import wintypes as w
import hashlib
import json
import os
from pathlib import Path
import queue
import re
import subprocess as sp
import tempfile
import threading
import time

import psutil
import win32api as api
import win32con as k
import win32gui as gui
import win32process

u = c.WinDLL("user32", use_last_error=True)
u.SetProcessDpiAwarenessContext(c.c_void_p(-4))
target = Path("target").resolve()
tools = Path(__file__).resolve().parent
now = time.perf_counter
epoch = now()
app = player = browser = reader = None
hw = ed = chrome = 0
origin = gui.GetForegroundWindow()
messages = queue.Queue()
evidence = None


def log(event, **values):
    item = dict(event=event, s=round(now() - epoch, 3), **values)
    print(json.dumps(item), file=evidence, flush=True)
    if event != "sample":
        print(item, flush=True)


def wait(test, seconds=4):
    end = now() + seconds
    while now() < end:
        result = test()
        if result:
            return result
        rest(0.02)
    return None


def rest(duration):
    end = now() + duration
    while now() < end:
        gui.PumpWaitingMessages()
        time.sleep(min(0.015, max(0, end - now())))


def pid(h):
    return win32process.GetWindowThreadProcessId(h)[1] if h and gui.IsWindow(h) else 0


def find(cl, process):
    h = 0
    while True:
        h = u.FindWindowExW(0, h, cl, None)
        if not h or (pid(h) == process.pid and gui.IsWindowVisible(h)):
            return h


def pipe(args, **kw):
    return sp.Popen(
        args,
        stdin=sp.PIPE,
        stdout=sp.PIPE,
        text=True,
        bufsize=1,
        creationflags=sp.CREATE_NO_WINDOW,
        **kw,
    )


def command(process, cmd):
    process.stdin.write(cmd + "\n")
    process.stdin.flush()


def ui():
    command(reader, "read")
    line = reader.stdout.readline()
    return json.loads(line) if line else {}


def state():
    return ui().get("track", "")


def check_buttons():
    return {item["name"]: item["enabled"] for item in ui().get("buttons", [])}


def sample_player():
    command(player, "sample")
    while True:
        msg = messages.get(timeout=3)
        if msg.startswith("sample "):
            _, playing, ms = msg.split()
            return playing == "true", int(ms)


def selected():
    command(player, "report")
    while True:
        line = messages.get(timeout=3)
        if line.startswith("selected ") or line == "no selection":
            return line


def size():
    left, t, r, b = gui.GetWindowRect(hw)
    return r - left, b - t


def own(msg, wp, lp):
    if not hw or pid(hw) != app.pid:
        raise RuntimeError("Island process no longer present")
    gui.PostMessage(hw, msg, wp, lp)


def click_local(x, y):
    assert gui.IsWindowVisible(hw) and pid(hw) == app.pid
    px = round(x * scale) | (round(y * scale) << 16)
    own(513, 1, px)
    own(514, 0, px)


def physical(h, x, y):
    expected = app.pid if h == hw else browser.pid if h == chrome else os.getpid()

    def safe():
        return (
            pid(h) == expected and gui.GetAncestor(gui.WindowFromPoint((x, y)), 2) == h
        )

    if not safe():
        return False
    saved = gui.GetCursorPos()
    try:
        u.SetCursorPos(x, y)
        rest(0.045)
        if not safe() or gui.GetCursorPos() != (x, y):
            return False
        u.mouse_event(2, 0, 0, 0, 0)
        u.mouse_event(4, 0, 0, 0, 0)
        return True
    finally:
        if gui.GetCursorPos() == (x, y):
            u.SetCursorPos(*saved)


def activate(h, click=True):
    if not h:
        return False
    try:
        gui.SetForegroundWindow(h)
    except gui.error:
        pass
    if gui.GetForegroundWindow() != h:
        current = gui.GetForegroundWindow()
        this_tid = c.windll.kernel32.GetCurrentThreadId()
        target_tid = (
            win32process.GetWindowThreadProcessId(current)[0] if current else 0
        )
        attached = False
        if target_tid and target_tid != this_tid:
            attached = bool(u.AttachThreadInput(target_tid, this_tid, True))
        try:
            try:
                gui.BringWindowToTop(h)
            except gui.error:
                pass
            try:
                gui.SetForegroundWindow(h)
            except gui.error:
                pass
            if (
                gui.GetForegroundWindow() == h
                and win32process.GetWindowThreadProcessId(h)[0] == this_tid
            ):
                try:
                    gui.SetFocus(h)
                except gui.error:
                    pass
        finally:
            if attached:
                u.AttachThreadInput(target_tid, this_tid, False)
    if click and gui.GetForegroundWindow() != h:
        gui.SetWindowPos(h, -1, 0, 0, 0, 0, 3)
        rest(0.06)
        left, t, r, b = gui.GetWindowRect(h)
        physical(h, left + 85, t + 110)
        gui.SetWindowPos(h, -2, 0, 0, 0, 0, 3)
    rest(0.10)
    return gui.GetForegroundWindow() == h


def panel(expand):
    if (size()[0] == round(372 * scale)) != expand:
        click_local(16, 16)
    rest(0.32)
    return (size()[0] == round(372 * scale)) == expand


def owner_focus():
    return gui.GetForegroundWindow() == ed and gui.GetFocus() == ed


def insert(chunk):
    assert pid(ed) == os.getpid()
    gui.SendMessage(ed, k.EM_REPLACESEL, 1, chunk)


def editor_text():
    # The pywin32 title helper truncated the original 9,018-character run to
    # 511 characters. Size the buffer from the native edit control instead.
    assert pid(ed) == os.getpid() and gui.GetClassName(ed).lower() == "edit"
    length = gui.SendMessage(ed, k.WM_GETTEXTLENGTH, 0, 0)
    text = c.create_unicode_buffer(length + 1)
    copied = u.SendMessageW(ed, k.WM_GETTEXT, len(text), c.byref(text))
    if copied != length:
        raise RuntimeError("Incomplete editor read")
    return text.value


def caret():
    point = gui.SendMessage(ed, k.EM_GETSEL, 0, 0)
    return point & 65535, (point >> 16) & 65535


def media_click(label, x, y):
    # Only the fixture can be acted upon. Never send global media keys.
    title = state()
    if title not in ("Desktop A", "Desktop B") or selected() != "selected " + title:
        log("control skipped", label=label, reason="test player is not selected")
        return False
    old = caret()
    before = owner_focus()
    left, t, _, _ = gui.GetWindowRect(hw)
    done = physical(hw, left + round(x * scale), t + round(y * scale))
    rest(0.16)
    log(
        "pointer",
        action=label,
        sent=done,
        active_before=before,
        active_after=owner_focus(),
        unchanged=caret() == old,
    )
    return done


def fixture_window():
    windows = []

    def match(h, _):
        if (
            pid(h) == browser.pid
            and gui.IsWindowVisible(h)
            and gui.GetClassName(h) == "Chrome_WidgetWin_1"
            and gui.GetWindowText(h).startswith(("M5 Tab One", "M5 Second", "M5 Video"))
        ):
            windows.append(h)
        return True

    gui.EnumWindows(match, None)
    return windows[0] if windows else 0


def browser_start(profile):
    global browser, chrome
    page = profile / "m5-tab.html"
    page.write_text("<title>M5 Tab One</title><h1>Local tab one</h1>", encoding="utf-8")
    movie = profile / "m5-video.html"
    movie.write_text(
        """<title>M5 Video</title>
    <style>body{margin:0}video{width:100vw;height:100vh;background:#112133}</style>
    <video autoplay loop src='"""
        + (target / "m5-browser.mp4").as_uri()
        + """'></video>
    <script>
    const v=document.querySelector('video');
    const m=navigator.mediaSession;
    m.metadata=new MediaMetadata({title:'Browser Test',artist:'INV special test'});
    m.setActionHandler('play',()=>v.play());
    m.setActionHandler('pause',()=>v.pause());
    v.onplay=()=>{document.title='M5 Video playing';m.playbackState='playing'};
    v.onpause=()=>{document.title='M5 Video paused';m.playbackState='paused'};
    v.onclick=()=>!document.fullscreenElement?v.requestFullscreen():document.exitFullscreen();
    </script>""",
        encoding="utf-8",
    )
    browser = sp.Popen(
        [
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            "--user-data-dir=" + str(profile / "browser"),
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-background-networking",
            "--disable-search-engine-choice-screen",
            "--disable-backgrounding-occluded-windows",
            "--disable-renderer-backgrounding",
            "--disable-background-timer-throttling",
            "--autoplay-policy=no-user-gesture-required",
            "--start-maximized",
            "--new-window",
            page.as_uri(),
            movie.as_uri(),
        ]
    )
    chrome = wait(fixture_window, 6)
    if not chrome:
        log("browser unavailable")
        return
    rest(1)
    gui.ShowWindow(chrome, k.SW_MAXIMIZE)
    if not activate(chrome):
        log("browser foreground unavailable")
        return
    if "M5 Tab One" in gui.GetWindowText(chrome):
        physical(chrome, 520, 18)
        rest(0.35)
    playing = bool(wait(lambda: "M5 Video playing" in gui.GetWindowText(chrome), 3))
    log(
        "browser",
        playing=playing,
        selected=bool(wait(lambda: state() == "Browser Test", 2)),
    )
    if playing and gui.GetForegroundWindow() == chrome:
        physical(chrome, 650, 475)
        hidden = bool(wait(lambda: not gui.IsWindowVisible(hw), 2))
        rest(0.4)
        clickthrough = (
            gui.GetAncestor(gui.WindowFromPoint((screen // 2, 22)), 2) == chrome
        )
        if hidden or gui.GetWindowRect(chrome) == (0, 0, screen, u.GetSystemMetrics(1)):
            physical(chrome, 650, 475)
        restored = bool(wait(lambda: gui.IsWindowVisible(hw), 3))
        log("fullscreen", hidden=hidden, hit_chrome=clickthrough, restored=restored)
        rest(0.6)


def switch_tabs():
    global chrome, browser
    profile = skin.parents[3]
    page = profile / "m5-tab.html"
    video = profile / "m5-second.html"
    video.write_text("<title>M5 Second</title><h1>Local tab two</h1>", encoding="utf-8")
    browser = sp.Popen(
        [
            r"C:\Program Files\Google\Chrome\Application\chrome.exe",
            "--user-data-dir=" + str(profile / f"tabs-{os.getpid()}"),
            "--no-first-run",
            "--no-default-browser-check",
            "--disable-background-networking",
            "--disable-search-engine-choice-screen",
            "--start-maximized",
            "--new-window",
            page.as_uri(),
            video.as_uri(),
        ]
    )
    chrome = wait(fixture_window, 6)
    rest(0.4)
    if not chrome or pid(chrome) != browser.pid:
        log(
            "tabs unavailable",
            window=bool(chrome),
            owned=bool(chrome and pid(chrome) == browser.pid),
        )
        return
    gui.ShowWindow(chrome, k.SW_MAXIMIZE)
    rest(0.6)
    # Require an actual foreground browser and the pill above its tab strip.
    if pid(chrome) != browser.pid or pid(hw) != app.pid:
        return
    cloaked = w.DWORD()
    c.windll.dwmapi.DwmGetWindowAttribute(
        chrome, 14, c.byref(cloaked), c.sizeof(cloaked)
    )
    if cloaked.value or not gui.IsWindowVisible(chrome):
        log("tabs not visible", cloaked=cloaked.value)
        return
    if gui.GetForegroundWindow() != chrome:
        flags = k.SWP_NOMOVE | k.SWP_NOSIZE | k.SWP_NOACTIVATE
        gui.SetWindowPos(chrome, k.HWND_TOPMOST, 0, 0, 0, 0, flags)
        rest(0.15)
        physical(chrome, 350, 300)
        wait(lambda: gui.GetForegroundWindow() == chrome, 0.5)
        if pid(chrome) != browser.pid:
            return
        gui.SetWindowPos(chrome, k.HWND_NOTOPMOST, 0, 0, 0, 0, flags)
    if gui.GetForegroundWindow() != chrome:
        log("tabs unavailable", foreground=False)
        return
    rest(0.15)
    # Move the left corner over the inactive tab. Keep the second click
    # entirely outside the HWND on the formerly active tab.
    first_active = "M5 Tab One" in gui.GetWindowText(chrome)
    current, other = (
        ("M5 Tab One", "M5 Second") if first_active else ("M5 Second", "M5 Tab One")
    )
    target_x, outside_x = (490, 165) if first_active else (120, 510)
    edit_skin(round((target_x + size()[0] / 2 - screen / 2) / scale))
    rest(0.15)
    left, t, r, b = gui.GetWindowRect(hw)
    x, y = left + 2, t + 2

    def tab_under_corner():
        return gui.GetAncestor(gui.WindowFromPoint((x, y)), 2) == chrome

    centre = ((left + r) // 2, (t + b) // 2)
    on_top = gui.WindowFromPoint(centre) == hw
    behind = bool(wait(tab_under_corner, 1))
    corner_owner = pid(gui.WindowFromPoint((x, y)))
    old = gui.GetWindowText(chrome)
    clicked = physical(chrome, x, y) if behind and on_top and current in old else False
    changed = clicked and bool(wait(lambda: other in gui.GetWindowText(chrome), 1))
    outside = physical(chrome, outside_x, 18) if changed else False
    returned = outside and bool(wait(lambda: current in gui.GetWindowText(chrome), 1))
    log(
        "tabs",
        corner=[x, y],
        outside=[outside_x, 18],
        active_second="M5 Second" in old,
        centre_before=on_top,
        centred_hit=gui.WindowFromPoint(centre) == hw,
        window=gui.GetWindowRect(chrome) if pid(chrome) == browser.pid else None,
        hit_chrome=behind,
        corner_is_island=corner_owner == app.pid,
        corner_is_browser_process=corner_owner == browser.pid,
        chrome_foreground=gui.GetForegroundWindow() == chrome,
        corner_clicked=clicked,
        changed=changed,
        outside_clicked=outside,
        returned=returned,
    )


def close_browser():
    if not browser or browser.poll() is not None:
        return
    if chrome and pid(chrome) == browser.pid:
        gui.PostMessage(chrome, 16, 0, 0)
        wait(lambda: browser.poll() is not None, 4)
    if browser.poll() is None:
        browser.terminate()
        browser.wait(timeout=5)


def prepare_player():
    global player
    player = pipe(
        [
            str(target / "release/examples/session.exe"),
            str(target / "m5-cover.png"),
            str(target / "m5-a.mp4"),
            str(target / "m5-b.mp4"),
        ]
    )

    def read_output():
        for line in player.stdout:
            messages.put(line.strip())

    threading.Thread(target=read_output, daemon=True).start()
    if messages.get(timeout=5) != "ready":
        raise RuntimeError("Test player failed")
    new = bool(wait(lambda: state() == "Desktop A", 2))
    log("desktop selected", success=new)


def menu(key):
    if owner_focus():
        u.AllowSetForegroundWindow(app.pid)
    own(32769, 260 * 65537, 123)
    h = wait(lambda: find("#32768", app), 2)
    if not h:
        return False
    m = u.SendMessageW(h, 0x1E1, 0, 0)
    texts = []
    for index in range(u.GetMenuItemCount(m)):
        buf = c.create_unicode_buffer(200)
        u.GetMenuStringW(m, index, buf, 200, 1024)
        texts.append(buf.value)
    if pid(h) == app.pid:
        gui.PostMessage(h, 258, ord(key), 0)
        wait(lambda: not gui.IsWindow(h) or not gui.IsWindowVisible(h), 2)
    return any("layout.radius" in line or "Line " in line for line in texts)


def tray_visible():
    class Icon(c.Structure):
        _fields_ = [
            ("cbSize", w.DWORD),
            ("hWnd", w.HWND),
            ("uID", w.UINT),
            ("guid", c.c_ubyte * 16),
        ]

    ident = Icon(c.sizeof(Icon), hw, 1)
    r = w.RECT()
    return c.windll.shell32.Shell_NotifyIconGetRect(c.byref(ident), c.byref(r)) == 0


def report(event, **extra):
    snapshot = ui()
    playing, position = sample_player()
    log(
        event,
        track=snapshot.get("track", ""),
        time=snapshot.get("time", ""),
        playing=playing,
        position_ms=position,
        editor_foreground=owner_focus(),
        caret=caret()[1],
        endpoints=len(psutil.Process(app.pid).net_connections(kind="inet")),
        **extra,
    )


def pixel(x, y):
    left, t, _, _ = gui.GetWindowRect(hw)
    pt = left + round(x * scale), t + round(y * scale)
    if gui.WindowFromPoint(pt) != hw:
        return None
    dc = gui.GetDC(0)
    try:
        n = c.windll.gdi32.GetPixel(dc, *pt)
        return "#{:02X}{:02X}{:02X}".format(n & 255, n >> 8 & 255, n >> 16 & 255)
    finally:
        gui.ReleaseDC(0, dc)


def edit_skin(offset, invalid=False):
    text = re.sub(
        r"offset_x = -?\d+",
        f"offset_x = {offset}",
        original.replace("#090A0C", "#182135"),
    )
    if invalid:
        text = text.replace("radius = 18", "radius = 50")
    begin = now()
    skin.write_text(text, encoding="utf-8")
    if invalid:
        rest(0.5)
    else:

        def applied():
            left, _, r, _ = gui.GetWindowRect(hw)
            return (
                abs((left + r - screen) / 2 - offset * scale) < 2
                and pixel(size()[0] / scale / 2, 4) == "#182135"
            )

        wait(applied, 1.3)
    left, _, r, _ = gui.GetWindowRect(hw)
    log(
        "skin",
        invalid=invalid,
        elapsed_ms=round((now() - begin) * 1000, 1),
        requested_dip=offset,
        actual_px=(left + r - screen) / 2,
        background=pixel(size()[0] / scale / 2, 4),
    )


def keyboard():
    menu("k")
    rest(0.35)

    def focused():
        return next((b["name"] for b in ui().get("buttons", []) if b["focus"]), None)

    steps = []

    def step(name, key):
        for i in range(6):
            if gui.GetForegroundWindow() != hw:
                return False
            current = focused()
            if not current:
                return False
            steps.append(current)
            if current == name:
                if name in (
                    "Previous track",
                    "Next track",
                    "Play media",
                    "Pause media",
                ):
                    if selected() != "selected " + state() or state() not in (
                        "Desktop A",
                        "Desktop B",
                    ):
                        return False
                own(k.WM_KEYDOWN, key, 1)
                rest(0.2)
                return True
            own(k.WM_KEYDOWN, k.VK_TAB, 1)
            rest(0.09)
        return False

    if state() == "Desktop A" and selected() == "selected Desktop A":
        before = focused()
        outline = [pixel(x, 40) for x in range(264, 269)]
        forward = step("Next track", k.VK_RETURN)
        next_ok = bool(forward and wait(lambda: state() == "Desktop B", 1.5))
        back = next_ok and step("Previous track", k.VK_SPACE)
        prev_ok = bool(back and wait(lambda: state() == "Desktop A", 1.5))
        log(
            "keyboard media",
            focused=before,
            outline=outline,
            next=next_ok,
            previous=prev_ok,
        )
    started = step("Start 25 minute focus timer", k.VK_RETURN)
    rest(1.05)
    paused = step("Pause focus timer", k.VK_SPACE)
    first = ui().get("time")
    rest(1.2)
    second = ui().get("time")
    resumed = step("Resume focus timer", k.VK_RETURN)
    rest(1.2)
    third = ui().get("time")
    cancelled = step("Cancel focus timer", k.VK_SPACE)
    buttons = check_buttons()
    own(k.WM_KEYDOWN, k.VK_ESCAPE, 1)
    rest(0.4)
    log(
        "keyboard",
        visited=steps,
        start=started,
        pause=paused,
        paused_times=[first, second],
        resume=resumed,
        resumed_time=third,
        cancel=cancelled,
        after=buttons,
        restored=owner_focus(),
    )


def launcher():
    if not owner_focus() or not panel(True) or not owner_focus():
        log("shortcut skipped")
        return

    def is_flow():
        current = pid(gui.GetForegroundWindow())
        return (
            current
            and psutil.pid_exists(current)
            and psutil.Process(current).name().lower() == "flow.launcher.exe"
        )

    if any(
        p.info["name"] and p.info["name"].lower() == "flow.launcher.exe"
        for p in psutil.process_iter(["name"])
    ):
        for code, flags in [(18, 0), (32, 0), (32, 2), (18, 2)]:
            api.keybd_event(code, 0, flags, 0)
        flow = bool(wait(is_flow, 1.5))
        rest(0.3)
        if flow and is_flow():
            api.keybd_event(27, 0, 0, 0)
            api.keybd_event(27, 0, 2, 0)
        rest(0.45)
        log("launcher", flow=flow, restored=owner_focus())
    panel(False)


def setup(exe, root, smoke):
    global app, hw, ed, scale, reader, screen, skin, original
    if u.FindWindowW("InvIsland", None):
        raise RuntimeError("Existing island detected")
    log(
        "run",
        started=time.strftime("%Y-%m-%dT%H:%M:%S%z"),
        sha256=hashlib.sha256(exe.read_bytes()).hexdigest(),
        smoke=smoke,
        administrator=bool(c.windll.shell32.IsUserAnAdmin()),
    )
    env = dict(os.environ, LOCALAPPDATA=str(root))
    app = sp.Popen([exe], cwd=exe.parent, env=env)
    hw = wait(lambda: find("InvIsland", app))
    if not hw:
        raise RuntimeError("No visible test island")
    scale = u.GetDpiForWindow(hw) / 96
    screen = u.GetSystemMetrics(0)
    reader = pipe(
        [
            "powershell.exe",
            "-NoProfile",
            "-File",
            str(tools / "inspect-m5.ps1"),
            "-ProcessId",
            str(app.pid),
            "-Handle",
            str(hw),
        ]
    )
    ui()
    double = sp.run([exe], cwd=exe.parent, env=env, timeout=4)
    log(
        "duplicate",
        second_exit=double.returncode,
        first_alive=pid(hw) == app.pid,
        second_window=bool(u.FindWindowExW(0, hw, "InvIsland", None)),
        tray=tray_visible(),
        dpi=scale * 96,
    )
    skin = root / "INVIsland/skins/Obsidian/skin.toml"
    original = skin.read_text(encoding="utf-8")
    browser_start(root)
    t = now()
    prepare_player()
    log(
        "browser to desktop",
        elapsed_ms=round(1000 * (now() - t), 1),
        selected=selected(),
        shown=state(),
    )
    rest(0.6)
    if chrome:
        t = now()
        command(player, "pause")
        changed = wait(lambda: state() == "Browser Test", 1.5)
        log(
            "desktop pause",
            elapsed_ms=round(1000 * (now() - t), 1),
            browser=bool(changed),
            selected=selected(),
            shown=state(),
        )
        t = now()
        command(player, "play")
        changed = wait(lambda: state() == "Desktop A", 2)
        log(
            "desktop play",
            elapsed_ms=round(1000 * (now() - t), 1),
            desktop=bool(changed),
            selected=selected(),
            shown=state(),
        )
    close_browser()
    ed = gui.CreateWindowEx(
        0,
        "EDIT",
        "",
        k.WS_OVERLAPPEDWINDOW
        | k.WS_VISIBLE
        | k.ES_MULTILINE
        | k.ES_AUTOVSCROLL
        | k.WS_VSCROLL,
        140,
        350,
        650,
        350,
        0,
        0,
        api.GetModuleHandle(None),
        None,
    )
    gui.ShowWindow(ed, 5)
    activate(ed)
    u.SetFocus(ed)
    gui.SendMessage(ed, k.EM_SETLIMITTEXT, 60000, 0)
    insert("# INV ")
    panel(False)
    command(player, "blank")
    blank = bool(wait(lambda: state() == "Unknown title", 1.5))
    rest(0.25)
    fallback = pixel(19, 18)
    command(player, "cover")
    wait(lambda: state() == "Desktop A")
    rest(0.6)
    log(
        "metadata", blank=blank, placeholder_center=fallback, cover_center=pixel(19, 18)
    )
    saved = gui.GetCursorPos()
    left, top, right, _ = gui.GetWindowRect(hw)
    point = ((left + right) // 2, top + 16)
    if gui.WindowFromPoint(point) == hw:
        u.SetCursorPos(*point)
    hovered = bool(wait(lambda: size()[0] == round(372 * scale), 1))
    log(
        "hover",
        expanded=hovered,
        active=owner_focus(),
        visible=bool(gui.IsWindowVisible(hw)),
        hit=gui.WindowFromPoint(point) == hw,
        rect=gui.GetWindowRect(hw),
    )
    if not hovered:
        panel(True)
    log("buttons", available=check_buttons(), active=owner_focus())
    media_click("pause", 288, 40)
    rest(0.3)
    log("pause", paused=not sample_player()[0], selected=selected())
    if selected() == "selected Desktop A" and "Play media" in check_buttons():
        media_click("play", 288, 40)
    else:
        command(player, "play")
    rest(0.45)
    insert("Island\r\n")
    log(
        "continue typing",
        text_matches=editor_text() == "# INV Island\r\n",
        caret=caret(),
        active=owner_focus(),
        playing=sample_player()[0],
    )
    if gui.GetCursorPos() == point:
        u.SetCursorPos(*saved)
    rest(0.7)
    panel(False)
    menu("m")
    rest(0.5)
    before = size()
    t = now()
    click_local(16, 16)
    expanded = wait(lambda: size()[0] == round(372 * scale), 0.6)
    log(
        "monochrome",
        background=pixel(186, 4),
        compact=before,
        expanded=bool(expanded),
        transition_ms=round((now() - t) * 1000, 1),
    )
    panel(False)
    menu("o")
    rest(0.55)
    log("obsidian", background=pixel(100, 4))
    if not owner_focus():
        activate(ed)
        u.SetFocus(ed)
    keyboard()
    launcher()
    if not owner_focus():
        activate(ed)
        u.SetFocus(ed)
    gui.SendMessage(ed, k.EM_SETSEL, 65535, 65535)
    panel(False)
    edit_skin(46)
    edit_skin(-80, True)
    error = menu("o")
    log("recovery", tray_key=error)
    skin.write_text("schema_version = [", encoding="utf-8")
    rest(0.55)
    background = pixel(105, 4)
    log("bad syntax", tray_line=menu("o"), background=background)
    skin.write_text(original, encoding="utf-8")
    command(player, "cover")
    rest(0.65)
    if not owner_focus():
        activate(ed)
        u.SetFocus(ed)
        gui.SendMessage(ed, k.EM_SETSEL, 65535, 65535)


def start_focus():
    if not panel(True):
        panel(False)
        if not panel(True):
            raise RuntimeError("Cannot open panel")
    y = 109 if size()[1] == round(144 * scale) else 38
    buttons = check_buttons()
    if buttons.get("Cancel focus timer"):
        click_local(313, y)
        rest(0.3)
    if not check_buttons().get("Start 25 minute focus timer"):
        raise RuntimeError("Missing start action")
    begin = now()
    click_local(283, y)
    if not wait(lambda: "Pause focus timer" in check_buttons(), 1):
        raise RuntimeError("Failed to start")
    report("start", elapsed=round(now() - begin, 3))
    panel(False)
    return begin


def tab_trial():
    try:
        switch_tabs()
    finally:
        was_test_window = gui.GetForegroundWindow() == chrome
        close_browser()
        if was_test_window or gui.GetForegroundWindow() == hw:
            activate(ed)
            u.SetFocus(ed)
        # Return to the end after the intentional switch to the browser.
        gui.SendMessage(ed, k.EM_SETSEL, 65535, 65535)
        skin.write_text(original, encoding="utf-8")
        rest(0.6)
    report("return from tabs")


def next_track():
    if not panel(True) or not check_buttons().get("Next track"):
        log("next unavailable")
        panel(False)
        return
    a = pixel(42, 40)
    if not media_click("next", 332, 40):
        if (
            state() == "Desktop A"
            and selected() == "selected Desktop A"
            and check_buttons().get("Next track")
        ):
            click_local(332, 40)
            log("next posted")
    switched = bool(wait(lambda: state() == "Desktop B", 1.5))
    rest(0.5)
    log(
        "track change",
        switched=switched,
        selected=selected(),
        art_before=a,
        art_after=pixel(42, 40),
        buttons=check_buttons(),
    )
    panel(False)
    report("after track change")


def run_check(name, action):
    try:
        action()
    except Exception as exc:
        log("check error", check=name, error=type(exc).__name__)


def coding(root, begin):
    # Message the private native edit control, never simulate global typing.
    # All source comes from this repository. No external window text is read.
    source = (
        (tools / "benchmark-m5.py").read_text(encoding="utf-8").replace("\n", "\r\n")
    )
    expected = "# INV Island\r\n" + source
    in_front = 0
    cursor_matches = 0
    island_in_front = 0
    for step in range(300):
        rest(max(0, begin + step * 5 - now()))
        start, end = (len(source) * i // 300 for i in (step, step + 1))
        in_front += owner_focus()
        island_in_front += gui.GetForegroundWindow() == hw
        insert(source[start:end])
        cursor_matches += caret() == (end + 14, end + 14)
        if step % 6 == 0:
            run_check(
                "sample", lambda: report("sample", elapsed=round(now() - begin, 3))
            )
        if step == 3:
            run_check("tabs", tab_trial)
        if step == 12:
            run_check("track", next_track)
        if step == 48:
            run_check("change", lambda: edit_skin(32))
            run_check("changed", lambda: report("edited during timer"))
        if step == 120:
            run_check("invalid", lambda: edit_skin(-70, True))
            run_check("invalid view", lambda: report("invalid edit retained"))
        if step == 150:
            skin.write_text(original, encoding="utf-8")
            rest(0.6)
            log("repaired", background=pixel(110, 4), active=owner_focus())
    actual = editor_text()
    output = root / "exercise.py"
    output.write_bytes(actual.encode("utf-8"))
    syntax = True
    try:
        ast.parse(actual)
    except SyntaxError:
        syntax = False
    log(
        "code",
        expected_characters=len(expected),
        actual_characters=len(actual),
        exact_text=actual == expected,
        parsed=syntax,
        caret=caret(),
        edits=300,
        caret_ok=cursor_matches,
        foreground_edits=in_front,
        island_foreground_edits=island_in_front,
    )
    rest(max(0, begin + 1499 - now()))


def completion(begin, extend):
    delay = 1500 if extend else 300
    rest(max(0, begin + delay - 1 - now()))
    done = bool(wait(lambda: state() == "Focus complete", 12))
    elapsed = now() - begin
    rest(0.25)
    buttons = check_buttons()
    report(
        "completion",
        elapsed=round(elapsed, 3),
        found=done,
        buttons=buttons,
        size=size(),
    )
    if not done:
        return None
    if extend and buttons.get("Extend focus by 5 minutes"):
        t = now()
        click_local(215, 22)
        click_local(215, 22)
        rest(0.5)
        report("double extend", elapsed=round(now() - t, 3))
        return t
    if buttons.get("Dismiss focus completion"):
        click_local(144 if size()[0] > round(100 * scale) else 60, 22)
        rest(0.5)
        report("done")
    return None


def finish(root):
    # Verify loss of this particular session with a timer still running.
    if not check_buttons().get("Dismiss focus completion"):
        panel(True)
        if check_buttons().get("Start 25 minute focus timer"):
            click_local(283, 109 if size()[1] == round(144 * scale) else 38)
            rest(0.35)
        panel(False)
    command(player, "quit")
    player.wait(timeout=4)
    rest(1.25)
    snapshot = ui()
    log(
        "session closed",
        shown=snapshot.get("track"),
        time=snapshot.get("time"),
        size=size(),
    )
    command(reader, "stop")
    reader.wait(timeout=3)
    menu("x")
    exited = bool(wait(lambda: app.poll() is not None, 3))
    if not exited:
        own(k.WM_CLOSE, 0, 0)
        app.wait(timeout=4)
    rest(0.4)
    files = sorted(
        str(f.relative_to(root / "INVIsland"))
        for f in (root / "INVIsland").rglob("*")
        if f.is_file()
    )
    log(
        "exit",
        tray_exit=exited,
        status=app.returncode,
        window=bool(gui.IsWindow(hw)),
        tray=tray_visible(),
        app_files=files,
        finished=time.strftime("%Y-%m-%dT%H:%M:%S%z"),
    )


def cleanup():
    close_browser()
    for proc in (player, reader, app):
        if not proc or proc.poll() is not None:
            continue
        try:
            if proc == app:
                own(k.WM_CLOSE, 0, 0)
            else:
                command(proc, "quit" if proc == player else "stop")
            proc.wait(timeout=3)
        except (OSError, sp.TimeoutExpired, RuntimeError):
            if proc.poll() is None:
                proc.terminate()
                proc.wait(timeout=3)
    if ed and pid(ed) == os.getpid():
        if owner_focus() and gui.IsWindow(origin):
            try:
                gui.SetForegroundWindow(origin)
            except gui.error:
                pass
        gui.DestroyWindow(ed)


def main():
    global evidence
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("exe", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--smoke", action="store_true")
    args = parser.parse_args()
    with (
        tempfile.TemporaryDirectory(
            dir=target, prefix="m5-session-", ignore_cleanup_errors=True
        ) as directory,
        args.output.open("x", encoding="utf-8") as evidence,
    ):
        root = Path(directory)
        try:
            setup(args.exe.resolve(strict=True), root, args.smoke)
            begin = start_focus()
            if args.smoke:
                tab_trial()
                next_track()
                source = (tools / "benchmark-m5.py").read_text(encoding="utf-8")
                insert(source.replace("\n", "\r\n"))
                actual = editor_text()
                log(
                    "editor read",
                    length=len(actual),
                    exact_text=actual.replace("\r\n", "\n")
                    == "# INV Island\n" + source,
                )
            else:
                coding(root, begin)
                extension = completion(begin, True)
                if extension:
                    for i in range(1, 10):
                        rest(max(0, extension + 30 * i - now()))
                        run_check(
                            "extension",
                            lambda: report(
                                "sample", extension=round(now() - extension, 3)
                            ),
                        )
                    completion(extension, False)
            finish(root)
        finally:
            cleanup()


if __name__ == "__main__":
    main()
