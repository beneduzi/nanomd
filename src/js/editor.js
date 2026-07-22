/**
 * editor.js — Raw editor logic
 * Handles: textarea, line number gutter sync, 80-column ruler, Tab key
 * Theme: Dracula (all styling via CSS variables)
 */

// ── State ──────────────────────────────────────────────────────
let rulerEnabled = true;
let rulerPosition = 80; // column width
let currentLineIndex = 0;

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

  // Sync scroll between gutter and textarea
  textarea.addEventListener('scroll', () => {
    gutter.scrollTop = textarea.scrollTop;
  });

  // Update gutter and cursor position on every input
  textarea.addEventListener('input', () => {
    updateLineNumbers();
    dispatchCursorChange();
  });

  // Update active line on cursor move
  textarea.addEventListener('keyup', dispatchCursorChange);
  textarea.addEventListener('mouseup', dispatchCursorChange);
  textarea.addEventListener('click', dispatchCursorChange);

  // Tab key: insert 4 spaces (like most code editors)
  textarea.addEventListener('keydown', (e) => {
    if (e.key === 'Tab') {
      e.preventDefault();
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
