/**
 * editor.js — Raw editor logic
 * Handles: textarea, line number gutter sync, 80-column ruler, Tab key
 * Theme: Dracula (all styling via CSS variables)
 */

// ── State ──────────────────────────────────────────────────────
let rulerEnabled = true;
let rulerPosition = 80; // column width
let currentLineIndex = 0;
let undoStack = [];
let redoStack = [];
let isUndoRedoing = false;
let undoTimeout = null;
const maxStackSize = 100;

// ── DOM References (set during init) ──────────────────────────
let textarea = null;
let gutter = null;
let ruler = null;
let editorWrapper = null;

// Cache for char width measurement
let charWidth = 0;

/**
 * Initialize the editor module.
 * @param {Object} refs - { textarea, gutter, ruler, editorWrapper }
 */
export function initEditor(refs) {
  textarea = refs.textarea;
  gutter = refs.gutter;
  ruler = refs.ruler;
  editorWrapper = refs.editorWrapper;

  measureCharWidth();
  updateLineNumbers();
  updateRuler();

  // Save the initial state
  saveState();

  // Sync scroll between gutter and textarea
  textarea.addEventListener('scroll', () => {
    gutter.scrollTop = textarea.scrollTop;
  });

  // Update gutter and cursor position on every input
  textarea.addEventListener('input', () => {
    updateLineNumbers();
    dispatchCursorChange();

    if (!isUndoRedoing) {
      clearTimeout(undoTimeout);
      undoTimeout = setTimeout(() => {
        saveState();
      }, 500);
    }
  });

  // Update active line on cursor move
  textarea.addEventListener('keyup', dispatchCursorChange);
  textarea.addEventListener('mouseup', dispatchCursorChange);
  textarea.addEventListener('click', dispatchCursorChange);

  // Tab key: insert 4 spaces (like most code editors)
  textarea.addEventListener('keydown', (e) => {
    if (e.key === 'Tab') {
      e.preventDefault();
      saveState();
      const start = textarea.selectionStart;
      const end = textarea.selectionEnd;
      const val = textarea.value;
      textarea.value = val.substring(0, start) + '    ' + val.substring(end);
      textarea.selectionStart = textarea.selectionEnd = start + 4;
      textarea.dispatchEvent(new Event('input'));
    }
  });

  // Recalculate ruler on window resize
  window.addEventListener('resize', () => {
    measureCharWidth();
    updateRuler();
  });
}

/**
 * Measure a single monospace character width in pixels.
 * Uses an offscreen canvas for pixel-perfect measurement.
 */
function measureCharWidth() {
  if (!textarea) return;
  const style = window.getComputedStyle(textarea);
  const canvas = document.createElement('canvas');
  const ctx = canvas.getContext('2d');
  ctx.font = `${style.fontSize} ${style.fontFamily}`;
  charWidth = ctx.measureText('M').width;
}

/**
 * Rebuild the line number gutter to match current textarea content.
 * Highlights the line at the current cursor position.
 */
export function updateLineNumbers() {
  if (!textarea || !gutter) return;

  const lines = textarea.value.split('\n');
  const totalLines = lines.length;

  // Determine current line
  const cursorPos = textarea.selectionStart;
  const textBefore = textarea.value.substring(0, cursorPos);
  currentLineIndex = textBefore.split('\n').length - 1;

  // Build gutter HTML efficiently
  const fragments = [];
  for (let i = 0; i < totalLines; i++) {
    const isActive = i === currentLineIndex ? ' active' : '';
    fragments.push(`<span class="line-num${isActive}">${i + 1}</span>`);
  }
  gutter.innerHTML = fragments.join('');

  // Sync scroll
  gutter.scrollTop = textarea.scrollTop;
}

/**
 * Position the 80-column ruler based on measured char width.
 */
export function updateRuler() {
  if (!ruler || !editorWrapper) return;

  if (!rulerEnabled) {
    ruler.classList.add('hidden');
    return;
  }

  ruler.classList.remove('hidden');

  // Get textarea padding
  const style = window.getComputedStyle(textarea);
  const paddingLeft = parseFloat(style.paddingLeft) || 0;

  // Ruler left = gutter width + textarea padding + (column * charWidth)
  const left = paddingLeft + rulerPosition * charWidth;
  ruler.style.left = left + 'px';
}

/**
 * Toggle the 80-column ruler visibility.
 * @returns {boolean} new state (true = visible)
 */
export function toggleRuler() {
  rulerEnabled = !rulerEnabled;
  updateRuler();
  return rulerEnabled;
}

/**
 * Set editor content programmatically (e.g. when opening a file).
 * @param {string} content
 */
export function setContent(content) {
  if (!textarea) return;
  textarea.value = content;

  // Reset undo/redo stacks for new file
  undoStack = [];
  redoStack = [];
  saveState();

  updateLineNumbers();
  textarea.dispatchEvent(new Event('input'));
}

/**
 * Get current editor content.
 * @returns {string}
 */
export function getContent() {
  return textarea ? textarea.value : '';
}

/**
 * Get cursor line and column (1-indexed).
 * @returns {{ line: number, col: number, totalLines: number }}
 */
export function getCursorPosition() {
  if (!textarea) return { line: 1, col: 1, totalLines: 1 };
  const pos = textarea.selectionStart;
  const textBefore = textarea.value.substring(0, pos);
  const lines = textBefore.split('\n');
  const line = lines.length;
  const col = lines[lines.length - 1].length + 1;
  const totalLines = textarea.value.split('\n').length;
  return { line, col, totalLines };
}

/**
 * Scroll to and position cursor at a specific line number.
 * @param {number} lineNum - 1-indexed
 */
export function goToLine(lineNum) {
  if (!textarea) return;
  const lines = textarea.value.split('\n');
  const target = Math.max(1, Math.min(lineNum, lines.length));

  // Calculate character offset
  let charOffset = 0;
  for (let i = 0; i < target - 1; i++) {
    charOffset += lines[i].length + 1; // +1 for \n
  }

  textarea.focus();
  textarea.selectionStart = textarea.selectionEnd = charOffset;

  // Scroll into view
  const lineHeight = parseFloat(window.getComputedStyle(textarea).lineHeight);
  textarea.scrollTop = (target - 1) * lineHeight - textarea.clientHeight / 2;

  updateLineNumbers();
  dispatchCursorChange();
}

/**
 * Dispatch custom cursor-change event so status bar and gutter can update.
 */
function dispatchCursorChange() {
  updateLineNumbers();
  const pos = getCursorPosition();
  document.dispatchEvent(new CustomEvent('cursor-change', { detail: pos }));
}

// ── Custom Undo/Redo & Utility Operations ───────────────────────

export function saveState() {
  if (!textarea) return;
  const content = textarea.value;
  const selStart = textarea.selectionStart;
  const selEnd = textarea.selectionEnd;

  if (undoStack.length > 0) {
    const last = undoStack[undoStack.length - 1];
    if (last.content === content) return;
  }

  undoStack.push({ content, selStart, selEnd });
  if (undoStack.length > maxStackSize) {
    undoStack.shift();
  }
  redoStack = [];
}

export function undo() {
  if (!textarea || undoStack.length <= 1) return;
  isUndoRedoing = true;
  const current = undoStack.pop();
  redoStack.push(current);

  const previous = undoStack[undoStack.length - 1];
  textarea.value = previous.content;
  textarea.selectionStart = previous.selStart;
  textarea.selectionEnd = previous.selEnd;

  textarea.focus();
  updateLineNumbers();
  dispatchCursorChange();
  textarea.dispatchEvent(new Event('input'));
  isUndoRedoing = false;
}

export function redo() {
  if (!textarea || redoStack.length === 0) return;
  isUndoRedoing = true;
  const next = redoStack.pop();
  undoStack.push(next);

  textarea.value = next.content;
  textarea.selectionStart = next.selStart;
  textarea.selectionEnd = next.selEnd;

  textarea.focus();
  updateLineNumbers();
  dispatchCursorChange();
  textarea.dispatchEvent(new Event('input'));
  isUndoRedoing = false;
}

export function beginningOfLine() {
  if (!textarea) return;
  const pos = textarea.selectionStart;
  const val = textarea.value;
  const lineStart = val.lastIndexOf('\n', pos - 1) + 1;
  textarea.selectionStart = textarea.selectionEnd = lineStart;
  dispatchCursorChange();
}

export function endOfLine() {
  if (!textarea) return;
  const pos = textarea.selectionStart;
  const val = textarea.value;
  let lineEnd = val.indexOf('\n', pos);
  if (lineEnd === -1) lineEnd = val.length;
  textarea.selectionStart = textarea.selectionEnd = lineEnd;
  dispatchCursorChange();
}

export function justifyParagraph() {
  if (!textarea) return;
  saveState();
  const val = textarea.value;
  const pos = textarea.selectionStart;

  let start = val.lastIndexOf('\n\n', pos - 1);
  if (start === -1) {
    start = 0;
  } else {
    start += 2;
  }

  let end = val.indexOf('\n\n', pos);
  if (end === -1) {
    end = val.length;
  }

  const paragraphText = val.substring(start, end).replace(/\r?\n/g, ' ').trim();
  if (!paragraphText) return;

  const words = paragraphText.split(/\s+/);
  const lines = [];
  let currentLine = '';

  for (const word of words) {
    if (currentLine.length + word.length + 1 <= 80) {
      currentLine += (currentLine ? ' ' : '') + word;
    } else {
      lines.push(currentLine);
      currentLine = word;
    }
  }
  if (currentLine) {
    lines.push(currentLine);
  }

  const justifiedText = lines.join('\n');
  textarea.value = val.substring(0, start) + justifiedText + val.substring(end);
  textarea.selectionStart = textarea.selectionEnd = start + justifiedText.length;
  textarea.dispatchEvent(new Event('input'));
}

export function commentUncomment() {
  if (!textarea) return;
  saveState();
  const start = textarea.selectionStart;
  const end = textarea.selectionEnd;
  const val = textarea.value;

  if (start !== end) {
    const selection = val.substring(start, end);
    const trimmed = selection.trim();
    if (trimmed.startsWith('<!--') && trimmed.endsWith('-->')) {
      const uncommented = trimmed.slice(4, -3).trim();
      textarea.value = val.substring(0, start) + uncommented + val.substring(end);
      textarea.selectionStart = start;
      textarea.selectionEnd = start + uncommented.length;
    } else {
      const commented = `<!-- ${selection} -->`;
      textarea.value = val.substring(0, start) + commented + val.substring(end);
      textarea.selectionStart = start;
      textarea.selectionEnd = start + commented.length;
    }
  } else {
    const pos = textarea.selectionStart;
    const lineStart = val.lastIndexOf('\n', pos - 1) + 1;
    let lineEnd = val.indexOf('\n', pos);
    if (lineEnd === -1) lineEnd = val.length;

    const line = val.substring(lineStart, lineEnd);
    const trimmed = line.trim();

    let newLine = '';
    if (trimmed.startsWith('<!--') && trimmed.endsWith('-->')) {
      const commentContent = trimmed.slice(4, -3).trim();
      const indent = line.match(/^\s*/)[0];
      newLine = indent + commentContent;
    } else {
      const indent = line.match(/^\s*/)[0];
      const content = line.substring(indent.length);
      newLine = indent + `<!-- ${content} -->`;
    }

    textarea.value = val.substring(0, lineStart) + newLine + val.substring(lineEnd);
    textarea.selectionStart = textarea.selectionEnd = lineStart + newLine.length;
  }

  textarea.dispatchEvent(new Event('input'));
}

export function insertImageMarkdown(path, alt = 'imagem') {
  if (!textarea) return;
  saveState();
  const start = textarea.selectionStart;
  const end = textarea.selectionEnd;
  const val = textarea.value;

  let url = path;
  if (path.startsWith('/') || path.match(/^[a-zA-Z]:\\/)) {
    url = `file://${path}`;
  }

  const imgMarkdown = `![${alt}](${url})`;
  textarea.value = val.substring(0, start) + imgMarkdown + val.substring(end);
  textarea.selectionStart = textarea.selectionEnd = start + imgMarkdown.length;
  textarea.dispatchEvent(new Event('input'));
}

export function goToFirstLine() {
  if (!textarea) return;
  textarea.focus();
  textarea.selectionStart = textarea.selectionEnd = 0;
  textarea.scrollTop = 0;
  dispatchCursorChange();
}

export function goToLastLine() {
  if (!textarea) return;
  textarea.focus();
  textarea.selectionStart = textarea.selectionEnd = textarea.value.length;
  textarea.scrollTop = textarea.scrollHeight;
  dispatchCursorChange();
}

export function justifyBuffer() {
  if (!textarea) return;
  saveState();
  const val = textarea.value;
  
  const paragraphs = val.split('\n\n');
  const justifiedParagraphs = paragraphs.map(paragraphText => {
    const cleanText = paragraphText.replace(/\r?\n/g, ' ').trim();
    if (!cleanText) return '';
    
    const words = cleanText.split(/\s+/);
    const lines = [];
    let currentLine = '';
    
    for (const word of words) {
      if (currentLine.length + word.length + 1 <= 80) {
        currentLine += (currentLine ? ' ' : '') + word;
      } else {
        lines.push(currentLine);
        currentLine = word;
      }
    }
    if (currentLine) {
      lines.push(currentLine);
    }
    return lines.join('\n');
  });
  
  const newContent = justifiedParagraphs.join('\n\n');
  textarea.value = newContent;
  textarea.selectionStart = textarea.selectionEnd = 0;
  textarea.dispatchEvent(new Event('input'));
}

