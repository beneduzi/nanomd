# nanomd

A single-binary, pixel-faithful remake of **GNU nano 7.2** in Rust, with three
capabilities nano does not have: **rendered GitHub Markdown**, **Mermaid
diagram rendering**, and **terminal picture display** — including **KaTeX**
math typesetting. The repository also ships the optional **Tauri GUI**
(`nanomd-gui`, under `gui/`) that shares this core and adds a Dracula-themed
split editor/preview, native dialogs, drag-and-drop images and PDF export.

`nanomd` is an independent clean-room implementation. It reads real `.nanorc`
files (including `/etc/nanorc` and `/usr/share/nano/*.nanorc`), accepts nano's
command-line options, and keeps every default nano key chord at its original
meaning. The three extras are bound to keys nano leaves unused (`M-1`, `M-2`),
so day-to-day editing is indistinguishable from nano.

```text
  GNU nano 7.2                             docs/demo.md                              Preview
nanomd Preview
━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
This is bold, italic, gone and inline code with a link (https://example.com).

• first item
• second item
  ◦ nested item
• ☑ done task
• ☐ open task

│ A quoted paragraph with a bold word.

┌──────┬─────┐
│ Name │ Qty │
├──────┼─────┤
│ apple│   3 │
└──────┴─────┘

Inline math x² + a/b works.

                           1
                  ∫₀¹x²dx = ───
                           3

        ┌───────┐      ╱───────╲        ┌──────┐
        │ Start ├─────▸│ Check ├──yes──▸│ Done │
        └───────┘      ╲───────╱        └──────┘
```

## Feature overview

### GNU nano 7.2 parity

* Exact CLI option table (`-A` … `-0`, long options, combined flags,
  `+LINE[,COL]`, `+[cCrR]/string`, `+?string`, `-` stdin, `--`), with the same
  `--help` and `--version` output.
* Nano screen chrome: title bar (branding or `[i/n]` ranking, centered path,
  `Modified`/`View`/`Restricted`/state flags), edit window, centered status /
  error messages, reverse-video prompt bar, two context-sensitive help lines,
  line numbers, guide stripe, scrollbar indicator, `--minibar`, `--zero`,
  `--nohelp`, `--emptyline`, `--constantshow`, soft wrapping, `--atblanks`,
  hard wrapping (`--breaklonglines`), whitespace display, jumpy scrolling.
* `nanorc` reader: `set`/`unset`, `include` globs, `syntax`, `header`, `magic`,
  `comment`, `tabgives`, `linter`, `formatter`, `color`, `icolor`
  (`start=`/`end=` multiline rules, attributes, 16/256 colours and `#RGB`),
  `extendsyntax`, `bind`, `unbind`. Load order matches nano:
  defaults → `/etc/nanorc` → `~/.nanorc` / XDG config → CLI overrides; `-f`
  reads only one rcfile; `-I` ignores them all.
* Editing model: UTF-8 aware cursor, magic trailing line, auto-indent,
  tab-to-spaces, backspace/delete, word chop, cut/copy/paste (line, region,
  from-cursor, consecutive-cut accumulation, EOF), zap, undo/redo, marks and
  Shift selections, anchors, macros, word completion, comments, indent /
  unindent, verbatim Unicode/control input, line/word/character count,
  paragraph/full justification (quoting regex, brackets/punctuation, book
  style, trim blanks), bracket matching, smart home, all nano cursor motions.
* Commands & prompts: Help, Write Out (DOS/Mac/append/prepend/backup, Save As
  confirmation, file browser), Save, Read File (insert/new buffer/no
  conversion/execute-command toggle), Search (`^W`/`^Q`, case, regex, backwards,
  history), Replace (confirmation Y/N/A, backwards, regex, history), Go To
  Line / Go To Text, Execute (insert output, pipe marked region/whole buffer,
  new buffer), spell check, linter, formatter, file browser (grid listing,
  file metadata, directory navigation, Go To Directory, completion, type-ahead)
  and multi-buffer switching/closing.
* Subsystems: history log (`~/.nano/*_history`), position log
  (`~/.nano/filepos_history`), backups and numbered backup directories,
  permissions-preserving atomic writes, Vim-style lock files, operating
  directory confinement, restricted mode, view mode, mouse click / scroll /
  double-click mark, bracketed paste, suspend (`^T^Z`).
* Every nano 7.2 default shortcut is mapped (table below), and nanorc
  `bind`/`unbind` can remap them, including the new `preview` and
  `cycleimagemode` functions.

### The three additions

1. **Rendered GitHub Markdown preview** (`M-1`)
   * `pulldown-cmark` GFM: headings with hierarchy and rules, emphasis, strong,
     strikethrough, inline code, links (with URL display), autolinks, nested
     unordered/ordered lists, task lists (`☐`/`☑`), block quotes and GFM alerts,
     fenced/indented code blocks, tables with Unicode box drawing and column
     alignment, horizontal rules, footnotes, YAML front-matter suppression,
     inline/display math, and standalone/inline images.
   * **Practical GitHub-HTML subset**: `<img>` (through the full image pipeline),
     `<picture>`/`<source>` fallbacks, `<br>`, `<p align>`/`<div align>`/`<center>`,
     `<details>`/`<summary>` (shown expanded with a `▸`/`▾` marker), `<kbd>`,
     `<sup>`/`<sub>` (mapped to Unicode superscripts/subscripts), `<a href>`,
     `<b>`/`<strong>`, `<i>`/`<em>`, `<code>`, `<del>`/`<s>`, `<u>`/`<ins>`,
     `<mark>`, `<pre><code class="language-…">`, `<ul>`/`<ol>`/`<li>`,
     `<input type="checkbox">`, simple `<table>` markup with alignment, and HTML
     entity decoding. `<script>`/`<style>` are skipped, comments are ignored and
     unknown tags are flattened transparently.
   * Word wrapping at display width (CJK/emoji aware) and scrollable preview
     inside nano's own title/status/help chrome. `M-1`, `q`, `Esc` or `^X`
     returns to editing; arrows, `PgUp`/`PgDn`, `Home`/`End`, space and `b`
     scroll; `M-2` cycles image mode; `^L` forces a re-render.
2. **Mermaid diagrams**
   * `vt-mermaid` renders flowcharts, sequence, state, class, entity-relationship,
     block, architecture, timeline, gitGraph and gantt diagrams as crisp
     Unicode box-drawing text.
   * `oxmaid` + `resvg` rasterise Mermaid's SVG output for the remaining diagram
     types (pie, journey, quadrant, xychart, sankey, …). In picture-capable
     terminals the raster is shown with native graphics; otherwise it is drawn
     with true-colour half blocks. Broken/unsupported diagrams fall back to an
     error line plus the source instead of crashing.
3. **Pictures, when the terminal can show them**
   * Local images in Markdown (`![alt](path)`, relative to the document) are
     decoded with the `image` crate (PNG, JPEG, GIF, WebP) and fitted to the
     available preview area.
   * **Correct sizing**: the terminal's real cell pixel size is queried from the
     kernel (`TIOCGWINSZ`; override with `NANOMD_CELL_PX=WxH`), images are
     scaled in physical pixels without stretching, rounded up to whole cells
     with transparent letterbox padding, and limited only by the preview
     viewport (not an arbitrary row cap). Graphics protocols and the half-block
     fallback occupy the exact same cell footprint, and HTML
     `<img width="…" height="…">` hints (CSS pixels, including upscaling small
     icons) are honoured; `width="100%"`-style percentages fit the viewport.
   * Native protocols: **Kitty** graphics (including tmux passthrough),
     **iTerm2** inline images, and **Sixel**. Auto-detected from `TERM`,
     `TERM_PROGRAM`, `KITTY_WINDOW_ID`, `LC_TERMINAL`, etc.; override with
     `NANOMD_IMAGE_PROTOCOL=kitty|iterm2|sixel|off`.
   * Fallback: true-colour half-block rendering (`▀` with RGB foreground and
     background) works in any 24-bit-colour terminal. `M-2` cycles
     `auto → graphics → blocks → off`; `off` shows a text placeholder.
   * **KaTeX math**: expressions are parsed and converted to presentation MathML
     by `katex-rs` (the Rust port of KaTeX), then laid out by a native 2D
     terminal typesetter: fractions with bars, radicals, superscripts and
     subscripts (compact Unicode or raised/lowered), limits above/below,
     matrices with stretchy delimiters, accents, operators, Greek letters and
     spacing. Inline `$…$` and display `$$…$$`, `\(...\)`-style events, and
     ` ```math ` fences are supported; invalid TeX becomes a styled
     `⚠ math error` line.

## Build and install

Requirements: Rust 1.92+ (edition 2021, developed on 1.97), a C toolchain for
the image/SVG crates, and a moderately capable terminal. `tmux`, `python3` and
GNU nano 7.2 are only needed for the optional parity test suite.

```sh
cargo build --release        # TUI/core only (default workspace member)
./target/release/nanomd file.txt
./target/release/nanomd +42,7 notes.md
./target/release/nanomd +/TODO src/main.rs
./install.sh                 # -> ~/.local/bin/nanomd
./install.sh --as-nano       # also symlink ~/.local/bin/nano -> nanomd
./install.sh --gui           # also build/install ~/.local/bin/nanomd-gui
```

Useful preview flow:

```sh
nanomd README.md      # edit normally
# press M-1           # rendered Markdown preview
# press M-2           # cycle image mode (auto / graphics / blocks / off)
# press q or M-1      # back to editing
```

### GUI (Tauri)

The GUI lives in `gui/`: the remote NanoMD Tauri frontend (`gui/src/`) is
preserved, while the Rust backend (`gui/src-tauri/`, crate `nanomd-gui`) uses
this repository's `nanomd` core (currently its nano-compatible CLI parser) and
serves the frontend through Tauri. The TUI and core in `src/` are unchanged
and remain the default workspace member.

GUI build prerequisites on Ubuntu/Debian:

```sh
sudo apt install -y libssl-dev libdbus-1-dev libgtk-3-dev \
  libwebkit2gtk-4.1-dev libjavascriptcoregtk-4.1-dev librsvg2-dev \
  patchelf libglib2.0-dev libsoup-3.0-dev
cargo install tauri-cli --version "^2"
```

Build and run:

```sh
cd gui
cargo tauri build --debug --no-bundle   # dev binary: ../target/debug/nanomd-gui
cargo tauri build --bundles deb         # release .deb: ../target/release/bundle/deb/
../target/release/nanomd-gui file.md    # after a release build
```

The GUI keeps the remote features: split editor/preview, Dracula theme,
Editor/Split/Preview modes, offline KaTeX, Mermaid, marked GFM rendering,
local images via the Tauri asset protocol, drag-and-drop images, native open/
save dialogs, 80-column ruler and justification, PDF/print export and the
GNU-nano-style shortcuts. See [gui/README.md](gui/README.md) for its shortcut
table and details. Build/verification helper scripts are in `gui/scripts/`
(`build_all.sh`, `verify_build.sh`, `build_compat.sh`). The GUI frontend is
MIT-licensed (`gui/LICENSE`); the TUI/core is GPL-3.0-or-later (see License).

## Default shortcuts

Control keys are written `^X`, Meta/Alt keys `M-X`. Every binding below is
nano 7.2's default and can be changed in `.nanorc`.

| Key | Action | Key | Action |
|---|---|---|---|
| `^G` `F1` | Help | `^X` `F2` | Close buffer / exit |
| `^O` `F3` | Write Out | `^R` `Ins` `F5` | Read File |
| `^W` `F6` | Where Is (search) | `^Q` | Where Was (backward search) |
| `^\` `M-R` | Replace | `^K` `F9` | Cut line / region |
| `^U` `F10` | Paste | `^T` | Execute |
| `^J` `F4` | Justify paragraph | `M-J` | Justify whole file |
| `^C` `F11` | Cursor location | `^/` `M-G` | Go To Line / column |
| `^S` | Save without prompting | `^L` | Center line |
| `^B` `Left` | Back one character | `^F` `Right` | Forward one character |
| `^A` `Home` | Beginning of line / smart home | `^E` `End` | End of line |
| `^P` `Up` | Previous line | `^N` `Down` | Next line |
| `^Left` `M-Space` | Previous word | `^Right` `^Space` | Next word |
| `^Up` `M-7` | Previous block | `^Down` `M-8` | Next block |
| `M-9` `M-(` | Beginning of paragraph | `M-0` `M-)` | End of paragraph |
| `^Y` `PgUp` `F7` | Previous page | `^V` `PgDn` `F8` | Next page |
| `M-\` `^Home` | First line | `M-/` `^End` | Last line |
| `M-/` (prompt) | Last line / recall | `M-W` | Find next |
| `M-Q` | Find previous | `^6` `M-A` `^^` | Set / unset mark |
| `M-6` `M-^` | Copy line / region | `M-}` / `Tab` | Indent |
| `M-{` `Sh-Tab` | Unindent | `M-3` | Comment / uncomment |
| `M-U` | Undo | `M-E` | Redo |
| `M-Bsp` | Chop word left | `^Del` | Chop word right |
| `M-Del` | Zap line / region | `M-T` | Cut from cursor to EOF |
| `M-:` | Record macro | `M-;` | Run macro |
| `M-Ins` | Place / remove anchor | `M-PgUp` `M-PgDn` | Previous / next anchor |
| `^]` | Complete current word | `M-V` | Verbatim Unicode/control input |
| `^Z` | (hint to suspend with `^T^Z`) | `F12` | Spell check |
| `M-D` | Count lines, words, characters | `M-B` | Linter |
| `M-F` | Formatter | `M-,` `M-<` `M-Left` | Previous buffer |
| `M-.` `M->` `M-Right` | Next buffer | `M-Up` `M--` `M-_` | Scroll view up |
| `M-Down` `M-+` `M-=` | Scroll view down | `M-]` | Matching bracket |
| `M-C` | Toggle cursor position display | `M-I` | Toggle auto-indent |
| `M-K` | Toggle cut-to-end | `M-L` | Toggle hard wrapping |
| `M-M` | Toggle mouse support | `M-N` `M-#` | Toggle line numbers |
| `M-O` | Toggle tabs-to-spaces | `M-P` | Toggle whitespace display |
| `M-S` `M-$` | Toggle soft wrapping | `M-X` | Toggle help lines |
| `M-Y` | Toggle syntax colouring | `M-Z` | Toggle hidden interface (zero) |
| `M-H` | Toggle smart home | **`M-1`** | **Toggle Markdown preview** |
| **`M-2`** | **Cycle image mode** | | |

Prompt keys follow nano: `^C`/`Esc` cancel (`[ Cancelled ]`), `^G` help,
`^P`/`^N` or Up/Down recall history, `^R` flips search/replace (or toggles
replace in a search prompt), `^T` flips Go To Line ↔ Go To Text, `M-C` case
sensitivity, `M-R` regular expressions, `M-B` backwards; Write Out adds `M-D`
DOS, `M-M` Mac, `M-A` append, `M-P` prepend, `M-B` backup, `^T` browse; Read
File adds `M-F` new buffer, `M-N` no conversion, `^X` execute command, `^T`
browse; Execute adds `M-F` new buffer, `M-\` pipe text, `^S`/`^T` spell, `^J`
full justify, `^V` cut till end, `^Y` linter, `^O` formatter, `^Z` suspend.
Search-and-replace confirmation uses `Y` (replace), `N` (skip), `A` (replace
all), `^C` (cancel), exactly like nano. Save As asks
`Save file under DIFFERENT NAME?` (`Y`/`N`/`^C`).

`bind`/`unbind` accept nano function names, e.g.:

```nanorc
include "/usr/share/nano/*.nanorc"
bind ^L refresh main
unbind M-J main
bind M-9 wordcount main
bind M-1 preview main
bind M-2 cycleimagemode main
```

## Configuration

`nanomd` loads `/etc/nanorc`, then the first existing user file among
`~/.nanorc`, `$XDG_CONFIG_HOME/nano/nanorc`, `~/.config/nano/nanorc`; `-f FILE`
uses only that file and `-I` ignores all of them. CLI flags override rc
settings. All nano 7.2 `set`/`unset` options are recognised, including colour
options (`titlecolor`, `statuscolor`, `errorcolor`, `promptcolor`, `keycolor`,
`functioncolor`, `numbercolor`, `stripecolor`, `scrollercolor`,
`selectedcolor`, `spotlightcolor`, `minicolor`, `statuscolor`). Existing
`/usr/share/nano/*.nanorc` syntax files parse and highlight (including multiline
`start=`/`end=` strings, bright/light/italic/bold attributes, 256-colour names
and `#RGB`).

## Verification

All checks are reproducible:

```sh
cargo test --lib                  # 119 TUI/core unit tests
cargo test -p nanomd-gui          # 7 GUI backend tests (Tauri crate)
cd gui && cargo tauri build --debug --no-bundle   # GUI compile/link check
./tests/run_all.sh                # unit tests + build + tmux suites
python3 tests/parity_tmux.py      # compares screens with real nano 7.2
python3 tests/preview_tmux.py     # rendered Markdown/Mermaid/KaTeX/image UI
python3 tests/feature_tmux.py     # history/position, nanorc, spell/linter/formatter, pipe, backup/append
```

* **Unit tests** cover option parsing, nanorc parsing (including real
  `/usr/share/nano` files), syntax highlighting and POSIX regex translation,
  the full document editing model, Markdown/GFM rendering, MathML layout,
  Mermaid, image scaling/protocol emitters, screen buffer, and keymaps.
* **PTY parity suite** (80 scenarios) launches GNU nano 7.2 (installed at `/usr/bin/nano`)
  and `nanomd` in tmux with identical files and key sequences, then compares
  the complete 80×24/100×32 screens. It covers insertion, deletion, joins,
  cut/copy/paste, undo/redo, tabs, word motions, search/wrap/regex/flags,
  Go To Line/Text, replace Y/N/A/cancel/no-match, exit/save prompts, Write Out
  toggles and Save As, Read File toggles, Execute toggles, prompt cancel,
  toggles, soft wrap, line numbers, multi-buffer, execute/read/save, anchors,
  macros, verbatim, completion, bracket jumping, justification, browser
  navigation/selection, and CLI options (`-c -l -0 -x -A -i -E -k -v -j -S -a
  -b -M -T -r -J +line +search --minibar`).
* **Preview suite** (19 checks) drives the rendered Markdown screen and checks headings,
  tables, lists/tasks, URLs, inline math superscripts, display fractions,
  Mermaid text diagrams, true-colour image blocks, image-mode cycling and
  returning to editing.
* **Feature suite** (17 checks) checks history/position persistence, nanorc bind/unbind,
  syntax comments, spell/linter/formatter hooks, shell execution and region
  piping, backups and append writes.

## Project layout

See [ARCHITECTURE.md](ARCHITECTURE.md) and the phased plan in [PLAN.md](PLAN.md).
The main modules are `document` (pure editing model), `config` + `settings` +
`options` (nano compatibility), `syntax` + `keys`, `markdown` / `mermaid` /
`math` / `image_render` (preview pipeline), and `app` + `app/render` + `ui`
(terminal state machine, screen buffer and diff renderer).

The repository is a Cargo workspace with two packages:

* root `nanomd` — TUI binary and core library (`src/`, `tests/`, `assets/`);
* `gui/src-tauri` → `nanomd-gui` — Tauri GUI backend; its frontend assets live
  in `gui/src/` (`index.html`, `js/`, `styles/`, vendored marked/KaTeX/Mermaid)
  and build helpers in `gui/scripts/`.

## Compatibility notes

`nanomd` aims for behavioural and visual parity with the Ubuntu/Debian build
of GNU nano 7.2 (`--disable-libmagic --enable-utf8`), including its messages,
prompt labels, title centring, soft-wrap and hard-wrap behaviour. Known
deliberate differences and limits:

* **Help viewer text** is nanomd's own concise rewrite (the same layout,
  scrolling keys, title bar and close keys as nano), rather than a copy of
  nano's long help prose. It documents every shortcut plus the nanomd extras.
* **Preview features** are additions: `M-1`/`M-2` and the `preview` /
  `cycleimagemode` function names do not exist in nano.
* **GitHub HTML** is a practical sanitised subset, not a browser engine: there
  is no CSS layout, JavaScript, arbitrary form controls or full DOM. Supported
  tags map onto terminal primitives; `<details>` content is always shown (a
  terminal preview has no click-to-expand). Raw Markdown inside an HTML block
  follows CommonMark (it is not parsed as Markdown unless separated by a blank
  line).
* **Terminal pictures** depend on the terminal. Half-block rendering always
  works (24-bit colour); Kitty/iTerm2/Sixel are used when detected. Sizing
  relies on the terminal reporting its pixel geometry; when it does not,
  `NANOMD_CELL_PX` (default `8x16`) controls the cell aspect. Remote
  image URLs are shown as placeholders and never fetched. Inside tmux, native
  graphics require tmux passthrough support; half blocks always work.
* **Mermaid** uses two complementary renderers. Text layout (vt-mermaid)
  covers common diagram families with crisp box drawing; other types fall back
  to an SVG raster through oxmaid/resvg and half blocks/graphics. Very exotic
  diagrams may degrade to an error line plus the source.
* **KaTeX** validates and parses with katex-rs (KaTeX-compatible), then lays
  the resulting MathML out for a text grid. It covers fractions, radicals,
  scripts/limits, matrices, accents, Greek and standard operators; layout is
  terminal-oriented and not pixel-identical to a browser's KaTeX CSS.
* **Regex engine**: Rust `regex` is used for search and syntax rules with
  POSIX-Extended translation (`\<`/`\>`, bracket backslashes, character
  classes). Backreferences/look-around, which POSIX ERE does not have either,
  are not supported.
* **Linter**: the first diagnostic is jumped to and shown; cycling through
  multiple linter messages is not implemented. The formatter pipes the whole
  buffer through the configured command.
* **File browser**: navigation, metadata, grid layout, Go To Directory and
  selection follow nano; complex sorting/locale edge cases and in-browser
  incremental search may differ slightly from nano.
* **\*_history / job control / mouse shortcut clicks**: history and position
  files are nano-compatible; `^T^Z` suspends through SIGTSTP; mouse clicks on
  the two bottom shortcut lines are not implemented (editing clicks, wheel,
  double-click mark are).
* `--magic` is accepted but, like the reference build, libmagic detection is
  not compiled in. `--rawsequences` / `--rebinddelete` are accepted for CLI
  compatibility; modern terminals and crossterm handle those keys already.
* Restricted mode disallows writing outside the named files and disables
  spell/linter/formatter/execute guards where implemented; it is a usability
  guard, not a security sandbox.

## License

GPL-3.0-or-later for the TUI/core. GNU nano is a GNU Project program; this
repository is an independent reimplementation and is not affiliated with or
endorsed by the GNU Project. The bundled `assets/nano_help.txt` and
`assets/nano_version.txt` are compatibility strings matching the CLI output of
nano 7.2. The GUI frontend under `gui/` is distributed under the MIT license
(`gui/LICENSE`, Copyright (c) 2026 NanoMD Dev Team).
