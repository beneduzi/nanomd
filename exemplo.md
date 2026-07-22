# Arquivo de Teste — Markdowsando

Documento de exemplo para validar todas as funcionalidades do Markdowsando.

---

## 1. GitHub Flavored Markdown (GFM)

### Listas de Tarefas

- [x] Suporte a GFM ativado
- [x] Renderização em tempo real
- [x] Tema Dracula aplicado
- [ ] Adicionar mais notas aqui

### Tabela de Recursos

| Funcionalidade       | Status   | Nota                         |
|:---------------------|:---------|:-----------------------------|
| Split Screen         | ✅ OK    | 50/50 vertical               |
| Numeração de Linhas  | ✅ OK    | Sincronizada com scroll      |
| Guia de 80 Colunas   | ✅ OK    | Ativável com Ctrl+Shift+C    |
| Atalhos GNU Nano     | ✅ OK    | Ctrl+O/R/W/K/U/G/_/X         |
| KaTeX / LaTeX        | ✅ OK    | Inline e bloco               |
| Mermaid Diagrams     | ✅ OK    | Tema escuro Dracula          |
| Abertura via CLI     | ✅ OK    | `markdowsando arquivo.md`    |
| Pacote .deb          | ✅ OK    | Build nativo Linux           |

### Bloco de Código

```rust
fn main() {
    println!("Olá, Markdowsando! 🦀");
    let content = std::fs::read_to_string("notas.md").unwrap();
    println!("{}", content);
}
```

### Citação

> "Simplicidade é a sofisticação definitiva."
> — Leonardo da Vinci

---

## 2. Matemática com KaTeX / LaTeX

### Inline

A fórmula de Euler: $e^{i\pi} + 1 = 0$

Energia de Einstein: $E = mc^2$

Soma da série: $\sum_{i=1}^{n} i = \frac{n(n+1)}{2}$

### Bloco (displayMode)

$$
\int_0^\infty e^{-x^2} \, dx = \frac{\sqrt{\pi}}{2}
$$

$$
\mathbf{F} = m\mathbf{a} \quad \Rightarrow \quad F = ma
$$

$$
\nabla \cdot \mathbf{E} = \frac{\rho}{\varepsilon_0}, \qquad
\nabla \times \mathbf{B} = \mu_0 \mathbf{J} + \mu_0\varepsilon_0 \frac{\partial \mathbf{E}}{\partial t}
$$

---

## 3. Diagramas Mermaid

### Fluxograma

```mermaid
graph TD
    A[Terminal] -->|markdowsando arquivo.md| B[Markdowsando]
    B --> C[Split Screen]
    C --> D[Editor Raw\nCom gutter e régua]
    C --> E[Preview\nGFM + KaTeX + Mermaid]
    E --> F{Renderizadores}
    F --> G[marked.js\nGFM]
    F --> H[KaTeX\nLaTeX Math]
    F --> I[Mermaid\nDiagramas]
```

### Diagrama de Sequência

```mermaid
sequenceDiagram
    participant U as Usuário
    participant E as Editor
    participant P as Preview

    U->>E: Digita Markdown
    E->>P: Dispara evento input (debounced 150ms)
    P->>P: Processa KaTeX → GFM → Mermaid
    P-->>U: Renderiza resultado em tempo real
```

---

## 4. Teste de Rolagem e Linha 80

Esta seção contém texto longo para testar a régua de 80 colunas e a sincronização do gutter com o scroll.

Lorem ipsum dolor sit amet, consectetur adipiscing elit. Sed do eiusmod tempor incididunt ut labore et dolore magna aliqua. Ut enim ad minim veniam, quis nostrud exercitation ullamco laboris nisi ut aliquip ex ea commodo consequat. Duis aute irure dolor in reprehenderit in voluptate velit esse cillum dolore eu fugiat nulla pariatur. Excepteur sint occaecat cupidatat non proident, sunt in culpa qui officia deserunt mollit anim id est laborum.

Linha muito longa para testar a régua de coluna: AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA (>80 cols)

---

*Fim do arquivo de teste. Markdowsando — Editor Markdown para Linux 🦀*
