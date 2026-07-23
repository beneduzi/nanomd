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

// ── State ──────────────────────────────────────────────────────
let cutBuffer = '';
let lastActionWasCut = false;

export function initNanoShortcuts(handlers) {
  const {
    onHelp, onSave, onOpen, onSearch, onGoToLine, onExit, onPrint, onToggleRuler,
    onUndo, onRedo, onBeginningOfLine, onEndOfLine, onJustifyParagraph,
    onCommentUncomment, onReplace, onInsertImage, onFullJustify, onFirstLine, onLastLine, textarea
  } = handlers;

  document.addEventListener('keydown', (e) => {
    const key = e.key.toLowerCase();

    // Reset consecutive cut state on any keydown that is not Ctrl+K
    if (!(e.ctrlKey && key === 'k')) {
      lastActionWasCut = false;
    }

    // Ctrl+Shift combos
    if (e.ctrlKey && e.shiftKey) {
      if (key === 'c') {
        e.preventDefault();
        onToggleRuler?.();
        return;
      }
      if (key === 'i') {
        e.preventDefault();
        onInsertImage?.();
        return;
      }
    }

    // Alt combos (Meta)
    if (e.altKey && !e.ctrlKey && !e.metaKey) {
      switch (key) {
        case 'u':
          e.preventDefault();
          onUndo?.();
          break;
        case 'e':
          e.preventDefault();
          onRedo?.();
          break;
        case '3':
          e.preventDefault();
          onCommentUncomment?.();
          break;
        case '6':
          e.preventDefault();
          if (textarea) {
            copyLine(textarea);
          }
          break;
        case 'j':
          e.preventDefault();
          onFullJustify?.();
          break;
        case '\\':
          e.preventDefault();
          onFirstLine?.();
          break;
        case '/':
          e.preventDefault();
          onLastLine?.();
          break;
      }
      return;
    }

    // Ctrl combos
    if (e.ctrlKey && !e.altKey && !e.metaKey) {
      // Allow Shift only for '_' (which is Shift + '-' on most keyboards)
      if (e.shiftKey && e.key !== '_') return;

      switch (key) {
        case 'g':
          e.preventDefault();
          onHelp?.();
          break;
        case 'o':
          e.preventDefault();
          onSave?.();
          break;
        case 'r':
          e.preventDefault();
          onOpen?.();
          break;
        case 'w':
          e.preventDefault();
          onSearch?.();
          break;
        case 'p':
          e.preventDefault();
          onPrint?.();
          break;
        case 'k':
          e.preventDefault();
          if (textarea) {
            cutLine(textarea, lastActionWasCut);
            lastActionWasCut = true;
            textarea.dispatchEvent(new Event('input'));
          }
          break;
        case 'u':
          e.preventDefault();
          if (textarea && getCutBuffer()) {
            pasteFromCutBuffer(textarea);
            textarea.dispatchEvent(new Event('input'));
          }
          break;
        case '_':
          e.preventDefault();
          onGoToLine?.();
          break;
        case 'x':
          e.preventDefault();
          onExit?.();
          break;
        case 'a':
          e.preventDefault();
          onBeginningOfLine?.();
          break;
        case 'e':
          e.preventDefault();
          onEndOfLine?.();
          break;
        case 'j':
          e.preventDefault();
          onJustifyParagraph?.();
          break;
        case '\\':
          e.preventDefault();
          onReplace?.();
          break;
      }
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
function cutLine(textarea, append) {
  const start = textarea.selectionStart;
  const end = textarea.selectionEnd;
  const val = textarea.value;

  if (start !== end) {
    // Selection: always overwrite
    cutBuffer = val.substring(start, end);
    textarea.value = val.substring(0, start) + val.substring(end);
    textarea.selectionStart = textarea.selectionEnd = start;
  } else {
    // No selection: cut current line
    const lines = val.split('\n');
    const textBefore = val.substring(0, start);
    const lineIdx = textBefore.split('\n').length - 1;

    const cutText = lines[lineIdx] + (lineIdx < lines.length - 1 ? '\n' : '');
    if (append) {
      cutBuffer += cutText;
    } else {
      cutBuffer = cutText;
    }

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
 * Copy the current line (or selection) into the cut buffer.
 * Mimics Nano's M-6 behavior.
 * @param {HTMLTextAreaElement} textarea
 */
function copyLine(textarea) {
  const start = textarea.selectionStart;
  const end = textarea.selectionEnd;
  const val = textarea.value;

  if (start !== end) {
    cutBuffer = val.substring(start, end);
  } else {
    const lines = val.split('\n');
    const textBefore = val.substring(0, start);
    const lineIdx = textBefore.split('\n').length - 1;
    cutBuffer = lines[lineIdx] + (lineIdx < lines.length - 1 ? '\n' : '');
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
