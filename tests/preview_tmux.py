#!/usr/bin/env python3
"""Smoke tests for the nanomd Markdown preview features (tmux based)."""
import os, subprocess, sys, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BIN = os.path.join(ROOT, "target", "debug", "nanomd")
FIX = os.path.join(ROOT, "tests", "fixtures")
SESS = "nanomd_preview"

def tmux(*a):
    return subprocess.run(["tmux", *a], capture_output=True, text=True).stdout

def start(cols=100, rows=34):
    tmux("kill-session", "-t", SESS)
    tmux("new-session", "-d", "-s", SESS, "-x", str(cols), "-y", str(rows), f"NANOMD_IMAGE_PROTOCOL=none {BIN} -I {FIX}/preview.md")
    time.sleep(0.45)

def screen():
    return tmux("capture-pane", "-t", SESS, "-p")

def key(k, delay=0.35):
    tmux("send-keys", "-t", SESS, k)
    time.sleep(delay)

def stop():
    tmux("kill-session", "-t", SESS)

def main():
    if not os.path.exists(BIN):
        print("build nanomd first"); return 2
    ok = True
    def check(name, cond, extra=""):
        nonlocal ok
        print(("PASS " if cond else "FAIL ") + name + ((" :: " + extra) if (extra and not cond) else ""))
        ok = ok and cond
    start()
    s = screen()
    check("editor starts on raw markdown", "# nanomd Preview" in s and "**bold**" in s)
    key("M-1", 0.8)
    s = screen()
    check("preview hides raw markdown heading", "nanomd Preview" in s and "# nanomd Preview" not in s)
    check("preview title shows Preview", "Preview" in s.splitlines()[0])
    check("table uses box drawing", "┌" in s and "┬" in s and "│ Name" in s)
    check("lists and task boxes", "• first item" in s and "☑ done task" in s and "☐ open task" in s, s)
    check("links show URL", "(https://example.com)" in s)
    check("inline math superscript rendered", "²" in s, s)
    # scroll one page: display math and the Mermaid diagram
    key("NPage", 0.5)
    s = screen()
    check("display math fraction rendered", "∫" in s and "─" in s and "3" in s, s)
    check("mermaid diagram rendered as text", "Start" in s and "Check" in s and "Done" in s, s)
    # jump to the end: images and the GitHub HTML subset
    key("End", 0.6)
    s = screen()
    check("image rendered with truecolour half blocks", "▀" in s, s)
    check("HTML kbd/br/sup/sub rendered", "Press Ctrl+C. H₂O and x²." in s and "Line two." in s, s)
    check("HTML details/summary expanded", "▾ More details" in s and "The details body is visible." in s, s)
    check("HTML table rendered", "Tool" in s and "bolt" in s and "7 │" in s, s)
    # cycle image modes: auto -> graphics -> blocks -> off
    key("M-2", 0.5)  # graphics
    s = screen()
    check("cycle image mode to graphics", "Image mode: graphics" in s)
    key("M-2", 0.5)  # blocks
    s = screen()
    check("cycle image mode to blocks", "Image mode: blocks" in s)
    key("M-2", 0.8)  # off
    s = screen()
    check("cycle image mode to off", "Image mode: off" in s)
    check("image becomes placeholder in off mode", "▀" not in s and "[image: demo picture]" in s and "[image: html banner]" in s, s)
    key("M-2", 0.6)  # auto
    s = screen()
    check("cycle back to auto", "Image mode: auto" in s)
    key("q", 0.5)
    s = screen()
    check("q returns to raw editor", "# nanomd Preview" in s and "Preview" not in s.splitlines()[0])
    stop()
    print("ALL PASS" if ok else "SOME FAILED")
    return 0 if ok else 1

if __name__ == "__main__":
    sys.exit(main())
