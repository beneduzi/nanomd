# Architecture

`nanomd` is split into a pure library (`src/lib.rs`) and a thin terminal binary
(`src/main.rs`). The library modules are independent enough to be unit-tested
without a TTY.

The repository is a Cargo workspace with the root `nanomd` package (TUI + core)
as the default member and `gui/src-tauri` as the `nanomd-gui` package (Tauri
backend). The GUI's frontend assets live in `gui/src/`, use vendored browser
libraries for HTML/KaTeX/Mermaid preview, and call Tauri IPC commands; those
commands stay thin and reuse the root core for CLI parsing. Running
`cargo build` / `cargo test --lib` in the repository root builds only the TUI
package.

| Module | Responsibility |
|---|---|
| `style.rs` | Shared `Color`/`Style`/`InterfaceColors`. |
| `settings.rs` | All nano runtime options, defaults, `set`/`unset` application, colour parsing. |
| `options.rs` | nano 9.4 command-line parser (`Cli`, `FileArg`, help/version text). |
| `config.rs` | `.nanorc` parser and loader; syntax definitions, bindings, includes. |
| `syntax.rs` | Syntax matching and per-character highlighting from `ColorRule`s. |
| `document.rs` | Pure editing model: lines, cursor, marks, cutbuffer, undo/redo, motions, search/replace helpers, justify, indent/comment, anchors, file-format conversion. |
| `keys.rs` | Canonical key chords, default nano 9.4 key map (classic and modern), action names for `bind`/`unbind`. |
| `ui.rs` | Cell grid, diff renderer, nano chrome, preview/editor paint helpers. |
| `preview.rs` | Shared preview data model (`Line`, `Span`, `ImageBlock`, `PreviewRow`, `PreviewConfig`). |
| `image_render.rs` | Image decode/rasterise/resize, half-block fallback, Kitty/iTerm2/Sixel emitters, protocol detection. |
| `mermaid.rs` | Mermaid → text or picture rows. |
| `math.rs` | KaTeX (via `katex-rs` MathML) → 2D Unicode terminal typesetting. |
| `markdown.rs` | GitHub-flavoured Markdown → `PreviewDoc`. |
| `app.rs` | Interactive state machine: prompts, menus, buffers, command dispatch, every nano command + preview. |
| `app/render.rs` | Chrome, editor, prompt, browser, help and preview painting onto `ui::Screen`. |
| `main.rs` | CLI entry, config load, terminal setup/teardown, exit codes. |
| `gui/src/` | Tauri GUI frontend (vanilla ES modules + CSS + vendored marked/KaTeX/Mermaid). |
| `gui/src-tauri/` | `nanomd-gui` Tauri backend crate; its commands use the root `nanomd` core (e.g. `options::parse_cli`). |
| `tests/*.py` | tmux PTY parity tests against GNU nano 9.4, preview and feature suites. |

## Data flow

```
argv ──options::parse_cli──▶ Cli
                              │
/etc/nanorc, ~/.nanorc ──config::Config::load──▶ Config { settings, syntaxes, bindings }
                              │
files ──document::Document────▶ buffers + undo + marks/cutbuffer
                              │
keys::KeyEvent ──keys::keymap/Action──▶ app::App
                              │
         ┌────────────────────┴──────────────────┐
         ▼                                       ▼
   ui::Screen (nano chrome)           preview::PreviewDoc
         │                          (markdown → mermaid/math/image)
         └──────────────► crossterm backend ◄────┘
```

## Key invariants

- `Document.lines.join("\n")` round-trips file content exactly; a trailing empty
  line is nano's "magic line". Cursor columns are UTF-8 byte offsets at char
  boundaries. `Pos` ordering is line then column.
- A mark selects the half-open range between mark and cursor. Plain typing,
  Enter, Tab, Backspace and Delete replace the marked range.
- Any change pushes an undo snapshot (capped) and clears redo; `modified` is set.
- The editor does not read or execute anything from Markdown/Mermaid/LaTeX;
  preview features are pure rendering. External commands are only run through
  nano's explicit Execute/Spell/Linter/Formatter commands.
- No module panics on malformed files/configuration/markup; errors become
  warnings or styled status messages.
