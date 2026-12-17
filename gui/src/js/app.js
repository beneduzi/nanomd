/**
 * app.js — NanoMD application orchestrator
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

import {
  initEditor, setContent, getContent, getCursorPosition, goToLine, toggleRuler, updateLineNumbers, updateRuler,
  undo, redo, beginningOfLine, endOfLine, justifyParagraph, commentUncomment, insertImageMarkdown,
  goToFirstLine, goToLastLine, justifyBuffer
} from './editor.js';
import { initPreview, scheduleRender } from './preview.js';
import { initNanoShortcuts } from './nano_shortcuts.js';

// ── Application State ──────────────────────────────────────────
const state = {
  currentFilePath: null,   // Absolute path of currently open file
  currentFileName: null,   // Display name (basename)
  isModified: false,       // Unsaved changes flag
  rulerVisible: true,      // 80-column ruler toggle
  viewMode: 'split',       // 'editor', 'split', 'preview'
  queuedFiles: [],         // Queue of files to open sequentially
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
    <!-- HEADER BAR -->
    <div id="header-bar">
      <div class="logo">NanoMD 🦀</div>
      <div class="file-status">
        <span id="header-filename">Sem arquivo</span>
        <span id="header-modified"></span>
      </div>
      <div class="view-mode-selector">
        <button id="btn-mode-editor" class="mode-btn">Editor</button>
        <button id="btn-mode-split" class="mode-btn active">Dividido</button>
        <button id="btn-mode-preview" class="mode-btn">Visualização</button>
      </div>
    </div>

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
      <span class="status-key" id="sb-replace" title="Ctrl+\\ - Substituir"><span class="key">^\\</span><span class="label">Substituir</span></span>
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

    <!-- MODAL: Replace (Ctrl+\\) -->
    <div class="modal-overlay" id="modal-replace" role="dialog" aria-modal="true" aria-label="Substituir">
      <div class="nano-bar-modal">
        <span class="prompt-label">Buscar:</span>
        <input type="text" id="replace-search-input" placeholder="Texto para buscar..." aria-label="Texto de busca" />
        <span class="prompt-label">Substituir por:</span>
        <input type="text" id="replace-val-input" placeholder="Substituir por..." aria-label="Texto substituto" />
        <div style="display: flex; gap: 8px; justify-content: flex-end; margin-top: 4px;">
          <button id="replace-btn" class="modal-btn">Substituir</button>
          <button id="replace-all-btn" class="modal-btn">Substituir Tudo</button>
        </div>
        <span class="hint">Esc: fechar</span>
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
        <div style="display: flex; gap: 8px; width: 100%;">
          <input type="text" id="open-input" placeholder="/caminho/para/arquivo.md" aria-label="Caminho do arquivo" style="flex: 1;" />
          <button id="open-browse-btn" class="modal-btn">Procurar...</button>
        </div>
        <span class="hint">Enter: abrir · Esc: fechar</span>
      </div>
    </div>

    <!-- MODAL: Save As (Ctrl+O, no file) -->
    <div class="modal-overlay" id="modal-saveas" role="dialog" aria-modal="true" aria-label="Salvar como">
      <div class="nano-bar-modal">
        <span class="prompt-label">Salvar como:</span>
        <div style="display: flex; gap: 8px; width: 100%;">
          <input type="text" id="saveas-input" placeholder="/caminho/para/novo-arquivo.md" aria-label="Caminho para salvar" style="flex: 1;" />
          <button id="saveas-browse-btn" class="modal-btn">Procurar...</button>
        </div>
        <span class="hint">Enter: salvar · Esc: fechar</span>
      </div>
    </div>

    <!-- MODAL: Directory Files -->
    <div class="modal-overlay" id="modal-dir-files" role="dialog" aria-modal="true" aria-label="Arquivos do Diretório">
      <div class="nano-bar-modal" style="max-height: 400px; display: flex; flex-direction: column;">
        <span class="prompt-label" id="dir-files-title">Arquivos no diretório:</span>
        <div id="dir-files-list" style="flex: 1; overflow-y: auto; display: flex; flex-direction: column; gap: 4px; margin: 8px 0; border: 1px solid var(--drac-border); padding: 8px; border-radius: 6px; background: rgba(0,0,0,0.15);"></div>
        <span class="hint">Clique para abrir · Esc: fechar</span>
      </div>
    </div>

    <!-- MODAL: Help (Ctrl+G) -->
    <div class="center-modal" id="modal-help" role="dialog" aria-modal="true" aria-label="Ajuda">
      <div class="center-modal-box">
        <h2>⌨ Atalhos de Teclado — NanoMD</h2>
        <table>
          <thead>
            <tr><th>Atalho</th><th>Ação</th></tr>
          </thead>
          <tbody>
            <tr><td>Ctrl+G</td><td>Ajuda — exibe esta janela</td></tr>
            <tr><td>Ctrl+O</td><td>WriteOut — salvar o arquivo atual</td></tr>
            <tr><td>Ctrl+R</td><td>Read File — abrir outro arquivo (Diálogo nativo)</td></tr>
            <tr><td>Ctrl+W</td><td>Where Is — buscar texto</td></tr>
            <tr><td>Ctrl+\\</td><td>Replace — buscar e substituir texto</td></tr>
            <tr><td>Ctrl+K</td><td>Cut Text — recortar linha/seleção</td></tr>
            <tr><td>Ctrl+U</td><td>Uncut Text — colar do buffer de recorte</td></tr>
            <tr><td>Ctrl+_</td><td>Go to Line — saltar para uma linha</td></tr>
            <tr><td>Ctrl+X</td><td>Exit — sair do NanoMD</td></tr>
            <tr><td>Ctrl+P</td><td>Export PDF — exportar para PDF / imprimir</td></tr>
            <tr><td>Ctrl+Shift+C</td><td>Toggle Ruler — ativar/desativar guia de 80 col.</td></tr>
            <tr><td>Ctrl+Shift+I</td><td>Insert Image — selecionar e inserir imagem</td></tr>
            <tr><td>Alt+U</td><td>Undo — desfazer última alteração</td></tr>
            <tr><td>Alt+E</td><td>Redo — refazer última alteração desfeita</td></tr>
            <tr><td>Alt+6</td><td>Copy — copiar linha/seleção para o buffer do Nano</td></tr>
            <tr><td>Alt+J</td><td>Full Justify — justificar todo o documento</td></tr>
            <tr><td>Alt+\\</td><td>First Line — ir para a primeira linha</td></tr>
            <tr><td>Alt+/</td><td>Last Line — ir para a última linha</td></tr>
            <tr><td>Ctrl+A</td><td>Mover cursor para o início da linha</td></tr>
            <tr><td>Ctrl+E</td><td>Mover cursor para o final da linha</td></tr>
            <tr><td>Ctrl+J</td><td>Justificar parágrafo atual a 80 colunas</td></tr>
            <tr><td>Alt+3</td><td>Comentar/Descomentar linha ou seleção</td></tr>
            <tr><td>Tab</td><td>Inserir 4 espaços de indentação</td></tr>
          </tbody>
        </table>
        <p class="close-hint">Pressione <strong>Esc</strong> ou <strong>Ctrl+G</strong> para fechar</p>
      </div>
    </div>

    <!-- MODAL: PDF Export Setup (Ctrl+P) -->
    <div class="center-modal" id="modal-pdf" role="dialog" aria-modal="true" aria-label="Exportar PDF">
      <div class="center-modal-box">
        <h2>📄 Configurações de Exportação PDF / Impressão</h2>
        <div style="margin: 15px 0; display: flex; flex-direction: column; gap: 12px; font-family: var(--font-mono); font-size: 13px;">
          
          <div style="display: flex; justify-content: space-between; align-items: center;">
            <label for="pdf-format">Tamanho da Página:</label>
            <select id="pdf-format" style="background: var(--drac-bg); color: var(--drac-fg); border: 1px solid var(--drac-border); padding: 4px; border-radius: 4px;">
              <option value="a4">A4 (210 x 297 mm)</option>
              <option value="letter">Carta / Letter (8.5 x 11 in)</option>
              <option value="a3">A3 (297 x 420 mm)</option>
            </select>
          </div>

          <div style="display: flex; justify-content: space-between; align-items: center;">
            <label for="pdf-orientation">Orientação:</label>
            <select id="pdf-orientation" style="background: var(--drac-bg); color: var(--drac-fg); border: 1px solid var(--drac-border); padding: 4px; border-radius: 4px;">
              <option value="portrait">Retrato (Portrait)</option>
              <option value="landscape">Paisagem (Landscape)</option>
            </select>
          </div>

          <div style="display: flex; justify-content: space-between; align-items: center;">
            <label for="pdf-margins">Margens:</label>
            <select id="pdf-margins" style="background: var(--drac-bg); color: var(--drac-fg); border: 1px solid var(--drac-border); padding: 4px; border-radius: 4px;">
              <option value="normal">Normal (1.5cm)</option>
              <option value="none">Sem margens (0)</option>
              <option value="narrow">Estreitas (0.5cm)</option>
              <option value="wide">Largas (2.5cm)</option>
            </select>
          </div>

        </div>
        <div style="display: flex; gap: 10px; justify-content: flex-end; margin-top: 20px;">
          <button id="pdf-cancel-btn" style="background: var(--drac-current-line); color: var(--drac-fg); border: 1px solid var(--drac-border); padding: 6px 14px; border-radius: 4px; cursor: pointer; font-family: var(--font-mono); font-size: 12px;">Cancelar</button>
          <button id="pdf-confirm-btn" style="background: var(--drac-purple); color: var(--drac-bg); border: none; padding: 6px 14px; border-radius: 4px; cursor: pointer; font-weight: bold; font-family: var(--font-mono); font-size: 12px;">Exportar / Imprimir</button>
        </div>
      </div>
    </div>
  `;
}

// ── State Helpers ──────────────────────────────────────────────

function setModified(mod) {
  state.isModified = mod;
  const el = document.getElementById('status-modified');
  if (el) el.textContent = mod ? '● ' : '';
  const headerMod = document.getElementById('header-modified');
  if (headerMod) headerMod.textContent = mod ? ' (não salvo)' : '';
}

function setCurrentFile(path, name) {
  state.currentFilePath = path;
  state.currentFileName = name;
  const el = document.getElementById('status-filename');
  if (el) el.textContent = name || 'Sem arquivo';
  const headerFile = document.getElementById('header-filename');
  if (headerFile) headerFile.textContent = name || 'Sem arquivo';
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
    scheduleRender(content, fullPath);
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
    scheduleRender(content, fullPath);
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

function showDirFilesModal(dirPath, files) {
  const modal = document.getElementById('modal-dir-files');
  const title = document.getElementById('dir-files-title');
  const list = document.getElementById('dir-files-list');
  if (!modal || !title || !list) return;

  const dirname = dirPath.split('/').pop() || dirPath;
  title.innerText = `Arquivos em "${dirname}":`;

  list.innerHTML = '';
  if (files.length === 0) {
    list.innerHTML = '<div style="color: var(--drac-comment); padding: 8px; text-align: center;">Nenhum arquivo Markdown (.md) encontrado neste diretório.</div>';
  } else {
    files.forEach(([fullPath, fileName]) => {
      const item = document.createElement('div');
      item.className = 'dir-file-item';
      item.innerHTML = `<span class="file-icon">📄</span><span class="file-name">${fileName}</span>`;
      item.addEventListener('click', () => {
        closeAllModals();
        openFile(fullPath);
      });
      list.appendChild(item);
    });
  }

  closeAllModals();
  modal.classList.add('active');
}

function showSearchModal() {
  openModal('modal-search', 'search-input');
}

function showGoToLineModal() {
  openModal('modal-goto', 'goto-input');
}

async function triggerOpenFileNative() {
  if (typeof window.__TAURI__ !== 'undefined') {
    try {
      const selected = await invoke('plugin:dialog|open', {
        title: 'Abrir Arquivo Markdown',
        filters: [{ name: 'Markdown', extensions: ['md', 'markdown', 'txt'] }]
      });
      if (selected) {
        await openFile(selected);
        return true;
      }
    } catch (e) {
      console.error("Erro no diálogo nativo:", e);
    }
  }
  return false;
}

async function showOpenFileModal() {
  const success = await triggerOpenFileNative();
  if (!success) {
    openModal('modal-open', 'open-input');
  }
}

async function triggerSaveAsFileNative() {
  if (typeof window.__TAURI__ !== 'undefined') {
    try {
      const selected = await invoke('plugin:dialog|save', {
        title: 'Salvar Arquivo Como',
        filters: [{ name: 'Markdown', extensions: ['md', 'markdown'] }]
      });
      if (selected) {
        await saveFileAs(selected);
        return true;
      }
    } catch (e) {
      console.error("Erro no diálogo de salvamento nativo:", e);
    }
  }
  return false;
}

async function showSaveAsModal() {
  const success = await triggerSaveAsFileNative();
  if (!success) {
    const input = document.getElementById('saveas-input');
    if (input && state.currentFilePath) input.value = state.currentFilePath;
    openModal('modal-saveas', 'saveas-input');
  }
}

function showReplaceModal() {
  openModal('modal-replace', 'replace-search-input');
}

async function triggerInsertImageDialog() {
  if (typeof window.__TAURI__ !== 'undefined') {
    try {
      const selected = await invoke('plugin:dialog|open', {
        title: 'Selecionar Imagem',
        filters: [{ name: 'Imagens', extensions: ['png', 'jpg', 'jpeg', 'gif', 'svg', 'webp'] }]
      });
      if (selected) {
        insertImageMarkdown(selected);
        showToast('Imagem inserida', 'success');
      }
    } catch (e) {
      console.error("Erro no diálogo de imagens:", e);
    }
  } else {
    const path = prompt("Digite o caminho ou URL da imagem:");
    if (path) {
      insertImageMarkdown(path);
    }
  }
}

function showPdfModal() {
  openModal('modal-pdf');
}

function triggerPrint() {
  const format = document.getElementById('pdf-format').value;
  const orientation = document.getElementById('pdf-orientation').value;
  const margins = document.getElementById('pdf-margins').value;

  const body = document.body;

  // Add configuration classes to body
  body.classList.add(`print-format-${format}`);
  body.classList.add(`print-orientation-${orientation}`);
  body.classList.add(`print-margins-${margins}`);

  closeAllModals();

  // Give DOM a small moment to paint classes before triggering print dialog
  setTimeout(() => {
    window.print();
    
    // Cleanup classes after printing dialog closes
    body.classList.remove(`print-format-${format}`);
    body.classList.remove(`print-orientation-${orientation}`);
    body.classList.remove(`print-margins-${margins}`);
  }, 100);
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

// ── Replace Functionality ──────────────────────────────────────

function performReplace(searchTerm, replaceTerm, replaceAll = false) {
  const textarea = document.getElementById('raw-editor');
  if (!textarea || !searchTerm) return;

  const text = textarea.value;
  if (replaceAll) {
    const escaped = searchTerm.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
    const regex = new RegExp(escaped, 'gi');
    const newText = text.replace(regex, replaceTerm);
    if (newText === text) {
      showToast('Nenhuma ocorrência encontrada', 'error');
    } else {
      textarea.value = newText;
      textarea.dispatchEvent(new Event('input'));
      showToast('Todas as ocorrências foram substituídas', 'success');
    }
  } else {
    const start = textarea.selectionStart;
    const end = textarea.selectionEnd;
    const selectedText = text.substring(start, end);
    
    if (selectedText.toLowerCase() === searchTerm.toLowerCase()) {
      textarea.value = text.substring(0, start) + replaceTerm + text.substring(end);
      textarea.selectionStart = start;
      textarea.selectionEnd = start + replaceTerm.length;
      textarea.dispatchEvent(new Event('input'));
      showToast('Substituído', 'success');
      findNextOccurrence(searchTerm);
    } else {
      findNextOccurrence(searchTerm);
    }
  }
}

function findNextOccurrence(term) {
  const textarea = document.getElementById('raw-editor');
  if (!textarea || !term) return;
  const text = textarea.value;
  const lower = text.toLowerCase();
  const lowerTerm = term.toLowerCase();
  
  const start = textarea.selectionEnd;
  let idx = lower.indexOf(lowerTerm, start);
  if (idx === -1) {
    idx = lower.indexOf(lowerTerm);
  }
  
  if (idx !== -1) {
    textarea.focus();
    textarea.setSelectionRange(idx, idx + term.length);
    const lineHeight = parseFloat(window.getComputedStyle(textarea).lineHeight);
    const textBefore = textarea.value.substring(0, idx);
    const lineNum = textBefore.split('\n').length;
    textarea.scrollTop = (lineNum - 1) * lineHeight - textarea.clientHeight / 3;
    updateLineNumbers();
  } else {
    showToast('Texto não encontrado', 'error');
  }
}

// ── Exit Handler ───────────────────────────────────────────────

async function handleExit() {
  if (state.isModified) {
    const confirmed = confirm(
      `O arquivo "${state.currentFileName || 'Sem arquivo'}" tem alterações não salvas.\nFechar mesmo assim?`
    );
    if (!confirmed) return;
  }
  
  if (state.queuedFiles && state.queuedFiles.length > 0) {
    const nextFile = state.queuedFiles.shift();
    await openFile(nextFile);
    return;
  }
  
  if (typeof window.__TAURI__ !== 'undefined') {
    try {
      const { getCurrentWindow } = window.__TAURI__.window;
      await getCurrentWindow().close();
    } catch (_) {
      window.close();
    }
  } else {
    window.close();
  }
}

// ── Wire Modal Inputs ──────────────────────────────────────────

function wireModals() {
  // Search modal
  document.getElementById('search-input')?.addEventListener('keydown', (e) => {
    if (e.ctrlKey && e.key.toLowerCase() === 'r') {
      e.preventDefault();
      closeAllModals();
      showReplaceModal();
      return;
    }
    if (e.key === 'Enter') {
      const term = e.target.value.trim();
      if (term) performSearch(term);
      else jumpToMatch();
      closeAllModals();
    }
    if (e.key === 'Escape') closeAllModals();
  });

  // Replace modal
  const searchInput = document.getElementById('replace-search-input');
  const replaceInput = document.getElementById('replace-val-input');
  
  const handleReplaceKeyPress = (e) => {
    if (e.key === 'Enter') {
      const term = searchInput.value.trim();
      const rep = replaceInput.value;
      if (term) performReplace(term, rep);
    }
    if (e.key === 'Escape') closeAllModals();
  };
  searchInput?.addEventListener('keydown', handleReplaceKeyPress);
  replaceInput?.addEventListener('keydown', handleReplaceKeyPress);

  document.getElementById('replace-btn')?.addEventListener('click', () => {
    const term = searchInput.value.trim();
    const rep = replaceInput.value;
    if (term) performReplace(term, rep, false);
  });

  document.getElementById('replace-all-btn')?.addEventListener('click', () => {
    const term = searchInput.value.trim();
    const rep = replaceInput.value;
    if (term) {
      performReplace(term, rep, true);
      closeAllModals();
    }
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

  document.getElementById('open-browse-btn')?.addEventListener('click', async () => {
    closeAllModals();
    await triggerOpenFileNative();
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

  document.getElementById('saveas-browse-btn')?.addEventListener('click', async () => {
    closeAllModals();
    await triggerSaveAsFileNative();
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
  document.getElementById('sb-replace')?.addEventListener('click', showReplaceModal);
  document.getElementById('sb-cut')?.addEventListener('click', () => {
    document.dispatchEvent(new KeyboardEvent('keydown', { ctrlKey: true, key: 'k', bubbles: true }));
  });
  document.getElementById('sb-uncut')?.addEventListener('click', () => {
    document.dispatchEvent(new KeyboardEvent('keydown', { ctrlKey: true, key: 'u', bubbles: true }));
  });
  document.getElementById('sb-goto')?.addEventListener('click', showGoToLineModal);
  document.getElementById('sb-exit')?.addEventListener('click', handleExit);

  // PDF modal buttons
  document.getElementById('pdf-cancel-btn')?.addEventListener('click', closeAllModals);
  document.getElementById('pdf-confirm-btn')?.addEventListener('click', triggerPrint);

  // Header View mode selector buttons
  const setViewMode = (mode) => {
    state.viewMode = mode;
    const splitContainer = document.getElementById('split-container');
    
    splitContainer.classList.remove('mode-editor-only', 'mode-preview-only');
    document.querySelectorAll('.view-mode-selector .mode-btn').forEach(btn => btn.classList.remove('active'));

    if (mode === 'editor') {
      splitContainer.classList.add('mode-editor-only');
      document.getElementById('btn-mode-editor')?.classList.add('active');
    } else if (mode === 'preview') {
      splitContainer.classList.add('mode-preview-only');
      document.getElementById('btn-mode-preview')?.classList.add('active');
    } else {
      document.getElementById('btn-mode-split')?.classList.add('active');
    }
    
    updateRuler();
  };

  document.getElementById('btn-mode-editor')?.addEventListener('click', () => setViewMode('editor'));
  document.getElementById('btn-mode-split')?.addEventListener('click', () => setViewMode('split'));
  document.getElementById('btn-mode-preview')?.addEventListener('click', () => setViewMode('preview'));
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
    onPrint:       showPdfModal,
    onUndo:        undo,
    onRedo:        redo,
    onBeginningOfLine: beginningOfLine,
    onEndOfLine:   endOfLine,
    onJustifyParagraph: justifyParagraph,
    onCommentUncomment: commentUncomment,
    onReplace:     showReplaceModal,
    onInsertImage: triggerInsertImageDialog,
    onFullJustify: justifyBuffer,
    onFirstLine:   goToFirstLine,
    onLastLine:    goToLastLine,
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
    scheduleRender(getContent(), state.currentFilePath);
  });

  // 7.5. Drag & Drop support for images
  textarea.addEventListener('dragover', (e) => {
    e.preventDefault();
  });

  textarea.addEventListener('drop', (e) => {
    e.preventDefault();
    const files = e.dataTransfer.files;
    if (files.length > 0) {
      const file = files[0];
      if (file.type.startsWith('image/')) {
        const path = file.path || '';
        if (path) {
          insertImageMarkdown(path, file.name);
          showToast(`Imagem inserida: ${file.name}`, 'success');
        } else {
          insertImageMarkdown(file.name, file.name);
          showToast(`Imagem inserida (local): ${file.name}`, 'success');
        }
      } else {
        showToast('Apenas arquivos de imagem são suportados para drop.', 'error');
      }
    }
  });

  // 8. Load CLI arguments (if passed)
  try {
    const cliArgs = await invoke('get_cli_args');
    if (cliArgs && cliArgs.length > 0) {
      const firstArg = cliArgs[0];
      try {
        const files = await invoke('list_directory_md_files', { path: firstArg });
        showDirFilesModal(firstArg, files);
      } catch (e) {
        state.queuedFiles = cliArgs.slice(1);
        await openFile(firstArg);
      }
    } else {
      // Start with a welcome document
      const welcome = getWelcomeContent();
      setContent(welcome);
      scheduleRender(welcome, state.currentFilePath);
      setModified(false);
    }
  } catch (_err) {
    // Running outside Tauri (dev browser preview)
    const welcome = getWelcomeContent();
    setContent(welcome);
    scheduleRender(welcome, state.currentFilePath);
    setModified(false);
  }

  // Focus editor on start
  textarea.focus();
}

// ── Welcome Content ────────────────────────────────────────────

function getWelcomeContent() {
  return `# Bem-vindo ao NanoMD 🦀

Editor e visualizador de Markdown para Linux com tema **Dracula** e atalhos estilo **GNU Nano**.

## Atalhos Principais

| Atalho       | Função                          |
|:-------------|:--------------------------------|
| \`Ctrl+G\`   | Ajuda                           |
| \`Ctrl+O\`   | Salvar                          |
| \`Ctrl+R\`   | Abrir arquivo (Diálogo nativo)  |
| \`Ctrl+W\`   | Buscar texto                    |
| \`Ctrl+\\\`   | Substituir texto                |
| \`Ctrl+K\`   | Recortar linha                  |
| \`Ctrl+U\`   | Colar buffer                    |
| \`Ctrl+_\`   | Ir à linha                      |
| \`Ctrl+X\`   | Sair                            |
| \`Ctrl+P\`   | Exportar para PDF               |
| \`Ctrl+Shift+C\` | Guia 80 colunas             |
| \`Ctrl+Shift+I\` | Inserir imagem (Dialog)       |
| \`Alt+U\`     | Desfazer (Undo)                 |
| \`Alt+E\`     | Refazer (Redo)                  |
| \`Alt+6\`     | Copiar linha/seleção para o buffer |
| \`Alt+J\`     | Justificar todo o documento     |
| \`Alt+\\\`    | Ir para a primeira linha        |
| \`Alt+/\`     | Ir para a última linha          |
| \`Ctrl+A\`    | Ir ao início da linha           |
| \`Ctrl+E\`    | Ir ao final da linha            |
| \`Ctrl+J\`    | Justificar parágrafo (80 col.)  |
| \`Alt+3\`     | Comentar/Descomentar linha      |

## Matemática com KaTeX

Inline: $E = mc^2$ e $\\sum_{i=1}^{n} i = \\frac{n(n+1)}{2}$

Bloco:
$$
\\int_0^\\infty e^{-x^2} dx = \\frac{\\sqrt{\\pi}}{2}
$$

## Diagramas Mermaid

\`\`\`mermaid
graph TD
    A[Arquivo .md] --> B{NanoMD}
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

> **Dica:** Abra qualquer arquivo \`.md\` via terminal: \`nanomd meu-arquivo.md\`
`;
}

// ── Start ──────────────────────────────────────────────────────
main().catch(console.error);
