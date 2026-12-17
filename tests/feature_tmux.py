#!/usr/bin/env python3
"""Feature smoke tests for nanomd's nano-compatible subsystems that go beyond
screen parity: history/position logs, nanorc bind/unbind, syntax comments,
spell checker, linter, formatter, shell execution and backup/append writes."""
import os, shutil, signal, subprocess, sys, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BIN = os.path.join(ROOT, "target", "debug", "nanomd")
S = "nanomd_feature"
CHECKS = []

def tmux(*a):
    return subprocess.run(["tmux", *a], capture_output=True, text=True).stdout

def start(cmd, cols=80, rows=16):
    tmux("kill-session", "-t", S)
    tmux("new-session", "-d", "-s", S, "-x", str(cols), "-y", str(rows), f"cd /tmp && {cmd}")
    time.sleep(0.4)

def cap():
    return tmux("capture-pane", "-t", S, "-p")

def key(k, d=0.2):
    tmux("send-keys", "-t", S, k); time.sleep(d)

def typ(t, d=0.08, enter=True):
    tmux("send-keys", "-t", S, "-l", t); time.sleep(d)
    if enter:
        tmux("send-keys", "-t", S, "Enter"); time.sleep(d)

def alive():
    return subprocess.run(["tmux", "has-session", "-t", S], capture_output=True).returncode == 0

def stop():
    tmux("kill-session", "-t", S)

def check(name, cond, extra=""):
    CHECKS.append(bool(cond))
    print(("PASS " if cond else "FAIL ") + name + ((" :: " + str(extra)[:700]) if (extra and not cond) else ""))

def main():
    if not os.path.exists(BIN):
        print("build nanomd first"); return 2
    # ---------- historylog + positionlog ----------
    home = "/tmp/nmhome_feat"
    shutil.rmtree(home, ignore_errors=True); os.makedirs(home)
    open(home + "/.nanorc", "w").write("set historylog\nset positionlog\n")
    open("/tmp/nmfeat.txt", "w").write("alpha beta\nsecond line here\nthird\n")
    start(f"HOME={home} {BIN} -f {home}/.nanorc /tmp/nmfeat.txt")
    key("Down"); key("Right"); key("Right"); key("Right")
    key("C-w"); typ("beta"); time.sleep(0.2)
    key("C-x"); time.sleep(0.25)
    check("clean exit after history/position session", not alive(), cap())
    state = home + "/.local/share/nano"
    hist = open(state + "/search_history").read() if os.path.exists(state + "/search_history") else ""
    pos = open(state + "/filepos_history").read() if os.path.exists(state + "/filepos_history") else ""
    check("search history saved", "beta" in hist, hist)
    check("position history saved (search result beta is line 1 col 7)", "/tmp/nmfeat.txt 1 7" in pos, pos)
    # reopen: position restored; then move and exit again to check second position
    start(f"HOME={home} {BIN} -f {home}/.nanorc /tmp/nmfeat.txt")
    tmux("send-keys", "-t", S, "-l", "X"); time.sleep(0.25)
    lines = cap().splitlines()
    check("cursor position restored (typed X before beta)", lines[1].startswith("alpha Xbeta"), lines[1:3])
    key("M-u")
    key("Down"); key("End"); key("C-w"); key("Up"); key("Enter"); time.sleep(0.25)
    check("search history recalled with Up", "second line here" in cap())
    key("C-x"); time.sleep(0.25)
    # after searching "beta" from line 2 end, wraps to line 1; then move to line 2 via Down? verify position saved again
    pos2 = open(state + "/filepos_history").read() if os.path.exists(state + "/filepos_history") else ""
    check("second session updated position history", "/tmp/nmfeat.txt" in pos2 and (" 1 7" in pos2 or " 2 " in pos2), pos2)
    # ---------- custom bind/unbind ----------
    rc = "/tmp/nmfeat.rc"
    open(rc, "w").write("bind M-9 wordcount main\nunbind M-j main\n")
    open("/tmp/nmfeat.txt", "w").write("one two three\n")
    start(f"{BIN} -f {rc} /tmp/nmfeat.txt")
    key("M-9"); time.sleep(0.2)
    check("nanorc bind M-9 to wordcount", "1 line,  3 words,  14 characters" in cap(), cap())
    key("M-j"); time.sleep(0.2)
    check("nanorc unbind M-j is a no-op", "one two three" in cap() and "Modified" not in cap().splitlines()[0], cap())
    key("C-z") if False else None
    stop()
    # ---------- syntax comment, spell, linter, formatter ----------
    os.makedirs("/tmp/nmbin", exist_ok=True)
    open("/tmp/nmbin/fmt.sh", "w").write("#!/bin/sh\ntr a-z A-Z\n"); os.chmod("/tmp/nmbin/fmt.sh", 0o755)
    open("/tmp/nmbin/lint.sh", "w").write('#!/bin/sh\necho "$1:1:1: demo issue"\necho "$1:2:3: second issue"\n'); os.chmod("/tmp/nmbin/lint.sh", 0o755)
    open("/tmp/nmbin/spell.sh", "w").write('#!/bin/sh\nsed -i "s/teh/the/g" "$1"\n'); os.chmod("/tmp/nmbin/spell.sh", 0o755)
    open("/tmp/nmfeat.rc", "w").write(
        'include "/usr/share/nano/python.nanorc"\n'
        'set speller "/tmp/nmbin/spell.sh"\n'
        'extendsyntax python formatter "/tmp/nmbin/fmt.sh"\n'
        'extendsyntax python linter "/tmp/nmbin/lint.sh"\n'
    )
    open("/tmp/nmfeat.py", "w").write("teh value = 1\nprint(value)\n")
    start(f"{BIN} -f /tmp/nmfeat.rc /tmp/nmfeat.py")
    key("M-3"); time.sleep(0.2)
    check("M-3 comments python line", cap().splitlines()[1].startswith("# teh value"), cap())
    key("M-u"); time.sleep(0.15)
    key("F12"); time.sleep(0.4)
    check("F12 spell check via configured speller", "the value = 1" in cap(), cap())
    key("C-t"); key("C-y"); time.sleep(0.4)
    linter_screen = cap()
    check("linter mode reports first message", "Linting --" in linter_screen and "[ demo issue ]" in linter_screen, linter_screen)
    key("PageDown"); time.sleep(0.3)
    check("linter cycles to next message with PageDown", "[ second issue ]" in cap(), cap())
    key("PageUp"); time.sleep(0.3)
    check("linter cycles back with PageUp", "[ demo issue ]" in cap(), cap())
    key("C-x"); time.sleep(0.2)
    key("C-t"); key("C-o"); time.sleep(0.5)
    check("formatter via Execute menu transforms buffer", "THE VALUE = 1" in cap(), cap())
    stop()
    # ---------- execute command + pipe region ----------
    open("/tmp/nmfeat.txt", "w").write("hello world\n")
    start(f"{BIN} -I /tmp/nmfeat.txt")
    key("C-6"); key("C-Right"); key("C-t"); key("M-\\")
    typ("tr a-z A-Z"); time.sleep(0.4)
    check("execute + pipe region uppercases selection", "HELLO world" in cap(), cap())
    stop()
    open("/tmp/nmfeat.txt", "w").write("hello\n")
    start(f"{BIN} -I /tmp/nmfeat.txt")
    key("C-t"); typ("printf 'from shell\\n'"); time.sleep(0.4)
    check("execute inserts command output at cursor", "from shell" in cap().splitlines()[1], cap())
    stop()
    # ---------- backup + append writeout ----------
    shutil.rmtree("/tmp/nm_write", ignore_errors=True); os.makedirs("/tmp/nm_write")
    open("/tmp/nm_write/f.txt", "w").write("first\n")
    open("/tmp/nm_write/rc", "w").write("set backup\n")
    start(f"cd /tmp/nm_write && {BIN} -f /tmp/nm_write/rc f.txt")
    typ("X", enter=False); key("C-o"); key("Enter"); time.sleep(0.3)
    check("writeout with backup creates f.txt~", os.path.exists("/tmp/nm_write/f.txt~"), os.listdir("/tmp/nm_write"))
    check("saved file contains modification", open("/tmp/nm_write/f.txt").read().startswith("Xfirst"), open("/tmp/nm_write/f.txt").read())
    key("C-x"); time.sleep(0.2)
    # append via prompt: open f.txt, C-o, enable append (clears input), type f.txt, Enter
    start(f"cd /tmp/nm_write && {BIN} -I f.txt")
    key("C-o"); key("M-a"); typ("f.txt"); time.sleep(0.35)
    check("append writeout appends buffer to existing file", open("/tmp/nm_write/f.txt").read() == "Xfirst\nXfirst\n", open("/tmp/nm_write/f.txt").read())
    stop()
    # ---------- backup timestamp preservation ----------
    old_time = 1000000000.0
    open("/tmp/nm_write/f.txt", "w").write("first\n")
    os.utime("/tmp/nm_write/f.txt", (old_time, old_time))
    start(f"cd /tmp/nm_write && {BIN} -I -B f.txt")
    typ("Y", enter=False); key("C-o"); key("Enter"); time.sleep(0.3)
    bk_ok = os.path.exists("/tmp/nm_write/f.txt~") and abs(os.stat("/tmp/nm_write/f.txt~").st_mtime - old_time) < 1
    check("backup preserves timestamps", bk_ok, os.stat("/tmp/nm_write/f.txt~").st_mtime if os.path.exists("/tmp/nm_write/f.txt~") else "missing")
    stop()
    # ---------- anchors with positionlog ----------
    home2 = "/tmp/nmhome_anchor"
    shutil.rmtree(home2, ignore_errors=True); os.makedirs(home2)
    open(home2 + "/.nanorc", "w").write("set positionlog\n")
    open("/tmp/nmanchor.txt", "w").write("one\ntwo\nthree\n")
    start(f"HOME={home2} {BIN} -f {home2}/.nanorc /tmp/nmanchor.txt")
    key("Down"); tmux("send-keys", "-t", S, "M-\""); time.sleep(0.2)
    key("Down"); key("C-x"); time.sleep(0.25)
    posfile = home2 + "/.local/share/nano/filepos_history"
    pos_txt = open(posfile).read() if os.path.exists(posfile) else ""
    check("anchors saved in position history", pos_txt.startswith("2 ") and "/tmp/nmanchor.txt" in pos_txt, pos_txt)
    start(f"HOME={home2} {BIN} -f {home2}/.nanorc --minibar /tmp/nmanchor.txt")
    key("Up"); time.sleep(0.2)
    check("anchor restored on reopen", "\u2020" in cap(), cap())
    key("C-x"); time.sleep(0.2); stop()
    # ---------- exit codes on discard ----------
    def exit_code_for(keys):
        script = f"cd /tmp && {BIN} -I /tmp/nmfeat_exit.txt; echo $? > /tmp/nmfeat_exit.code"
        open("/tmp/nmfeat_exit.txt", "w").write("alpha\n")
        try: os.remove("/tmp/nmfeat_exit.code")
        except OSError: pass
        tmux("kill-session", "-t", S)
        tmux("new-session", "-d", "-s", S, "-x", "80", "-y", "16", f"sh -c '{script}'")
        time.sleep(0.4)
        for k in keys:
            tmux("send-keys", "-t", S, k); time.sleep(0.15)
        time.sleep(0.3)
        code = open("/tmp/nmfeat_exit.code").read().strip() if os.path.exists("/tmp/nmfeat_exit.code") else "alive"
        stop()
        return code
    check("^O^Q exits with status 2", exit_code_for(["C-o", "C-q"]) == "2")
    check("^X^Q exits with status 2", exit_code_for(["X", "C-x", "C-q"]) == "2")
    # ---------- modern bindings from nanorc + string bind ----------
    open("/tmp/nmfeat_modern.rc", "w").write('set modernbindings\nbind M-9 "hello " main\n')
    open("/tmp/nmfeat_modern.txt", "w").write("one\n")
    start(f"{BIN} -f /tmp/nmfeat_modern.rc /tmp/nmfeat_modern.txt")
    key("M-9"); time.sleep(0.2)
    scr = cap()
    check("string bind inserts literal text", scr.splitlines()[1].startswith("hello one"), scr)
    check("set modernbindings activates modern footer", "^H Help" in scr and "^Q Exit" in scr, scr)
    key("C-z"); time.sleep(0.2)
    check("modern ^Z undoes", cap().splitlines()[1].startswith("one"), cap())
    stop()
    # ---------- CLI new options ----------
    out = subprocess.run([BIN, "-f", "/etc/nanorc", "-z"], capture_output=True, text=True).stdout
    check("--listsyntaxes lists available syntaxes", out.startswith("Available syntaxes:") and " python " in out, out[:200])
    open("/tmp/nmfeat_colon.txt", "w").write("one\ntwo\nthree\n")
    start(f"{BIN} -I -@ /tmp/nmfeat_colon.txt:2")
    tmux("send-keys", "-t", S, "-l", "X"); time.sleep(0.2)
    check("--colonparsing opens filename:linenumber", cap().splitlines()[2].startswith("Xtwo"), cap())
    stop()
    # ---------- mouse clicks on bottom shortcut lines ----------
    open("/tmp/nmfeat_mouse.txt", "w").write("alpha beta\ngamma\n")
    start(f"{BIN} -I -m /tmp/nmfeat_mouse.txt")
    pane_h = int(tmux("display-message", "-p", "-t", S, "#{pane_height}").strip() or "15")
    help_y1 = pane_h - 2
    help_y2 = pane_h - 1
    def sgr_click(col0, row0):
        seq = f"\x1b[<0;{col0 + 1};{row0 + 1}M"
        tmux("send-keys", "-t", S, "-l", seq)
        time.sleep(0.25)
    # Main menu: row 1 cell 3 is ^K Cut (13 cols per item at 80 columns)
    sgr_click(40, help_y1)
    lines = cap().splitlines()
    check("mouse click on main footer invokes shortcut (Cut)", lines[1].startswith("gamma"), cap())
    # Open search prompt, click "M-B Backwards" (cell 2 of row 1, 20 cols per item)
    key("C-w")
    sgr_click(42, help_y1)
    check("mouse click on prompt footer toggles shortcut (Backwards)", "Search [Backwards]:" in cap(), cap())
    # Click Cancel (cell 0 of row 2) to leave the prompt
    sgr_click(1, help_y2)
    check("mouse click on prompt Cancel closes prompt", "Search " not in cap(), cap())
    stop()
    # ---------- emergency .save on fatal signals ----------
    def emergency_case(sig, expect_text):
        d = "/tmp/nm_emerg"
        shutil.rmtree(d, ignore_errors=True); os.makedirs(d)
        open(d + "/f.txt", "w").write("alpha\n")
        errf = d + "/err"; codef = d + "/code"
        tmux("kill-session", "-t", S)
        script = f"cd {d} && {BIN} -I f.txt 2>{errf}; echo $? > {codef}"
        subprocess.run(["tmux", "new-session", "-d", "-s", S, "-x", "80", "-y", "16", script])
        time.sleep(0.4)
        tmux("send-keys", "-t", S, "-l", "X"); time.sleep(0.2)
        pane_pid = tmux("list-panes", "-t", S, "-F", "#{pane_pid}").strip()
        kids = subprocess.run(["pgrep", "-P", pane_pid], capture_output=True, text=True).stdout.split()
        target = None
        for pid in kids:
            try:
                cmd = open(f"/proc/{pid}/cmdline", "rb").read()
            except OSError:
                continue
            if b"nanomd" in cmd:
                target = pid
        if target:
            os.kill(int(target), sig)
        time.sleep(0.5)
        stop()
        save = d + "/f.txt.save"
        ok = os.path.exists(save)
        content = open(save).read() if ok else ""
        mode = (os.stat(save).st_mode & 0o777) if ok else 0
        err = open(errf).read() if os.path.exists(errf) else ""
        code = open(codef).read().strip() if os.path.exists(codef) else ""
        return ok and content == "Xalpha\n" and mode == 0o600 and expect_text in err and code == "1", (content, oct(mode), err, code)
    ok, dbg = emergency_case(signal.SIGTERM, "Received SIGHUP or SIGTERM")
    check("SIGTERM writes 0600 .save with buffer and exits 1", ok, dbg)
    ok, dbg = emergency_case(signal.SIGHUP, "Received SIGHUP or SIGTERM")
    check("SIGHUP writes .save and exits 1", ok, dbg)
    ok, dbg = emergency_case(signal.SIGABRT, "Sorry! Nano crashed!  Code: 6.")
    check("SIGABRT crash handler writes .save", ok, dbg)
    ok, dbg = emergency_case(signal.SIGSEGV, "Sorry! Nano crashed!  Code: 11.")
    check("SIGSEGV crash handler writes .save", ok, dbg)
    # collision appends .save.1
    d = "/tmp/nm_emerg"
    shutil.rmtree(d, ignore_errors=True); os.makedirs(d)
    open(d + "/f.txt", "w").write("alpha\n")
    open(d + "/f.txt.save", "w").write("old\n")
    tmux("kill-session", "-t", S)
    script = f"cd {d} && {BIN} -I f.txt 2>/dev/null; true"
    subprocess.run(["tmux", "new-session", "-d", "-s", S, "-x", "80", "-y", "16", script])
    time.sleep(0.4)
    tmux("send-keys", "-t", S, "-l", "Y"); time.sleep(0.2)
    pane_pid = tmux("list-panes", "-t", S, "-F", "#{pane_pid}").strip()
    kids = subprocess.run(["pgrep", "-P", pane_pid], capture_output=True, text=True).stdout.split()
    for pid in kids:
        try:
            if b"nanomd" in open(f"/proc/{pid}/cmdline", "rb").read():
                os.kill(int(pid), signal.SIGTERM)
        except OSError:
            pass
    time.sleep(0.5); stop()
    check("existing .save is not overwritten (uses .save.1)",
          os.path.exists(d + "/f.txt.save.1") and open(d + "/f.txt.save").read() == "old\n" and open(d + "/f.txt.save.1").read() == "Yalpha\n",
          os.listdir(d))
    print(f"\n{sum(CHECKS)}/{len(CHECKS)} checks passed")
    return 0 if all(CHECKS) else 1

if __name__ == "__main__":
    sys.exit(main())
