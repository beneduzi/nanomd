#!/usr/bin/env bash
# ═══════════════════════════════════════════════════════════════
# NanoMD - Build GUI package (Tauri)
# ═══════════════════════════════════════════════════════════════

set -euo pipefail

GUI_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
REPO_ROOT="$(dirname "$GUI_ROOT")"
OUTPUT_DIR="$REPO_ROOT/dist"

mkdir -p "$OUTPUT_DIR"

RED='\033[0;31m'
GREEN='\033[0;32m'
CYAN='\033[0;36m'
NC='\033[0m'

info() { echo -e "${CYAN}ℹ${NC} $1"; }
pass() { echo -e "${GREEN}✔ SUCCESS${NC} — $1"; }

# ── BUILD NATIVO (WebKit 4.1 / modern) ──────────────
info "Iniciando build do pacote .deb moderno..."

# Garantir dependências padrão no tauri.conf.json
sed -i 's/"depends": \[.*\]/"depends": \[\]/g' "$GUI_ROOT/src-tauri/tauri.conf.json"

cargo clean --manifest-path "$GUI_ROOT/src-tauri/Cargo.toml" -p nanomd-gui
cd "$GUI_ROOT"
cargo tauri build --bundles deb

# Mover e renomear pacote (workspace target dir is at the repo root)
MODERNO_DEB=$(find "$REPO_ROOT/target/release/bundle/deb" "$GUI_ROOT/src-tauri/target/release/bundle/deb" -name "*.deb" 2>/dev/null | head -n 1)
if [ -n "$MODERNO_DEB" ]; then
  mv "$MODERNO_DEB" "$OUTPUT_DIR/nanomd_0.1.0_modern_amd64.deb"
  pass "Pacote moderno gerado em: dist/nanomd_0.1.0_modern_amd64.deb"
else
  echo -e "${RED}Erro ao gerar o pacote!${NC}"
  exit 1
fi

echo -e "\n${GREEN}══════════════════════════════════════════════${NC}"
echo -e "${GREEN}  PROCESSAMENTO CONCLUÍDO! Build pronto. 🚀${NC}"
echo -e "${GREEN}══════════════════════════════════════════════${NC}"
ls -lh "$OUTPUT_DIR"
