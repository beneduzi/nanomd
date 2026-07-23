/**
 * preview.js — Markdown rendering pipeline
 * Pipeline: Raw Text → KaTeX (inline + block) → GFM (marked.js) → Mermaid diagrams
 *
 * All libraries must be loaded as vendor scripts in index.html before this module runs.
 * No external network requests are made — 100% offline operation.
 */

// ── Configuration ──────────────────────────────────────────────

let previewContainer = null;
let renderTimeout = null;
const DEBOUNCE_MS = 150; // ms to wait before re-rendering (avoids flicker on fast typing)

/**
 * Initialize the preview module.
 * @param {HTMLElement} container - The element to render into (#preview-content)
 */
export function initPreview(container) {
  previewContainer = container;

  // Configure marked.js for GFM
  if (typeof marked !== 'undefined') {
    marked.setOptions({
      gfm: true,
      breaks: true,
      tables: true,
      smartLists: true,
    });
  }

  // Configure Mermaid for dark theme (Dracula-compatible)
  if (typeof mermaid !== 'undefined') {
    mermaid.initialize({
      startOnLoad: false,
      theme: 'dark',
      themeVariables: {
        primaryColor: '#bd93f9',
        primaryTextColor: '#f8f8f2',
        primaryBorderColor: '#6272a4',
        lineColor: '#6272a4',
        secondaryColor: '#44475a',
        tertiaryColor: '#282a36',
        background: '#282a36',
        mainBkg: '#282a36',
        nodeBorder: '#6272a4',
        clusterBkg: '#21222c',
        titleColor: '#f8f8f2',
        edgeLabelBackground: '#44475a',
        attributeBackgroundColorEven: '#282a36',
        attributeBackgroundColorOdd: '#21222c',
      },
      flowchart: { htmlLabels: true, curve: 'basis' },
      sequence: { diagramMarginX: 20, diagramMarginY: 20, useMaxWidth: true },
      securityLevel: 'loose',
    });
  }
}

/**
 * Schedule a debounced render of the given markdown text.
 * Prevents excessive rendering while the user is typing.
 * @param {string} rawText
 */
/**
 * Schedule a debounced render of the given markdown text.
 * Prevents excessive rendering while the user is typing.
 * @param {string} rawText
 * @param {string} currentFilePath
 */
export function scheduleRender(rawText, currentFilePath) {
  clearTimeout(renderTimeout);
  renderTimeout = setTimeout(() => render(rawText, currentFilePath), DEBOUNCE_MS);
}

/**
 * Immediately render the given markdown text.
 * @param {string} rawText
 * @param {string} currentFilePath
 */
export function render(rawText, currentFilePath) {
  if (!previewContainer) return;

  try {
    const html = pipeline(rawText, currentFilePath);
    previewContainer.innerHTML = html;

    // Post-render: run Mermaid on any injected .mermaid divs
    renderMermaid();

    // Post-render: prevent default link navigation (open-in-new-tab behavior)
    interceptLinks();
  } catch (err) {
    console.error('[preview] Render error:', err);
  }
}

// ── Pipeline Steps ──────────────────────────────────────────────

/**
 * Full rendering pipeline:
 * 1. Escape KaTeX math expressions before Markdown parsing (to protect \\ and _ chars)
 * 2. Parse Markdown with marked.js (GFM)
 * 3. Post-process: render KaTeX from protected placeholders
 * @param {string} rawText
 * @param {string} currentFilePath
 * @returns {string} Final HTML
 */
function pipeline(rawText, currentFilePath) {
  // ── Step 1: Extract and protect math expressions ──
  const mathStore = [];

  // Protect display math: $$...$$
  let text = rawText.replace(/\$\$([\s\S]+?)\$\$/g, (match, math) => {
    const idx = mathStore.length;
    mathStore.push({ type: 'block', math });
    return `KATEX_PLACEHOLDER_${idx}_END`;
  });

  // Protect inline math: $...$  (single line only to avoid false positives)
  text = text.replace(/\$([^\$\n]+?)\$/g, (match, math) => {
    const idx = mathStore.length;
    mathStore.push({ type: 'inline', math });
    return `KATEX_PLACEHOLDER_${idx}_END`;
  });

  // ── Step 1.5: Replace page break markers ──
  // Pre-render: convert standard page break comments into divs
  text = text.replace(/<!--\s*page-break\s*-->/gi, '<div class="page-break page-break-marker"></div>');
  text = text.replace(/<div class="page-break"><\/div>/gi, '<div class="page-break page-break-marker"></div>');
  text = text.replace(/\\newpage\b/gi, '<div class="page-break page-break-marker"></div>');
  text = text.replace(/\\pagebreak\b/gi, '<div class="page-break page-break-marker"></div>');

  // ── Step 2: Parse Markdown → HTML ──
  let html;
  if (typeof marked !== 'undefined') {
    html = marked.parse(text);
  } else {
    // Fallback: plain text with line breaks if marked not loaded
    html = `<pre>${escapeHtml(text)}</pre>`;
  }

  // ── Step 3: Restore KaTeX math ──
  html = html.replace(/KATEX_PLACEHOLDER_(\d+)_END/g, (match, idx) => {
    const entry = mathStore[parseInt(idx)];
    if (!entry) return match;
    if (typeof katex === 'undefined') return `<code>${entry.math}</code>`;
    try {
      if (entry.type === 'block') {
        return `<div class="katex-block">${katex.renderToString(entry.math, { displayMode: true, throwOnError: false })}</div>`;
      } else {
        return katex.renderToString(entry.math, { displayMode: false, throwOnError: false });
      }
    } catch (e) {
      return `<span class="katex-error" title="${escapeHtml(e.message)}">⚠ ${escapeHtml(entry.math)}</span>`;
    }
  });

  // ── Step 4: Replace mermaid code blocks with placeholder divs ──
  html = html.replace(
    /<pre><code class="language-mermaid">([\s\S]+?)<\/code><\/pre>/gi,
    (match, code) => {
      const id = `mermaid-${Date.now()}-${Math.random().toString(36).substr(2, 5)}`;
      return `<div class="mermaid" id="${id}">${unescapeHtml(code)}</div>`;
    }
  );

  // ── Step 5: Resolve relative & absolute image paths for Webview ──
  if (currentFilePath) {
    html = html.replace(/<img\s+([^>]*?)src="([^"]+?)"/gi, (match, attrs, src) => {
      let resolvedSrc = src;
      if (!src.match(/^(https?:\/\/|data:|file:\/\/)/)) {
        resolvedSrc = resolveRelativePath(currentFilePath, src);
      }
      
      if (typeof window.__TAURI__ !== 'undefined' && (resolvedSrc.startsWith('/') || resolvedSrc.startsWith('file://'))) {
        try {
          const pathForTauri = resolvedSrc.startsWith('file://') ? resolvedSrc.substring(7) : resolvedSrc;
          if (window.__TAURI__.core && typeof window.__TAURI__.core.convertFileSrc === 'function') {
            resolvedSrc = window.__TAURI__.core.convertFileSrc(pathForTauri);
          } else if (typeof window.__TAURI__.convertFileSrc === 'function') {
            resolvedSrc = window.__TAURI__.convertFileSrc(pathForTauri);
          } else if (window.__TAURI__.primitives && typeof window.__TAURI__.primitives.convertFileSrc === 'function') {
            resolvedSrc = window.__TAURI__.primitives.convertFileSrc(pathForTauri);
          } else {
            // Fallback: use asset protocol URL format directly if function is missing
            resolvedSrc = `https://asset.localhost${pathForTauri.startsWith('/') ? '' : '/'}${pathForTauri}`;
          }
        } catch (e) {
          console.error("Erro no convertFileSrc do Tauri:", e);
        }
      } else if (resolvedSrc.startsWith('/') && !resolvedSrc.startsWith('file://')) {
        resolvedSrc = `file://${resolvedSrc}`;
      }
      
      return `<img ${attrs}src="${resolvedSrc}"`;
    });
  }

  return html;
}

/**
 * Resolve relative paths to absolute file:/// paths.
 */
function resolveRelativePath(basePath, relativePath) {
  const normBase = basePath.replace(/\\/g, '/');
  const normRel = relativePath.replace(/\\/g, '/');
  
  const dir = normBase.substring(0, normBase.lastIndexOf('/') + 1);
  const dirSegments = dir.split('/').filter(Boolean);
  
  const relSegments = normRel.split('/');
  for (const seg of relSegments) {
    if (seg === '.') {
      continue;
    } else if (seg === '..') {
      dirSegments.pop();
    } else if (seg) {
      dirSegments.push(seg);
    }
  }
  
  const isWindows = basePath.match(/^[a-zA-Z]:/);
  if (isWindows) {
    return dirSegments.join('/');
  }
  return '/' + dirSegments.join('/');
}

/**
 * Run Mermaid on all .mermaid elements in the container.
 */
async function renderMermaid() {
  if (typeof mermaid === 'undefined' || !previewContainer) return;
  const nodes = previewContainer.querySelectorAll('.mermaid');
  if (nodes.length === 0) return;
  try {
    await mermaid.run({ nodes });
  } catch (e) {
    console.warn('[preview] Mermaid render error:', e);
  }
}

/**
 * Make all links in preview open in the system browser (or do nothing)
 * instead of navigating the WebView.
 */
function interceptLinks() {
  if (!previewContainer) return;
  previewContainer.querySelectorAll('a[href]').forEach(link => {
    link.addEventListener('click', (e) => {
      e.preventDefault();
      // In Tauri, could open with shell.open(); for now just prevent nav
    });
  });
}

// ── Utilities ──────────────────────────────────────────────────

function escapeHtml(text) {
  return text
    .replace(/&/g, '&amp;')
    .replace(/</g, '&lt;')
    .replace(/>/g, '&gt;')
    .replace(/"/g, '&quot;');
}

function unescapeHtml(text) {
  return text
    .replace(/&amp;/g, '&')
    .replace(/&lt;/g, '<')
    .replace(/&gt;/g, '>')
    .replace(/&quot;/g, '"')
    .replace(/&#39;/g, "'");
}
