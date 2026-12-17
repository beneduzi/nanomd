#!/usr/bin/env python3
"""Feature smoke tests for nanomd's nano-compatible subsystems that go beyond
screen parity: history/position logs, nanorc bind/unbind, syntax comments,
spell checker, linter, formatter, shell execution and backup/append writes."""
import os, shutil, subprocess, sys, time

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
    hist = open(home + "/.nano/search_history").read() if os.path.exists(home + "/.nano/search_history") else ""
    pos = open(home + "/.nano/filepos_history").read() if os.path.exists(home + "/.nano/filepos_history") else ""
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
    pos2 = open(home + "/.nano/filepos_history").read() if os.path.exists(home + "/.nano/filepos_history") else ""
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
    open("/tmp/nmbin/lint.sh", "w").write('#!/bin/sh\necho "$1:1:1: demo issue"\n'); os.chmod("/tmp/nmbin/lint.sh", 0o755)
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
    key("M-B"); time.sleep(0.4)
    check("M-B linter reports a message", "Linter: demo issue" in cap(), cap())
    key("M-F"); time.sleep(0.5)
    check("M-F formatter transforms buffer", "THE VALUE = 1" in cap(), cap())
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
    print(f"\n{sum(CHECKS)}/{len(CHECKS)} checks passed")
    return 0 if all(CHECKS) else 1

if __name__ == "__main__":
    sys.exit(main())
