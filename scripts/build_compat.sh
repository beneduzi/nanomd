#!/usr/bin/env bash
# ═══════════════════════════════════════════════════════════════
# Build Compatível com Linux Legado (Ubuntu 20.04 / GLIBC 2.31)
# Utiliza Docker para garantir compatibilidade retroativa
# ═══════════════════════════════════════════════════════════════

set -euo pipefail

PROJECT_ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"

echo "Iniciando build compatível via Docker (Ubuntu 20.04)..."

docker run --rm \
  -v "$PROJECT_ROOT:/app" \
  -w /app \
  debian:11 bash -c '
    # Configurar ambiente sem interações
    export DEBIAN_FRONTEND=noninteractive
    
    # Atualizar repositório e instalar dependências do Tauri v2 (usando webkit 4.0)
    apt-get update && apt-get install -y \
      curl \
      build-essential \
      pkg-config \
      libssl-dev \
      libdbus-1-dev \
      libgtk-3-dev \
      libwebkit2gtk-4.0-dev \
      libjavascriptcoregtk-4.0-dev \
      librsvg2-dev \
      patchelf \
      libglib2.0-dev \
      libsoup2.4-dev
    
    # Instalar o Node.js 20 e NPM
    curl -fsSL https://deb.nodesource.com/setup_20.x | bash -
    apt-get install -y Bureau nodejs
    
    # Instalar o compilador Rust
    curl --proto "=https" --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
    source "$HOME/.cargo/env"
    
    # Instalar o tauri-cli v2 via Cargo
    cargo install tauri-cli --version "^2"
    
    # Limpar artefatos anteriores para evitar link incorreto com webkit 4.1
    cargo clean
    
    # Executar a compilação do pacote debian
    cargo tauri build --bundles deb
'

echo "Build finalizado com sucesso no Docker!"
echo "O arquivo compilado com GLIBC antigo está em:"
echo "  src-tauri/target/release/bundle/deb/nanomd_0.1.0_amd64.deb"
