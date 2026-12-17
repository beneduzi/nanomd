# NanoMD GUI 🦀

> Este diretório contém a GUI Tauri do NanoMD dentro do monorepo. A TUI e o core em Rust ficam na raiz (`src/`, crate `nanomd`); o binário da GUI é `nanomd-gui` (crate `gui/src-tauri`) e compartilha o core, incluindo o parser de CLI compatível com nano. Veja o `README.md` da raiz para a visão completa.

**NanoMD** é um editor e visualizador de Markdown ultra-rápido para Linux que combina a simplicidade e a eficiência dos atalhos de teclado do clássico **GNU Nano** com o poder de renderização em tempo real do **Markdown**, fórmulas matemáticas em **KaTeX/LaTeX** e diagramas **Mermaid**, tudo sob o aclamado tema **Dracula**.

---

## 🚀 Principais Recursos

- **Split Screen Vertical**: Visualize a renderização HTML em tempo real lado a lado com o editor de código Markdown.
- **Modos de Exibição Dinâmicos**: Alterne facilmente com um clique entre o modo Dividido, Apenas Editor (100% foco na escrita) ou Apenas Visualização.
- **Atalhos Legados do GNU Nano**: Atalhos clássicos como `Ctrl+O` (salvar), `Ctrl+R` (abrir), `Ctrl+K` (recortar), `Ctrl+U` (colar), além de recursos avançados do Nano como desfazer (`Alt+U`), refazer (`Alt+E`), ir para a primeira/última linha (`Alt+\` / `Alt+/`) e copiar sem recortar (`Alt+6`).
- **Suporte Avançado a Imagens**:
  - Drag & Drop de imagens locais direto no editor.
  - Seleção nativa de arquivos do sistema (`Ctrl+Shift+I`).
  - Renderização automática e segura de imagens relativas (`../pngs/imagem.png`) utilizando o protocolo de assets do Tauri.
- **KaTeX / LaTeX**: Fórmulas matemáticas avançadas inline e em blocos com carregamento 100% offline.
- **Diagramas Mermaid**: Crie fluxogramas, diagramas de sequência e gráficos com renderização automática sob o tema Dracula.
- **Régua de Limite de 80 Colunas**: Ative uma linha vertical guia (`Ctrl+Shift+C`) e justifique blocos de texto a 80 colunas (`Ctrl+J`) ou o documento inteiro (`Alt+J`).
- **Integração de Terminal (CLI)**: Inicialização rápida passando arquivos ou pastas diretamente da linha de comando.

---

## ⌨️ Tabela de Atalhos Rápidos

| Atalho | Ação |
|:---|:---|
| `Ctrl+G` | Ajuda / Atalhos |
| `Ctrl+O` | Salvar arquivo |
| `Ctrl+R` | Abrir arquivo (Diálogo nativo com fallback manual) |
| `Ctrl+W` | Buscar texto |
| `Ctrl+W` seguido de `Ctrl+R` | Alternar diretamente da Busca para a Substituição |
| `Ctrl+\\` | Buscar e Substituir texto |
| `Ctrl+K` | Recortar linha (pressionar consecutivamente concatena no buffer) |
| `Ctrl+U` | Colar buffer de recorte do Nano |
| `Ctrl+_` | Ir para uma linha específica |
| `Ctrl+X` | Fechar arquivo atual / Sair |
| `Ctrl+A` | Ir ao início da linha |
| `Ctrl+E` | Ir ao final da linha |
| `Ctrl+J` | Justificar parágrafo atual a 80 colunas |
| `Alt+J` | Justificar todo o documento a 80 colunas |
| `Alt+U` | Desfazer (Undo) |
| `Alt+E` | Refazer (Redo) |
| `Alt+6` | Copiar linha/seleção para o buffer sem recortar |
| `Alt+3` | Comentar / Descomentar linha ou seleção (`<!-- -->`) |
| `Alt+\` | Ir para a primeira linha do arquivo |
| `Alt+/` | Ir para a última linha do arquivo |
| `Ctrl+Shift+C` | Ativar/Desativar régua de 80 colunas |
| `Ctrl+Shift+I` | Inserir imagem através do diálogo do sistema |

---

## 📁 Uso via CLI

Você pode iniciar o **NanoMD** diretamente do terminal:

1. **Abrindo um único arquivo**:
   ```bash
   nanomd pasta/meu-documento.md
   ```
2. **Abrindo múltiplos arquivos em sequência**:
   ```bash
   nanomd arquivoA.md arquivoB.md
   ```
   *Pressionar `Ctrl+X` fechará o arquivo atual e abrirá o próximo da fila. O editor só fechará a janela ao finalizar o último.*

3. **Abrindo um diretório**:
   ```bash
   nanomd .
   ```
   *Abre o editor com um painel contendo todos os arquivos Markdown presentes na pasta local para seleção rápida.*

---

## 🛠️ Compilação e Instalação

O NanoMD é construído com **Rust** (backend com Tauri v2) e **JavaScript/CSS Vanilla** (frontend de alto desempenho).

### Pré-requisitos
Certifique-se de ter o Rust, Tauri CLI v2 (`cargo install tauri-cli --version "^2"`) e as dependências de desenvolvimento instalados. No Ubuntu/Debian:
```bash
sudo apt update
sudo apt install -y build-essential curl wget libssl-dev libdbus-1-dev libgtk-3-dev libwebkit2gtk-4.1-dev libjavascriptcoregtk-4.1-dev librsvg2-dev patchelf libglib2.0-dev libsoup-3.0-dev
```

### Compilar Pacote `.deb`
A partir da raiz do repositório, compile a partir de `gui/`:
```bash
cd gui
cargo tauri build --bundles deb
```
O pacote gerado fica em `../target/release/bundle/deb/` (o workspace usa `target/` na raiz). Também é possível usar os scripts em `gui/scripts/`:
```bash
bash gui/scripts/build_all.sh       # empacota o .deb em dist/
bash gui/scripts/verify_build.sh    # testa backend + frontend + build
```
Para rodar em desenvolvimento sem empacotar:
```bash
cd gui
cargo tauri build --debug --no-bundle
../target/debug/nanomd-gui /caminho/arquivo.md
```

---

## 📄 Licença

Frontend/GUI distribuído sob a licença MIT (`gui/LICENSE`). O core/TUI na raiz é GPL-3.0-or-later.
