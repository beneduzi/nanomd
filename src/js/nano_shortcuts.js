/**
 * nano_shortcuts.js — GNU Nano-compatible keyboard shortcut engine
 *
 * Implements the classic Nano keybinding set:
 *   Ctrl+G  — Get Help
 *   Ctrl+O  — WriteOut (Save)
 *   Ctrl+R  — Read File (Open)
 *   Ctrl+W  — Where Is (Search)
 *   Ctrl+K  — Cut Text (line or selection → cut buffer)
 *   Ctrl+U  — Uncut Text (paste from cut buffer)
 *   Ctrl+_  — Go to Line
 *   Ctrl+X  — Exit
 *   Ctrl+Shift+C — Toggle 80-column ruler
 *
 * All browser default behaviors for these combos are prevented.
 */

// ── Cut Buffer (Nano's kill-ring is a single slot) ─────────────
let cutBuffer = '';

/**
 * Initialize the Nano shortcut engine.
 * @param {Object} handlers - Callback functions for each shortcut action
 * @param {Function} handlers.onHelp       - Ctrl+G
 * @param {Function} handlers.onSave       - Ctrl+O
 * @param {Function} handlers.onOpen       - Ctrl+R
 * @param {Function} handlers.onSearch     - Ctrl+W
 * @param {Function} handlers.onGoToLine   - Ctrl+_
 * @param {Function} handlers.onExit       - Ctrl+X
 * @param {Function} handlers.onToggleRuler - Ctrl+Shift+C
 * @param {HTMLTextAreaElement} handlers.textarea - The editor element
 */
export function initNanoShortcuts(handlers) {
  const { onHelp, onSave, onOpen, onSearch, onGoToLine, onExit, onToggleRuler, textarea } = handlers;

  document.addEventListener('keydown', (e) => {
    // Only handle Ctrl combos, no Alt/Meta
    if (!e.ctrlKey || e.altKey || e.metaKey) return;

    const key = e.key.toLowerCase();

    // Ctrl+Shift+C — Toggle column ruler
    if (e.shiftKey && e.key === 'C') {
      e.preventDefault();
      onToggleRuler?.();
      return;
    }

    // Skip Shift combos for the ones below (they use single keys)
    if (e.shiftKey) return;

    switch (key) {
      case 'g':
        // Ctrl+G — Get Help
        e.preventDefault();
        onHelp?.();
        break;

      case 'o':
        // Ctrl+O — WriteOut (save)
        e.preventDefault();
        onSave?.();
        break;

      case 'r':
        // Ctrl+R — Read File (open)
        e.preventDefault();
        onOpen?.();
        break;

      case 'w':
        // Ctrl+W — Where Is (search)
        e.preventDefault();
        onSearch?.();
        break;

      case 'k':
        // Ctrl+K — Cut current line or selection into cutBuffer
        e.preventDefault();
        if (textarea) {
          cutLine(textarea);
          textarea.dispatchEvent(new Event('input'));
        }
        break;

      case 'u':
        // Ctrl+U — Uncut (paste) from cutBuffer
        e.preventDefault();
        if (textarea && cutBuffer) {
          pasteFromCutBuffer(textarea);
          textarea.dispatchEvent(new Event('input'));
        }
        break;

      case '_':
        // Ctrl+_ — Go to Line
        e.preventDefault();
        onGoToLine?.();
        break;

      case 'x':
        // Ctrl+X — Exit
        e.preventDefault();
        onExit?.();
        break;
    }
  });
}

// ── Cut / Uncut Helpers ─────────────────────────────────────────

/**
 * Cut the current line (or selection) into the cut buffer.
 * Mimics Nano's ^K behavior:
 * - If text is selected: cut the selection.
 * - If no selection: cut the entire current line (including its newline).
 * Consecutive ^K calls append to the buffer (like Nano).
 * @param {HTMLTextAreaElement} textarea
 */
function cutLine(textarea) {
  const start = textarea.selectionStart;
  const end = textarea.selectionEnd;
  const val = textarea.value;

  if (start !== end) {
    // Selection: cut selected text
    cutBuffer = val.substring(start, end);
    textarea.value = val.substring(0, start) + val.substring(end);
    textarea.selectionStart = textarea.selectionEnd = start;
  } else {
    // No selection: cut current line
    const lines = val.split('\n');
    const textBefore = val.substring(0, start);
    const lineIdx = textBefore.split('\n').length - 1;

    // Store cut content (with newline at end)
    cutBuffer = lines[lineIdx] + (lineIdx < lines.length - 1 ? '\n' : '');

    // Remove that line
    lines.splice(lineIdx, 1);
    textarea.value = lines.join('\n');

    // Place cursor at start of next line (or same position if it was last line)
    let newPos = 0;
    for (let i = 0; i < Math.min(lineIdx, lines.length); i++) {
      newPos += lines[i].length + 1;
    }
    textarea.selectionStart = textarea.selectionEnd = newPos;
  }
}

/**
 * Paste cutBuffer content at the current cursor position.
 * Mimics Nano's ^U behavior.
 * @param {HTMLTextAreaElement} textarea
 */
function pasteFromCutBuffer(textarea) {
  const start = textarea.selectionStart;
  const val = textarea.value;
  const newVal = val.substring(0, start) + cutBuffer + val.substring(start);
  textarea.value = newVal;
  textarea.selectionStart = textarea.selectionEnd = start + cutBuffer.length;
}

/**
 * Get the current cut buffer content (for status display).
 * @returns {string}
 */
export function getCutBuffer() {
  return cutBuffer;
}

/**
 * Clear the cut buffer (e.g. on file close).
 */
export function clearCutBuffer() {
  cutBuffer = '';
}
