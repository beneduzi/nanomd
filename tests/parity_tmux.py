#!/usr/bin/env python3
"""PTY/tmux parity tests: drives GNU nano 9.4 and nanomd with identical keys
and compares the resulting terminal screens line by line.

Run:  python3 tests/parity_tmux.py [scenario-name-substring]
Requires: tmux and a GNU nano 9.4+ reference binary.  Set NANOMD_PARITY_NANO
(for example "/path/to/nano-9.4 --ignorercfiles") or install `nano9.4`.
"""
import difflib
import os
import re
import shutil
import subprocess
import sys
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
NANOMD = os.path.join(ROOT, "target", "debug", "nanomd")


def find_reference_nano():
    configured = os.environ.get("NANOMD_PARITY_NANO")
    if configured:
        return configured
    candidates = [
        os.path.expanduser("~/.local/bin/nano9.4"),
        shutil.which("nano9.4"),
        shutil.which("nano94"),
        "/tmp/opencode/nano94/bin/nano",
        shutil.which("nano"),
    ]
    for path in candidates:
        if not path or not os.path.exists(path):
            continue
        try:
            out = subprocess.run([path, "--version"], capture_output=True, text=True, timeout=5).stdout
        except Exception:
            continue
        m = re.search(r"version (\d+)\.(\d+)", out)
        if m and (int(m.group(1)), int(m.group(2))) >= (9, 4):
            return f"{path} --ignorercfiles"
    return None


NANO = find_reference_nano()
NANOMD_CMD = f"{NANOMD} -I"
SESS = "nanomd_parity"


def tmux(*args):
    return subprocess.run(["tmux", *args], capture_output=True, text=True)


def run(prog, workdir, files, keys, size=(80, 24), extra_args="", pre_delay=0.35):
    tmux("kill-session", "-t", SESS)
    cmd = f"cd {workdir} && {prog} {extra_args} {files}".strip()
    tmux("new-session", "-d", "-s", SESS, "-x", str(size[0]), "-y", str(size[1]), cmd)
    time.sleep(pre_delay)
    for k in keys:
        if isinstance(k, tuple):
            typ, val = k
            if typ == "text":
                tmux("send-keys", "-t", SESS, "-l", val)
            elif typ == "key":
                tmux("send-keys", "-t", SESS, val)
            elif typ == "sleep":
                time.sleep(val)
        else:
            tmux("send-keys", "-t", SESS, "-l", k)
        time.sleep(0.055)
    time.sleep(0.38)
    cap = tmux("capture-pane", "-t", SESS, "-p").stdout
    alive = tmux("has-session", "-t", SESS).returncode == 0
    tmux("kill-session", "-t", SESS)
    return [l.rstrip() for l in cap.splitlines()], alive


def K(s):
    return ("key", s)


def T(s):
    return ("text", s)


def S(s):
    return ("sleep", s)


TMP = "/tmp/nanomd_parity_tests"


def reset_workdir(files):
    shutil.rmtree(TMP, ignore_errors=True)
    os.makedirs(TMP, exist_ok=True)
    for name, content in files.items():
        path = os.path.join(TMP, name)
        os.makedirs(os.path.dirname(path), exist_ok=True)
        with open(path, "w") as f:
            f.write(content)


SCENARIOS = []


def scenario(name, files, keys, args="", size=(80, 24), stdin_text=None, target="f.txt"):
    SCENARIOS.append((name, files, keys, args, size, stdin_text, target))


BASE = "alpha beta\ngamma alpha\nbeta\n"

scenario("insert_nav", {"f.txt": "alpha\nbeta gamma\n"}, [T("X"), K("Down"), K("End"), T("!"), K("Home"), T(">"), K("C-e"), T("?"), K("Up"), K("C-a"), K("Right"), T("Z")])
scenario("backspace_delete", {"f.txt": "alpha beta\ngamma\n"}, [K("C-e"), K("BSpace"), K("BSpace"), K("DC"), K("C-a"), K("DC"), K("C-a"), K("BSpace"), K("Down"), K("DC")])
scenario("newlines_join", {"f.txt": "one\ntwo\nthree\n"}, [K("C-e"), K("Enter"), K("Enter"), T("x"), K("Up"), K("C-a"), K("BSpace"), K("DC"), K("DC")])
scenario("cut_paste_lines", {"f.txt": "one\ntwo\nthree\nfour\n"}, [K("C-k"), K("C-k"), K("Down"), K("C-u")])
scenario("cut_paste_region", {"f.txt": "abcdef\nsecond\n"}, [K("C-6"), K("Right"), K("Right"), K("Right"), K("C-k"), K("C-e"), K("C-u")])
scenario("copy_paste", {"f.txt": "hello world\nsecond line\n"}, [K("C-6"), K("Right"), K("Right"), K("Right"), K("Right"), K("Right"), K("M-6"), K("C-e"), T(" "), K("C-u")])
scenario("undo_redo", {"f.txt": "alpha\nbeta\n"}, [T("XYZ"), K("Enter"), T("new"), K("M-u"), K("M-u"), K("M-e"), K("M-e")])
scenario("tab_backspace", {"f.txt": "abc\ndef\n"}, [K("Tab"), T("x"), K("Home"), K("Tab"), K("C-e"), K("Enter"), K("Tab"), T("y")])
scenario("delete_word", {"f.txt": "hello big world\nnext line\n"}, [K("C-e"), K("M-BSpace"), K("M-BSpace"), K("C-a"), K("M-d")])
scenario("word_motion", {"f.txt": "foo bar  baz\nqux quux\n"}, [K("C-Right"), K("C-Right"), T("X"), K("C-Left"), T("Y"), K("C-e"), K("C-Right")])
scenario("search_fwd", {"f.txt": BASE}, [K("C-w"), T("alpha"), K("Enter"), K("M-w"), K("M-w")])
scenario("search_bwd", {"f.txt": BASE}, [K("C-q"), T("alpha"), K("Enter"), K("M-q")])
scenario("search_wrap", {"f.txt": BASE}, [K("C-w"), T("beta"), K("Enter"), K("M-w"), K("M-w")])
scenario("search_regex", {"f.txt": BASE}, [K("C-w"), K("M-r"), T("a[a-z]+a"), K("Enter")])
scenario("search_prompt_flags", {"f.txt": BASE}, [K("C-w"), K("M-c"), K("M-r"), K("M-b")])
scenario("search_fail", {"f.txt": BASE}, [K("C-w"), T("zzz"), K("Enter")])
scenario("goto_line", {"f.txt": BASE}, [K("M-g"), T("2,4"), K("Enter")])
scenario("goto_text_toggle", {"f.txt": BASE}, [K("M-g"), K("C-t"), T("gamma"), K("Enter")])
scenario("replace_yes_no", {"f.txt": BASE}, [K("M-r"), T("alpha"), K("Enter"), T("X"), K("Enter"), K("y"), K("n"), K("y")])
scenario("replace_all", {"f.txt": BASE}, [K("M-r"), T("beta"), K("Enter"), T("B"), K("Enter"), K("a")])
scenario("replace_cancel", {"f.txt": BASE}, [K("M-r"), T("alpha"), K("Enter"), T("X"), K("Enter"), K("C-c")])
scenario("replace_no_match", {"f.txt": BASE}, [K("M-r"), T("zzz"), K("Enter"), T("Q"), K("Enter")])
scenario("exit_confirm", {"f.txt": BASE}, [T("X"), K("C-x")])
scenario("exit_cancel", {"f.txt": BASE}, [T("X"), K("C-x"), K("C-c")])
scenario("exit_no", {"f.txt": BASE}, [T("X"), K("C-x"), K("n")])
scenario("write_prompt_toggles", {"f.txt": BASE}, [K("C-o"), K("M-d"), K("M-a"), K("M-b")])
scenario("read_prompt_toggles", {"f.txt": BASE}, [K("C-r"), K("M-f"), K("M-n")])
scenario("read_prompt_toggles2", {"f.txt": BASE}, [K("C-r"), K("M-n")])
scenario("execute_prompt_toggles", {"f.txt": BASE}, [K("C-t"), K("M-f"), K("M-\\")])
scenario("goto_prompt_text", {"f.txt": BASE}, [K("M-g"), K("C-t"), K("M-c")])
scenario("prompt_cancel", {"f.txt": BASE}, [K("C-w"), T("abc"), K("C-c")])
scenario("toggles_basic", {"f.txt": BASE}, [K("M-n"), K("M-c"), K("M-p")])
scenario("toggles_wrap", {"f.txt": "a very long line " * 8 + "\n"}, [K("M-s"), K("M-i"), K("M-k"), K("M-l"), K("M-o")])
scenario("line_numbers_wrap", {"f.txt": "first line\n" + "long word " * 12 + "\nlast\n"}, [K("M-n"), K("M-s")])
scenario("write_and_reopen", {"f.txt": "alpha\nbeta\n"}, [K("C-o"), K("Enter"), K("C-x")])
scenario("write_prompt_edit", {"f.txt": "alpha\n"}, [K("C-o"), K("End"), T(".new"), K("Enter"), K("C-x")])


# ---- extended scenarios ----
scenario("read_insert", {"f.txt": "alpha\n", "g.txt": "NEW\n"}, [K("C-r"), T("g.txt"), K("Enter")])
scenario("read_new_buffer", {"f.txt": "alpha\n", "g.txt": "NEW\nMORE\n"}, [K("C-r"), K("M-f"), T("g.txt"), K("Enter")])
scenario("execute_echo", {"f.txt": "alpha\n"}, [K("C-t"), T("printf 'hello\\n'"), K("Enter")])
scenario("execute_fail", {"f.txt": "alpha\n"}, [K("C-t"), T("false"), K("Enter")])
scenario("multibuffer_switch", {"f.txt": "alpha\n", "g.txt": "gamma\n"}, [T("X"), K("M-."), T("Y"), K("M-,")], target="f.txt g.txt")
scenario("multibuffer_close", {"f.txt": "alpha\n", "g.txt": "gamma\n"}, [K("M-."), K("C-x")], target="f.txt g.txt")
scenario("save_direct", {"f.txt": "alpha\n"}, [T("X"), K("C-s")])
scenario("smart_home", {"f.txt": "    indented line\n"}, [K("End"), K("Home"), T("X"), K("Home"), T("Y")], args="-A")
scenario("autoindent", {"f.txt": "  fn x() {\n  }\n"}, [K("Down"), K("End"), K("Enter"), T("body")], args="-i")
scenario("tabstospaces", {"f.txt": "abc\n"}, [K("Tab"), T("x"), K("Enter"), K("Tab"), K("Tab"), T("y")], args="-E -T4")
scenario("cut_to_end", {"f.txt": "hello world\nnext\n"}, [K("C-e"), K("Left"), K("Left"), K("C-k"), K("Down"), K("C-u")], args="-k")
scenario("view_mode", {"f.txt": "alpha\nbeta\n"}, [T("X"), K("C-k"), K("Enter"), K("M-u")], args="-v")
scenario("anchor_jump", {"f.txt": "one\ntwo\nthree\nfour\n"}, [K("M-Insert"), K("Down"), K("Down"), K("M-Insert"), K("Up"), K("M-PPage"), K("M-NPage")])
scenario("macro_record", {"f.txt": "one\n"}, [K("M-:"), T("ab"), K("Enter"), K("M-u"), K("M-:"), K("M-;")])
scenario("verbatim_hex", {"f.txt": "x\n"}, [K("C-e"), K("M-v"), T("00e9"), K("Space"), T("!")])
scenario("complete_word", {"f.txt": "configuration\nconfig\n"}, [K("Down"), K("C-e"), K("C-]")])
scenario("justify_para", {"f.txt": "one two three four five six seven eight nine ten eleven twelve thirteen fourteen\n\nnext paragraph stays short\n"}, [K("C-j")], size=(60, 24))
scenario("bracket_jump", {"f.txt": "f(a, (b + c), d) end\n"}, [K("C-a"), K("Right"), K("M-]")])
scenario("search_replace_backwards", {"f.txt": "alpha x alpha y alpha\n"}, [K("C-e"), K("M-r"), K("M-b"), T("alpha"), K("Enter"), T("A"), K("Enter"), K("y"), K("y")])
scenario("toggle_autoindent", {"f.txt": "  abc\n"}, [K("M-i"), K("C-e"), K("Enter"), T("x")])
scenario("toggles_more", {"f.txt": "one\ntwo\n"}, [K("M-h"), K("M-y"), K("M-m")])
scenario("delete_to_eof", {"f.txt": "one\ntwo\nthree\n"}, [K("Down"), K("Right"), K("M-t")])
scenario("zap_region", {"f.txt": "abcdef\n"}, [K("C-6"), K("Right"), K("Right"), K("M-DC")])


scenario("opt_minibar", {"f.txt": BASE}, [K("Down"), K("Right"), K("Right")], args="--minibar")
scenario("opt_zero", {"f.txt": BASE}, [T("X"), K("Down"), K("Down")], args="-0")
scenario("opt_nohelp", {"f.txt": BASE}, [T("X"), K("Down")], args="-x")
scenario("opt_constantshow", {"f.txt": BASE}, [K("Down"), K("Right"), K("Right")], args="-c")
scenario("opt_linenumbers", {"f.txt": BASE}, [K("Down"), K("Right")], args="-l")
scenario("opt_guidestripe", {"f.txt": BASE}, [T("hello")], args="-l -J 10")
scenario("opt_plusline", {"f.txt": BASE}, [T(">")], args="+2,3")
scenario("opt_plussearch", {"f.txt": BASE}, [T(">")], args="+/alpha")
scenario("opt_plussearch2", {"f.txt": BASE}, [T(">")], args="+?alpha")
scenario("opt_tabsize", {"f.txt": "a\nb\n"}, [K("C-e"), K("Tab"), T("x")], args="-T 2")
scenario("opt_tabspaces", {"f.txt": "a\n"}, [K("C-e"), K("Tab"), T("x")], args="-E -T 4")
scenario("opt_fill_justify", {"f.txt": "one two three four five six seven eight nine ten eleven twelve\n"}, [K("C-j")], args="-r 30")
scenario("opt_atblanks_wrap", {"f.txt": "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda\n"}, [K("M-s")], args="-S -a")


scenario("browser_open", {"f.txt": BASE}, [K("C-o"), K("C-t")])
scenario("browser_pick", {"f.txt": BASE}, [K("C-o"), K("C-t"), K("Right"), K("Enter")])
scenario("browser_goto_dir", {"f.txt": BASE}, [K("C-o"), K("C-t"), K("C-/"), T("."), K("Enter")])
scenario("browser_goto_dir_cancel", {"f.txt": BASE}, [K("C-o"), K("C-t"), K("C-/"), K("C-c")])


scenario("opt_atblanks_softwrap", {"f.txt": "alpha beta gamma delta epsilon zeta eta theta iota kappa lambda\n"}, [K("Down"), K("Up")], args="-S -a", size=(25, 10))
scenario("opt_hard_wrap", {"f.txt": ""}, [T("alpha "), S(0.12), T("beta "), S(0.12), T("gamma "), S(0.12), T("delta "), S(0.12), T("epsilon "), S(0.12), T("zeta "), S(0.12), T("eta "), S(0.12), T("theta")], args="-b -r 20")
scenario("opt_hard_wrap_trim", {"f.txt": ""}, [T("alpha "), S(0.12), T("beta "), S(0.12), T("gamma "), S(0.12), T("delta "), S(0.12), T("epsilon "), S(0.12), T("zeta "), S(0.12), T("eta "), S(0.12), T("theta")], args="-b -M -r 20")
scenario("opt_jumpyscroll", {"f.txt": "\n".join(str(i) for i in range(1, 30)) + "\n"}, [K("Next")], args="-j")


# ---- GNU nano 8.0 - 9.4 features ----
scenario("search_fwd_default", {"f.txt": BASE}, [K("C-f"), T("beta"), K("Enter")])
scenario("search_bwd_default", {"f.txt": BASE}, [K("C-e"), K("C-b"), T("alpha"), K("Enter")])
scenario("findnext_findprev", {"f.txt": BASE}, [K("C-f"), T("alpha"), K("Enter"), K("M-f"), K("M-b")])
scenario("goto_rel_plus", {"f.txt": BASE}, [K("M-g"), T("++2"), K("Enter")])
scenario("goto_rel_minus", {"f.txt": BASE}, [K("M-g"), T("-"), T("-"), T("2"), K("Enter")])
scenario("goto_cancel_empty", {"f.txt": BASE}, [K("M-g"), K("Enter")])
scenario("goto_invalid", {"f.txt": BASE}, [K("M-g"), T("x"), K("Enter")])
scenario("goto_para_jump", {"f.txt": "one\n\ntwo\nthree\n"}, [K("M-g"), K("C-w")])
scenario("goto_para_end", {"f.txt": "one\n\ntwo\nthree\n"}, [K("M-g"), K("C-o")])
scenario("goto_last_key", {"f.txt": BASE}, [K("M-g"), K("C-v")])
scenario("search_goto_flip", {"f.txt": BASE}, [K("C-f"), T("2"), K("C-t")])
scenario("goto_search_flip", {"f.txt": BASE}, [K("M-g"), T("beta"), K("C-t")])
scenario("anchors_new_bindings", {"f.txt": BASE}, [K('M-"'), K("Down"), K('M-"'), K("Up"), K("M-'")])
scenario("top_bottom_row", {"f.txt": "\n".join(f"line{i}" for i in range(1, 30)) + "\n"}, [K("M-End"), K("M-Home")])
scenario("cycle_viewport", {"f.txt": "\n".join(f"line{i}" for i in range(1, 30)) + "\n"}, [K("Down")] * 10 + [K("M-%"), K("M-%"), K("M-%")])
scenario("center_key", {"f.txt": "\n".join(f"line{i}" for i in range(1, 30)) + "\n"}, [K("Down")] * 10 + [K("C-l")])
scenario("cut_chain_toggle", {"f.txt": "one\ntwo\nthree\n"}, [K("C-k"), K("M-i"), K("C-k")])
scenario("macro_cancel_immediate", {"f.txt": "alpha\n"}, [K("M-:"), T("X"), K("M-:"), K("M-:"), K("M-:"), K("M-;")])
scenario("macro_run_while_recording", {"f.txt": "alpha\n"}, [K("M-:"), T("X"), K("M-;")])
scenario("execute_pipepipe_true", {"f.txt": "hello\n"}, [K("C-t"), T("|| true"), K("Enter")])
scenario("execute_read_flip", {"f.txt": "hello\n"}, [K("C-r"), K("C-x")])
scenario("replace_ctrl_keys", {"f.txt": "alpha beta alpha\n"}, [K("C-\\"), T("alpha"), K("Enter"), T("X"), K("Enter"), K("C-y"), K("C-a")])
scenario("modern_main_footer", {"f.txt": BASE}, [K("Down")], args="-/")
scenario("modern_search", {"f.txt": BASE}, [K("C-f"), T("alpha"), K("Enter"), K("C-g")], args="-/")
scenario("modern_cut_paste", {"f.txt": "one\ntwo\n"}, [K("C-x"), K("C-v")], args="-/")
scenario("modern_undo_redo", {"f.txt": "one\n"}, [T("X"), K("C-z"), K("C-y")], args="-/")
scenario("modern_search_back", {"f.txt": BASE}, [K("C-b"), T("beta"), K("Enter")], args="-/")
scenario("modern_execute_flip", {"f.txt": "hello\n"}, [K("C-e"), K("C-x")], args="-/")
scenario("modern_help_close", {"f.txt": BASE}, [K("C-h"), K("C-h")], args="-/")
LONG_TEXT = "ABCDEFGHIJ" * 12 + "\nshort line\n" + "0123456789" * 12 + "\n"
scenario("scroll_horizontal", {"f.txt": LONG_TEXT}, [K("End"), K("M-<"), K("M->")])
scenario("scroll_horizontal_right79", {"f.txt": LONG_TEXT}, [K("Right")] * 79)
scenario("solosidescroll_opt", {"f.txt": LONG_TEXT}, [K("End")], args="-1")
scenario("solosidescroll_second_line", {"f.txt": LONG_TEXT}, [K("Down"), K("End")], args="-1")
scenario("search_snug_left", {"f.txt": LONG_TEXT}, [K("End"), K("C-f"), T("H"), K("Enter")])
scenario("scroll_not_possible_softwrap", {"f.txt": LONG_TEXT}, [K("M-<")], args="-S")
scenario("scroll_not_possible_solo", {"f.txt": LONG_TEXT}, [K("M-<")], args="-1")
scenario("whitespace_option", {"f.txt": "a\tb\n"}, [], args="--whitespace")
scenario("newbuffer_option_read", {"f.txt": "alpha\n", "g.txt": "gamma\n"}, [K("C-r"), T("g.txt"), K("Enter")], args="--newbuffer")
scenario("colonparsing_option", {"f.txt": BASE}, [], args="-@", target="f.txt:2")
scenario("bom_status", {"f.txt": "\ufeffhello\nsecond\n"}, [])
scenario("minibar_long_name", {"a_very_long_filename_that_should_be_clipped_by_the_mini_bar_when_shown.md": "alpha\nbeta\n"}, [K("Down")], args="--minibar", target="a_very_long_filename_that_should_be_clipped_by_the_mini_bar_when_shown.md")
scenario("minibar_long_name_const", {"a_very_long_filename_that_should_be_clipped_by_the_mini_bar_when_shown.md": "alpha\nbeta\n"}, [K("Down")], args="--minibar -c", target="a_very_long_filename_that_should_be_clipped_by_the_mini_bar_when_shown.md")

def main():
    if not os.path.exists(NANOMD):
        print(f"missing {NANOMD}; run cargo build first")
        return 2
    if shutil.which("tmux") is None:
        print("tmux is required")
        return 2
    if NANO is None:
        print("A GNU nano 9.4+ reference binary is required; set NANOMD_PARITY_NANO or install nano9.4")
        return 2
    filt = sys.argv[1] if len(sys.argv) > 1 else ""
    passed = failed = 0
    for name, files, keys, args, size, _, target in SCENARIOS:
        if filt and filt not in name:
            continue
        reset_workdir(files)
        a, aa = run(NANO, TMP, target, keys, size, args)
        reset_workdir(files)
        b, bb = run(NANOMD_CMD, TMP, target, keys, size, args)
        if a == b and aa == bb:
            print(f"OK   {name}")
            passed += 1
        else:
            failed += 1
            print(f"FAIL {name} (alive nano={aa} nanomd={bb})")
            for line in difflib.unified_diff(a, b, "nano", "nanomd", lineterm=""):
                print("   " + line)
    print(f"\n{passed} passed, {failed} failed")
    return 0 if failed == 0 else 1


if __name__ == "__main__":
    sys.exit(main())
