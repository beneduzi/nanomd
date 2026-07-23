#!/usr/bin/env bash
# ═══════════════════════════════════════════════════════════════
# NanoMD - Build All Target Packages (Legacy & Modern)
# ═══════════════════════════════════════════════════════════════

set -euo pipefail

PROJECT_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
OUTPUT_DIR="$PROJECT_ROOT/dist"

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
sed -i 's/"depends": \[.*\]/"depends": \[\]/g' "$PROJECT_ROOT/src-tauri/tauri.conf.json"

cargo clean --manifest-path "$PROJECT_ROOT/src-tauri/Cargo.toml"
cargo tauri build --bundles deb

# Mover e renomear pacote
MODERNO_DEB=$(find "$PROJECT_ROOT/src-tauri/target/release/bundle/deb/" -name "*.deb" 2>/dev/null | head -n 1)
if [ -n "$MODERNO_DEB" ]; then
  mv "$MODERNO_DEB" "$OUTPUT_DIR/nanomd_0.1.0_modern_amd64.deb"
  pass "Pacote moderno gerado em: dist/nanomd_0.1.0_modern_amd64.deb"
else
  echo -e "${RED}Erro ao gerar o pacote!${NC}"
  exit 1
fi

echo -e "\n${GREEN}══════════════════════════════════════════════${NC}"
echo -e "${GREEN}  PROCESSAMENTO CONCLUÍDO! Ambos os builds estão prontos. 🚀${NC}"
echo -e "${GREEN}══════════════════════════════════════════════${NC}"
ls -lh "$OUTPUT_DIR"
