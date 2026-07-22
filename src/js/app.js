/**
 * app.js — Markdowsando application orchestrator
 *
 * Responsibilities:
 *   - Build and mount the full UI DOM (split screen, gutter, ruler, statusbar, modals)
 *   - Initialize editor, preview, and shortcut modules
 *   - Connect Tauri IPC for file operations
 *   - Manage application state (current file, modified flag)
 *   - Wire up GNU Nano shortcuts to UI actions
 *   - Show toast notifications
 *
 * Architecture: Vanilla JS ES module — no framework, no build step required.
 */

import { initEditor, setContent, getContent, getCursorPosition, goToLine, toggleRuler, updateLineNumbers, updateRuler } from './editor.js';
import { initPreview, scheduleRender } from './preview.js';
import { initNanoShortcuts } from './nano_shortcuts.js';

// ── Application State ──────────────────────────────────────────
const state = {
  currentFilePath: null,   // Absolute path of currently open file
  currentFileName: null,   // Display name (basename)
  isModified: false,       // Unsaved changes flag
  rulerVisible: true,      // 80-column ruler toggle
};

// ── Tauri IPC bridge ──────────────────────────────────────────
// __TAURI__ is injected by Tauri's WebView when withGlobalTauri is enabled
// We wrap it for safety
async function invoke(cmd, args = {}) {
  if (typeof window.__TAURI__ !== 'undefined') {
    return window.__TAURI__.core.invoke(cmd, args);
  }
  // Dev fallback when running outside Tauri (plain browser for testing)
  console.warn('[IPC] Tauri not available, command:', cmd, args);
  throw new Error('Tauri IPC not available');
}

// ── DOM Builder ────────────────────────────────────────────────

function buildUI() {
  const root = document.getElementById('app-root');
  root.innerHTML = `
    <div id="split-container">

      <!-- LEFT: Raw Editor Panel -->
      <div id="editor-panel">
        <div id="line-gutter" aria-hidden="true"></div>
        <div id="editor-wrapper">
          <div id="column-ruler" aria-hidden="true"></div>
          <textarea
            id="raw-editor"
            spellcheck="false"
            autocomplete="off"
            autocorrect="off"
            autocapitalize="off"
            aria-label="Editor de Markdown"
            placeholder="Comece a escrever Markdown aqui, ou abra um arquivo com Ctrl+R..."
          ></textarea>
        </div>
      </div>

      <!-- RIGHT: Preview Panel -->
      <div id="preview-panel">
        <div id="preview-content" aria-live="polite"></div>
      </div>

    </div>

    <!-- NANO STATUS BAR -->
    <div id="statusbar" role="toolbar" aria-label="Barra de atalhos GNU Nano">
      <span class="status-key" id="sb-help"    title="Ctrl+G - Ajuda">    <span class="key">^G</span><span class="label">Ajuda</span></span>
      <span class="status-key" id="sb-save"    title="Ctrl+O - Salvar">   <span class="key">^O</span><span class="label">Salvar</span></span>
      <span class="status-key" id="sb-open"    title="Ctrl+R - Abrir">    <span class="key">^R</span><span class="label">Abrir</span></span>
      <span class="status-key" id="sb-search"  title="Ctrl+W - Buscar">   <span class="key">^W</span><span class="label">Buscar</span></span>
      <span class="status-key" id="sb-cut"     title="Ctrl+K - Recortar"> <span class="key">^K</span><span class="label">Recortar</span></span>
      <span class="status-key" id="sb-uncut"   title="Ctrl+U - Colar">    <span class="key">^U</span><span class="label">Colar</span></span>
      <span class="status-key" id="sb-goto"    title="Ctrl+_ - Ir à Linha"><span class="key">^_</span><span class="label">Ir à Linha</span></span>
      <span class="status-key" id="sb-exit"    title="Ctrl+X - Sair">     <span class="key">^X</span><span class="label">Sair</span></span>
      <span class="status-modified" id="status-modified" aria-live="polite"></span>
      <span class="status-filename" id="status-filename">Sem arquivo</span>
      <span class="status-info" id="status-cursor">Lin 1, Col 1</span>
    </div>

    <!-- Toast notification -->
    <div id="toast" role="status" aria-live="assertive"></div>

    <!-- MODAL: Search (Ctrl+W) -->
    <div class="modal-overlay" id="modal-search" role="dialog" aria-modal="true" aria-label="Buscar">
      <div class="nano-bar-modal">
        <span class="prompt-label">Buscar:</span>
        <input type="text" id="search-input" placeholder="Texto para buscar..." aria-label="Texto de busca" />
        <span class="hint">Enter: próximo · Esc: fechar</span>
      </div>
    </div>

    <!-- MODAL: Go To Line (Ctrl+_) -->
    <div class="modal-overlay" id="modal-goto" role="dialog" aria-modal="true" aria-label="Ir à linha">
      <div class="nano-bar-modal">
        <span class="prompt-label">Ir à linha:</span>
        <input type="number" id="goto-input" min="1" placeholder="Número da linha..." aria-label="Número da linha" />
        <span class="hint">Enter: ir · Esc: fechar</span>
      </div>
    </div>

    <!-- MODAL: Open File (Ctrl+R) -->
    <div class="modal-overlay" id="modal-open" role="dialog" aria-modal="true" aria-label="Abrir arquivo">
      <div class="nano-bar-modal">
        <span class="prompt-label">Abrir arquivo:</span>
        <input type="text" id="open-input" placeholder="/caminho/para/arquivo.md" aria-label="Caminho do arquivo" />
        <span class="hint">Enter: abrir · Esc: fechar</span>
      </div>
    </div>

    <!-- MODAL: Save As (Ctrl+O, no file) -->
    <div class="modal-overlay" id="modal-saveas" role="dialog" aria-modal="true" aria-label="Salvar como">
      <div class="nano-bar-modal">
        <span class="prompt-label">Salvar como:</span>
        <input type="text" id="saveas-input" placeholder="/caminho/para/novo-arquivo.md" aria-label="Caminho para salvar" />
        <span class="hint">Enter: salvar · Esc: fechar</span>
      </div>
    </div>

    <!-- MODAL: Help (Ctrl+G) -->
    <div class="center-modal" id="modal-help" role="dialog" aria-modal="true" aria-label="Ajuda">
      <div class="center-modal-box">
        <h2>⌨ Atalhos de Teclado — Markdowsando</h2>
        <table>
          <thead>
            <tr><th>Atalho</th><th>Ação</th></tr>
          </thead>
          <tbody>
            <tr><td>Ctrl+G</td><td>Ajuda — exibe esta janela</td></tr>
            <tr><td>Ctrl+O</td><td>WriteOut — salvar o arquivo atual</td></tr>
            <tr><td>Ctrl+R</td><td>Read File — abrir outro arquivo</td></tr>
            <tr><td>Ctrl+W</td><td>Where Is — buscar texto</td></tr>
            <tr><td>Ctrl+K</td><td>Cut Text — recortar linha/seleção</td></tr>
            <tr><td>Ctrl+U</td><td>Uncut Text — colar do buffer de recorte</td></tr>
            <tr><td>Ctrl+_</td><td>Go to Line — saltar para uma linha</td></tr>
            <tr><td>Ctrl+X</td><td>Exit — sair do Markdowsando</td></tr>
            <tr><td>Ctrl+Shift+C</td><td>Toggle Ruler — ativar/desativar guia de 80 col.</td></tr>
            <tr><td>Tab</td><td>Inserir 4 espaços de indentação</td></tr>
          </tbody>
        </table>
        <p class="close-hint">Pressione <strong>Esc</strong> ou <strong>Ctrl+G</strong> para fechar</p>
      </div>
    </div>
  `;
}

// ── State Helpers ──────────────────────────────────────────────

function setModified(mod) {
  state.isModified = mod;
  const el = document.getElementById('status-modified');
  if (el) el.textContent = mod ? '● ' : '';
}

function setCurrentFile(path, name) {
  state.currentFilePath = path;
  state.currentFileName = name;
  const el = document.getElementById('status-filename');
  if (el) el.textContent = name || 'Sem arquivo';
}

function updateCursorStatus() {
  const pos = getCursorPosition();
  const el = document.getElementById('status-cursor');
  if (el) el.textContent = `Lin ${pos.line}, Col ${pos.col}`;
}

// ── Toast ──────────────────────────────────────────────────────

let toastTimer = null;
function showToast(message, type = 'info', durationMs = 2500) {
  const toast = document.getElementById('toast');
  if (!toast) return;
  toast.textContent = message;
  toast.className = `show ${type}`;
  clearTimeout(toastTimer);
  toastTimer = setTimeout(() => {
    toast.className = '';
  }, durationMs);
}

// ── Modal Helpers ──────────────────────────────────────────────

function openModal(id, focusInputId) {
  // Close all modals first
  document.querySelectorAll('.modal-overlay, .center-modal').forEach(m => {
    m.classList.remove('active');
  });
  const modal = document.getElementById(id);
  if (!modal) return;
  modal.classList.add('active');
  if (focusInputId) {
    const input = document.getElementById(focusInputId);
    if (input) {
      input.value = '';
      setTimeout(() => input.focus(), 50);
    }
  }
}

function closeAllModals() {
  document.querySelectorAll('.modal-overlay, .center-modal').forEach(m => {
    m.classList.remove('active');
  });
  // Return focus to editor
  const editor = document.getElementById('raw-editor');
  if (editor) editor.focus();
}

// ── File Operations ────────────────────────────────────────────

async function openFile(path) {
  try {
    const content = await invoke('read_file_content', { path });
    const info = await invoke('file_info', { path });
    const [fullPath, basename] = info;
    setContent(content);
    setCurrentFile(fullPath, basename);
    setModified(false);
    scheduleRender(content);
    showToast(`Aberto: ${basename}`, 'success');
  } catch (err) {
    showToast(`Erro ao abrir: ${err}`, 'error', 4000);
  }
}

async function saveFile() {
  if (!state.currentFilePath) {
    // No file yet — show save-as dialog
    showSaveAsModal();
    return;
  }
  try {
    const content = getContent();
    await invoke('save_file_content', { path: state.currentFilePath, content });
    setModified(false);
    showToast(`Salvo: ${state.currentFileName}`, 'success');
  } catch (err) {
    showToast(`Erro ao salvar: ${err}`, 'error', 4000);
  }
}

async function saveFileAs(path) {
  try {
    const content = getContent();
    await invoke('save_file_content', { path, content });
    const info = await invoke('file_info', { path });
    const [fullPath, basename] = info;
    setCurrentFile(fullPath, basename);
    setModified(false);
    showToast(`Salvo como: ${basename}`, 'success');
  } catch (err) {
    showToast(`Erro ao salvar: ${err}`, 'error', 4000);
  }
}

// ── Modal UI Actions ───────────────────────────────────────────

function showHelpModal() {
  const help = document.getElementById('modal-help');
  if (!help) return;
  const isOpen = help.classList.contains('active');
  closeAllModals();
  if (!isOpen) help.classList.add('active');
}

function showSearchModal() {
  openModal('modal-search', 'search-input');
}

function showGoToLineModal() {
  openModal('modal-goto', 'goto-input');
}

function showOpenFileModal() {
  openModal('modal-open', 'open-input');
}

function showSaveAsModal() {
  const input = document.getElementById('saveas-input');
  if (input && state.currentFilePath) input.value = state.currentFilePath;
  openModal('modal-saveas', 'saveas-input');
}

// ── Search Functionality ───────────────────────────────────────

let lastSearchTerm = '';
let searchMatches = [];
let searchIndex = 0;

function performSearch(term) {
  const textarea = document.getElementById('raw-editor');
  if (!textarea || !term) return;
  lastSearchTerm = term;

  const text = textarea.value;
  const lower = text.toLowerCase();
  const lowerTerm = term.toLowerCase();
  searchMatches = [];
  let idx = lower.indexOf(lowerTerm);
  while (idx !== -1) {
    searchMatches.push(idx);
    idx = lower.indexOf(lowerTerm, idx + 1);
  }
  searchIndex = 0;
  jumpToMatch();
}

function jumpToMatch() {
  const textarea = document.getElementById('raw-editor');
  if (!textarea || searchMatches.length === 0) {
    showToast('Texto não encontrado', 'error');
    return;
  }
  const pos = searchMatches[searchIndex % searchMatches.length];
  textarea.focus();
  textarea.setSelectionRange(pos, pos + lastSearchTerm.length);

  // Scroll match into view
  const lineHeight = parseFloat(window.getComputedStyle(textarea).lineHeight);
  const textBefore = textarea.value.substring(0, pos);
  const lineNum = textBefore.split('\n').length;
  textarea.scrollTop = (lineNum - 1) * lineHeight - textarea.clientHeight / 3;
  updateLineNumbers();
  searchIndex++;
}

// ── Exit Handler ───────────────────────────────────────────────

async function handleExit() {
  if (state.isModified) {
    // Show a simple confirm in the statusbar area
    const confirmed = confirm(
      `O arquivo "${state.currentFileName || 'Sem arquivo'}" tem alterações não salvas.\nSair mesmo assim?`
    );
    if (!confirmed) return;
  }
  if (typeof window.__TAURI__ !== 'undefined') {
    await window.__TAURI__.core.invoke('plugin:window|close');
    window.__TAURI__.core.invoke('plugin:process|exit', { code: 0 }).catch(() => {
      window.close();
    });
  } else {
    window.close();
  }
}

// ── Wire Modal Inputs ──────────────────────────────────────────

function wireModals() {
  // Search modal
  document.getElementById('search-input')?.addEventListener('keydown', (e) => {
    if (e.key === 'Enter') {
      const term = e.target.value.trim();
      if (term) performSearch(term);
      else jumpToMatch();
      closeAllModals();
    }
    if (e.key === 'Escape') closeAllModals();
  });

  // Go to line modal
  document.getElementById('goto-input')?.addEventListener('keydown', (e) => {
    if (e.key === 'Enter') {
      const lineNum = parseInt(e.target.value, 10);
      if (!isNaN(lineNum) && lineNum > 0) {
        goToLine(lineNum);
        showToast(`Linha ${lineNum}`, 'info', 1200);
      }
      closeAllModals();
    }
    if (e.key === 'Escape') closeAllModals();
  });

  // Open file modal
  document.getElementById('open-input')?.addEventListener('keydown', async (e) => {
    if (e.key === 'Enter') {
      const path = e.target.value.trim();
      closeAllModals();
      if (path) await openFile(path);
    }
    if (e.key === 'Escape') closeAllModals();
  });

  // Save as modal
  document.getElementById('saveas-input')?.addEventListener('keydown', async (e) => {
    if (e.key === 'Enter') {
      const path = e.target.value.trim();
      closeAllModals();
      if (path) await saveFileAs(path);
    }
    if (e.key === 'Escape') closeAllModals();
  });

  // Close modals on overlay click
  document.querySelectorAll('.modal-overlay').forEach(overlay => {
    overlay.addEventListener('click', (e) => {
      if (e.target === overlay) closeAllModals();
    });
  });

  document.querySelectorAll('.center-modal').forEach(modal => {
    modal.addEventListener('click', (e) => {
      if (e.target === modal) closeAllModals();
    });
  });

  // Global Escape closes all modals
  document.addEventListener('keydown', (e) => {
    if (e.key === 'Escape') closeAllModals();
  });

  // Status bar button clicks
  document.getElementById('sb-help')?.addEventListener('click', showHelpModal);
  document.getElementById('sb-save')?.addEventListener('click', saveFile);
  document.getElementById('sb-open')?.addEventListener('click', showOpenFileModal);
  document.getElementById('sb-search')?.addEventListener('click', showSearchModal);
  document.getElementById('sb-cut')?.addEventListener('click', () => {
    document.dispatchEvent(new KeyboardEvent('keydown', { ctrlKey: true, key: 'k', bubbles: true }));
  });
  document.getElementById('sb-uncut')?.addEventListener('click', () => {
    document.dispatchEvent(new KeyboardEvent('keydown', { ctrlKey: true, key: 'u', bubbles: true }));
  });
  document.getElementById('sb-goto')?.addEventListener('click', showGoToLineModal);
  document.getElementById('sb-exit')?.addEventListener('click', handleExit);
}

// ── Main Bootstrap ─────────────────────────────────────────────

async function main() {
  // 1. Build UI DOM
  buildUI();

  // 2. Get DOM references
  const textarea     = document.getElementById('raw-editor');
  const gutter       = document.getElementById('line-gutter');
  const ruler        = document.getElementById('column-ruler');
  const editorWrapper = document.getElementById('editor-wrapper');
  const previewContent = document.getElementById('preview-content');

  // 3. Initialize modules
  initEditor({ textarea, gutter, ruler, editorWrapper });
  initPreview(previewContent);

  // 4. Wire Nano keyboard shortcuts
  initNanoShortcuts({
    textarea,
    onHelp:        showHelpModal,
    onSave:        saveFile,
    onOpen:        showOpenFileModal,
    onSearch:      showSearchModal,
    onGoToLine:    showGoToLineModal,
    onExit:        handleExit,
    onToggleRuler: () => {
      const visible = toggleRuler();
      showToast(visible ? 'Régua de 80 colunas ativada' : 'Régua desativada', 'info', 1500);
    },
  });

  // 5. Wire modals
  wireModals();

  // 6. Sync cursor info to status bar on cursor events
  document.addEventListener('cursor-change', (e) => {
    const { line, col } = e.detail;
    const el = document.getElementById('status-cursor');
    if (el) el.textContent = `Lin ${line}, Col ${col}`;
  });

  // 7. Sync editor content → preview on input
  textarea.addEventListener('input', () => {
    setModified(true);
    scheduleRender(getContent());
  });

  // 8. Load CLI file (if passed as terminal argument)
  try {
    const cliPath = await invoke('get_cli_file');
    if (cliPath) {
      await openFile(cliPath);
    } else {
      // Start with a welcome document
      const welcome = getWelcomeContent();
      setContent(welcome);
      scheduleRender(welcome);
      setModified(false);
    }
  } catch (_err) {
    // Running outside Tauri (dev browser preview)
    const welcome = getWelcomeContent();
    setContent(welcome);
    scheduleRender(welcome);
    setModified(false);
  }

  // Focus editor on start
  textarea.focus();
}

// ── Welcome Content ────────────────────────────────────────────

function getWelcomeContent() {
  return `# Bem-vindo ao Markdowsando 🦀

Editor e visualizador de Markdown para Linux com tema **Dracula** e atalhos estilo **GNU Nano**.

## Atalhos Principais

| Atalho       | Função              |
|:-------------|:--------------------|
| \`Ctrl+G\`   | Ajuda               |
| \`Ctrl+O\`   | Salvar              |
| \`Ctrl+R\`   | Abrir arquivo       |
| \`Ctrl+W\`   | Buscar texto        |
| \`Ctrl+K\`   | Recortar linha      |
| \`Ctrl+U\`   | Colar buffer        |
| \`Ctrl+_\`   | Ir à linha          |
| \`Ctrl+X\`   | Sair                |
| \`Ctrl+Shift+C\` | Guia 80 colunas |

## Matemática com KaTeX

Inline: $E = mc^2$ e $\\sum_{i=1}^{n} i = \\frac{n(n+1)}{2}$

Bloco:
$$
\\int_0^\\infty e^{-x^2} dx = \\frac{\\sqrt{\\pi}}{2}
$$

## Diagramas Mermaid

\`\`\`mermaid
graph TD
    A[Arquivo .md] --> B{Markdowsando}
    B --> C[Editor Raw]
    B --> D[Preview Renderizado]
    D --> E[GFM]
    D --> F[KaTeX]
    D --> G[Mermaid]
\`\`\`

## Formatação GFM

- [x] GitHub Flavored Markdown
- [x] Tabelas
- [x] Listas de tarefas
- [x] Blocos de código
- [ ] Sua próxima nota aqui

> **Dica:** Abra qualquer arquivo \`.md\` via terminal: \`markdowsando meu-arquivo.md\`
`;
}

// ── Start ──────────────────────────────────────────────────────
main().catch(console.error);
