#!/usr/bin/env bash
# ═══════════════════════════════════════════════════════════════
# NanoMD — GUI Build Verification Script
# Fases:
#   1. Testes unitários Rust (cargo test)
#   2. Integridade dos arquivos frontend
#   3. Build do pacote nativo Linux (.deb)
# ═══════════════════════════════════════════════════════════════

set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
GUI_ROOT="$(dirname "$SCRIPT_DIR")"
REPO_ROOT="$(dirname "$GUI_ROOT")"

RED='\033[0;31m'
GREEN='\033[0;32m'
CYAN='\033[0;36m'
YELLOW='\033[1;33m'
NC='\033[0m'

pass() { echo -e "${GREEN}✔ PASS${NC} — $1"; }
fail() { echo -e "${RED}✖ FAIL${NC} — $1"; exit 1; }
info() { echo -e "${CYAN}ℹ${NC} $1"; }
warn() { echo -e "${YELLOW}⚠${NC} $1"; }

echo ""
echo -e "${CYAN}══════════════════════════════════════════════${NC}"
echo -e "${CYAN}  NanoMD — Script de Verificação de Build${NC}"
echo -e "${CYAN}══════════════════════════════════════════════${NC}"
echo ""

# ── FASE 1: Testes unitários Rust ──────────────────────────────

info "FASE 1: Executando testes unitários do Backend Rust..."
cd "$REPO_ROOT"

if cargo test --manifest-path "$GUI_ROOT/src-tauri/Cargo.toml" -p nanomd-gui --quiet 2>&1; then
  pass "Todos os testes Rust passaram"
else
  fail "Falha nos testes Rust — verifique a saída acima"
fi

# ── FASE 2: Integridade dos arquivos Frontend ─────────────────

info "FASE 2: Verificando integridade dos arquivos frontend..."

REQUIRED_FILES=(
  "src/index.html"
  "src/styles/dracula.css"
  "src/styles/main.css"
  "src/js/app.js"
  "src/js/editor.js"
  "src/js/preview.js"
  "src/js/nano_shortcuts.js"
  "src/js/vendor/marked.min.js"
  "src/js/vendor/katex/katex.min.js"
  "src/js/vendor/katex/katex.min.css"
  "src/js/vendor/mermaid.min.js"
)

for file in "${REQUIRED_FILES[@]}"; do
  if [ -f "$GUI_ROOT/$file" ]; then
    SIZE=$(wc -c < "$GUI_ROOT/$file")
    pass "$file (${SIZE} bytes)"
  else
    fail "Arquivo não encontrado: $file"
  fi
done

# Check KaTeX fonts
FONT_COUNT=$(find "$GUI_ROOT/src/js/vendor/katex/fonts" -name "*.woff2" 2>/dev/null | wc -l)
if [ "$FONT_COUNT" -ge 10 ]; then
  pass "KaTeX fonts: ${FONT_COUNT} arquivos .woff2 encontrados"
else
  warn "KaTeX fonts: apenas ${FONT_COUNT} arquivos encontrados (esperado ≥10)"
fi

# ── FASE 3: Build do Pacote Nativo Linux (.deb) ───────────────

info "FASE 3: Construindo pacote nativo Linux (.deb)..."
info "Isso pode levar vários minutos na primeira compilação..."
echo ""

cd "$GUI_ROOT"

cargo tauri build --bundles deb 2>&1

echo ""
DEB_FILE=$(find "$REPO_ROOT/target/release/bundle/deb" "$GUI_ROOT/src-tauri/target/release/bundle/deb" -name "*.deb" 2>/dev/null | head -n 1)

if [ -n "$DEB_FILE" ] && [ -f "$DEB_FILE" ]; then
  DEB_SIZE=$(du -sh "$DEB_FILE" | cut -f1)
  pass "Pacote .deb gerado com sucesso!"
  echo ""
  echo -e "  ${GREEN}Arquivo:${NC} $DEB_FILE"
  echo -e "  ${GREEN}Tamanho:${NC} $DEB_SIZE"
  echo ""
  echo -e "${GREEN}══════════════════════════════════════════════${NC}"
  echo -e "${GREEN}  BUILD COMPLETO! ✅${NC}"
  echo -e "${GREEN}══════════════════════════════════════════════${NC}"
  echo ""
  echo "Para instalar:"
  echo "  dpkg -i \"$DEB_FILE\""
  echo ""
  echo "Para executar diretamente:"
  BINARY="$REPO_ROOT/target/release/nanomd-gui"
  if [ -f "$BINARY" ]; then
    echo "  $BINARY /caminho/para/arquivo.md"
  else
    echo "  $BINARY /caminho/para/arquivo.md (após o build)"
  fi
else
  fail "Pacote .deb não encontrado após o build — verifique a saída acima"
fi
