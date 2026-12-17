# nanomd — phased build plan

Goal: a single-shot, Rust-built, pixel-faithful remake of GNU nano 7.2 that keeps
every nano function and default shortcut, reads existing `.nanorc` files, and
adds exactly three capabilities nano does not have:

1. rendered GitHub-flavoured Markdown preview,
2. Mermaid diagram rendering,
3. image display when the terminal supports pictures.

The editor stays indistinguishable from nano in day-to-day use. The three extras
live behind previously unused keys (`M-1` preview, `M-2` image mode), so every
default nano chord keeps its original meaning.

Reference for parity: the installed `nano` 7.2 binary and its documentation/source
tree (clean-room reimplementation in Rust; no GNU nano code is linked or copied).

## Phase 0 — repository and foundations

- Cargo project (`nanomd` library + binary), module boundaries, shared `Style`/`Color`.
- `PLAN.md`, `ARCHITECTURE.md`, `.gitignore`, MIT license.
- Verification baseline: `cargo check`, unit tests, headless screen rendering.

## Phase 1 — parity shell and configuration

- Exact nano 7.2 CLI option table (`-A..-0`, `--long`, combined short flags,
  `+LINE[,COL]`, `+[cC][rR]/str`, `+?`, `-`, `--`).
- Full `nanorc` reader: `set`/`unset`, `include` globs, `syntax`, `header`,
  `magic`, `comment`, `tabgives`, `linter`, `formatter`, `color`/`icolor`
  (including `start=`/`end=` multiline rules), `extendsyntax`, `bind`/`unbind`.
- Load order: defaults → `/etc/nanorc` → `~/.nanorc`/XDG → CLI overrides;
  `-f`/`-I` respected. Existing `/usr/share/nano/*.nanorc` files parse.
- Nano cell renderer: title bar, edit window, status/prompt/error line, two
  help lines, reverse/bold/colour attributes, line numbers, guide stripe,
  scroll indicator, whitespace display, soft/hard wrap, minibar/zero/nohelp,
  state flags, cursor placement, resize handling.
- File I/O: read/write, DOS/Mac/Unix conversion, no-newline preservation,
  unique backups/backupdir, view/restricted/noread, stdin, locking, permissions.

## Phase 2 — complete editing model

- Buffer of lines with byte-column cursor at UTF-8 char boundaries, desired
  column, magic trailing line semantics, anchors, file format.
- Insert/type, Enter, Backspace, Delete, Tab, auto-indent, tabstospaces,
  backspace unindent, word chop left/right, cut/copy/paste (line/region/EOF),
  zap, undo/redo, cutbuffer continuation rules, mark/region and Shift selection.
- Every cursor motion: left/right/up/down, word left/right (wordbounds,
  afterends), Home/End (smart home), line/file/block/paragraph/page jumps,
  scroll up/down, center, bracket match.
- Indent/unindent, comment/uncomment, word completion, word count, verbatim
  Unicode/control input, anchors and anchor jumps, macros.
- Justify/full justify with fill width, quoting regex, brackets/punct/bookstyle,
  trimblanks, breaklonglines.

## Phase 3 — nano commands, prompts and buffers

- Help viewer (^G) with nano's help text and scrolling.
- Search forward/backward (^W/^Q), regex/case/backwards toggles, history
  recall, previous/next occurrence, wrap messages.
- Replace (^\ / M-R) with confirmation loop, case/regex/backwards toggles and
  replacement history.
- Go To Line (^/ / M-G / ^_) line,column including negatives, and text mode.
- Write Out (^O, F3) prompt with filename completion, browser, DOS/Mac,
  append/prepend/backup toggles; Save (^S); exit/close prompts with Y/N/C.
- Read File (^R, Ins, F5) with insert/new-buffer, no-convert, execute toggle,
  pipe-text toggle, file browser (^T) navigation/search/completion.
- Multibuffer switching (M-, M-. M-Left/Right), per-buffer undo/anchors/format.
- Execute (^T) external command, insert output / pipe selection, spell checker,
  linter messages (M-B, PgUp/PgDn), formatter (M-F), suspend (^T^Z).
- History log and position log (`~/.nano/search_history`, `filepos_history`).
- All runtime toggles (M-C/H/I/K/L/M/N/O/P/S/X/Y/Z, M-$ M-#), status messages,
  quickblank, constantshow, jumpyscrolling, stateflags, minibar.
- Mouse click/move/double-click mapping, bracketed paste, Shift selections.

## Phase 4 — syntax highlighting and key rebinding

- `syntax` matching by filename regex, `header` first-line regex, `default`.
- `color`/`icolor` rules, bright/light attributes, named 256-colour palette,
  `#RGB`, backgrounds-only (`color ,green`), multiline start/end spans.
- Key map with every nano 7.2 default binding from the reference table, plus
  nanorc `bind`/`unbind` across menus and all function names.
- Toggle M-Y, `-Y/--syntax`, tabgives.

## Phase 5 — rendered GitHub Markdown preview

- `pulldown-cmark` with GFM tables, strikethrough, task lists, footnotes,
  alerts/block quotes, autolinks, HTML passthrough fallback, inline/display math.
- Terminal styling: headings with underline hierarchy, emphasis, strong,
  strikethrough, inline code, links with URL footnotes, lists and nesting,
  task checkboxes, blockquotes with bars, code blocks, tables with box drawing
  and alignment, footnotes, horizontal rules, YAML front matter.
- Word wrapping at display width, Unicode width, scrollable preview overlay in
  the edit window, title/status/help updated only while preview is active.
- `M-1` toggles preview and back; `M-2` cycles image mode
  (auto → graphics → blocks → off).

## Phase 6 — Mermaid, KaTeX and terminal images

- Mermaid: text layout via `vt-mermaid` (flowchart, sequence, state, class, ER,
  block, architecture, timeline, gitGraph, gantt); SVG rasterisation via
  `oxmaid` + `resvg`; half-block truecolour fallback for remaining diagram
  types; graphics-protocol PNG blocks when a picture-capable terminal is active.
- KaTeX: parse/validate LaTeX with `katex-rs`, obtain MathML, and convert the
  presentation MathML tree into a 2D terminal typesetter (fractions, radicals,
  scripts, under/over, tables/matrices, accents, scalable delimiters, operators,
  Greek/symbols, spacing, text). Inline and display math, ` ```math ` blocks.
- Images: local Markdown image paths relative to the document, PNG/JPEG/GIF/WebP
  decode, aspect-preserving resize; Kitty graphics protocol, iTerm2 inline
  images, Sixel, truecolour half-block fallback, text placeholder when disabled.
- Never block or crash on a broken image/diagram/math expression; render an
  explicit, styled error block.

## Phase 7 — verification, packaging, documentation

- Unit tests for document model, config parsing against real `.nanorc` files,
  syntax rules, Markdown, MathML typesetting, Mermaid, image scaling.
- Headless UI snapshot tests at 80×24 and other sizes for parity chrome.
- PTY/tmux integration tests: launch real `nanomd` and compare behaviour with
  `nano 7.2` for startup, editing, shortcuts, prompts, help, search, replace,
  writeout, exit, menus, multibuffer, preview.
- `cargo test`, `cargo clippy` (where available), `cargo build --release`.
- README with usage, shortcuts table, nanorc compatibility, preview feature
  guide, terminal image support matrix, install (`install.sh`, optional `nano`
  symlink), and an honest parity notes section.
- Final git commits; clean working tree.
