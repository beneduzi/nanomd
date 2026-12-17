//! Mermaid diagram rendering: crisp Unicode text via `vt-mermaid`, SVG
//! rasterisation through `oxmaid` + `resvg`, true-colour blocks and native
//! terminal graphics when available.

use crate::image_render;
use crate::preview::{ImageMode, Line, PreviewConfig, PreviewRow, Span};
use crate::style::{Color, Style};

fn error_line(msg: &str) -> PreviewRow {
    PreviewRow::Line(Line::new(
        0,
        vec![Span::new(format!("⚠ mermaid: {}", msg), Style::new().fg(Color::Ansi(9)).bold())],
    ))
}

fn error_with_source(msg: &str, source: &str) -> Vec<PreviewRow> {
    let mut rows = vec![error_line(msg)];
    rows.extend(source_lines(source));
    rows
}

fn source_lines(source: &str) -> Vec<PreviewRow> {
    source
        .lines()
        .map(|l| PreviewRow::Line(Line::new(2, vec![Span::new(l.to_string(), Style::new().fg(Color::Ansi(8)))])))
        .collect()
}

fn text_rows(source: &str, cfg: &PreviewConfig) -> Result<Vec<PreviewRow>, String> {
    let width = cfg.width.clamp(20, 300) as u16;
    let canvas = vt_mermaid::render(source, width).map_err(|e| e.to_string())?;
    let lines: Vec<String> = canvas
        .lines(vt_mermaid::GlyphSet::Unicode)
        .map(|l| l.trim_end().to_string())
        .collect();
    if lines.iter().all(|l| l.trim().is_empty()) {
        return Err("empty diagram".into());
    }
    let maxw = lines
        .iter()
        .map(|l| unicode_width::UnicodeWidthStr::width(l.as_str()))
        .max()
        .unwrap_or(0);
    let indent = cfg.width.saturating_sub(maxw) / 2;
    Ok(lines
        .into_iter()
        .map(|l| PreviewRow::Line(Line::new(indent, vec![Span::new(l, Style::new())])))
        .collect())
}

fn raster_block(source: &str, cfg: &PreviewConfig) -> Result<crate::preview::ImageBlock, String> {
    let svg = oxmaid::render(source).map_err(|e| format!("{e}"))?;
    image_render::rasterize_svg_block(&svg, "mermaid diagram", cfg)
}

/// Render a Mermaid diagram block for the preview.
pub fn render_mermaid(source: &str, cfg: &PreviewConfig) -> Vec<PreviewRow> {
    let source = source.trim();
    if source.is_empty() {
        return vec![error_line("empty diagram")];
    }
    if source.len() > 50_000 {
        return vec![error_line("diagram source is too large")];
    }
    let allow_graphics = matches!(cfg.mode, ImageMode::Auto | ImageMode::Graphics) && cfg.graphics.is_some();
    if allow_graphics {
        if let Ok(block) = raster_block(source, cfg) {
            return vec![PreviewRow::Image(block)];
        }
    }
    // Text layout: crisp and fast for the supported diagram families.
    if let Ok(rows) = text_rows(source, cfg) {
        return rows;
    }
    if cfg.mode == ImageMode::Off {
        return error_with_source("diagram type not supported in text mode", source);
    }
    // Remaining Mermaid diagram types (pie, xychart, journey, sankey, ...):
    // rasterise the SVG and draw with true-colour half blocks.
    match raster_block(source, cfg) {
        Ok(block) => {
            let lines = image_render::image_block_halfblock_lines(&block, cfg.width);
            if lines.is_empty() {
                error_with_source("could not rasterise diagram", source)
            } else {
                lines.into_iter().map(PreviewRow::Line).collect()
            }
        }
        Err(e) => {
            let mut rows = vec![error_line(&e)];
            rows.extend(source_lines(source));
            rows
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::preview::GraphicsProtocol;

    fn cfg() -> PreviewConfig {
        PreviewConfig::new(80, 24)
    }

    fn row_text(row: &PreviewRow) -> String {
        match row {
            PreviewRow::Line(l) => l.spans.iter().map(|s| s.text.as_str()).collect::<String>(),
            PreviewRow::Image(_) => "<image>".into(),
        }
    }

    #[test]
    fn flowchart_draws_boxes_and_labels() {
        let rows = render_mermaid("flowchart LR\n A[Start] --> B{Check}\n B -->|yes| C[Done]", &cfg());
        let text = rows.iter().map(row_text).collect::<Vec<_>>().join("\n");
        assert!(!rows.is_empty());
        assert!(text.contains("Start") && text.contains("Check") && text.contains("Done"), "{}", text);
        assert!(text.contains('┌') || text.contains('╭'));
    }

    #[test]
    fn sequence_and_other_text_diagrams() {
        let rows = render_mermaid("sequenceDiagram\n Alice->>Bob: Hello\n Bob-->>Alice: Hi", &cfg());
        let text = rows.iter().map(row_text).collect::<Vec<_>>().join("\n");
        assert!(text.contains("Alice") && text.contains("Bob") && text.contains("Hello"), "{}", text);
        let rows = render_mermaid("gantt\n title Plan\n section Build\n Task :a1, 2024-01-01, 2d", &cfg());
        assert!(!rows.is_empty());
    }

    #[test]
    fn empty_and_invalid_are_safe() {
        let rows = render_mermaid("   ", &cfg());
        assert!(row_text(&rows[0]).contains("empty"));
        let rows = render_mermaid("this is not a diagram at all !!!", &cfg());
        assert!(!rows.is_empty());
    }

    #[test]
    fn pie_uses_blocks_or_fallback_without_panicking() {
        let mut c = cfg();
        c.mode = ImageMode::Blocks;
        let rows = render_mermaid("pie title Pets\n \"Dogs\": 386\n \"Cats\": 85", &c);
        assert!(!rows.is_empty());
        let text = rows.iter().map(row_text).collect::<Vec<_>>().join("\n");
        assert!(text.contains('▀') || text.contains("mermaid"), "{}", text);
        c.mode = ImageMode::Off;
        let rows = render_mermaid("pie title Pets\n \"Dogs\": 386", &c);
        let text = rows.iter().map(row_text).collect::<Vec<_>>().join("\n");
        assert!(text.contains("mermaid") || text.contains("pie"));
    }

    #[test]
    fn graphics_mode_produces_image_row() {
        let mut c = cfg();
        c.mode = ImageMode::Graphics;
        c.graphics = Some(GraphicsProtocol::Kitty);
        let rows = render_mermaid("flowchart LR\n A[One] --> B[Two]", &c);
        assert!(matches!(&rows[0], PreviewRow::Image(b) if !b.png.is_empty() && b.width_cells > 0));
    }
}
