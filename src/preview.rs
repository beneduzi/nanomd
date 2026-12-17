//! Shared data types for the rendered Markdown preview.
//!
//! The preview pipeline is deliberately independent from the terminal backend:
//! `markdown` turns source text into a `PreviewDoc` made of styled text rows and
//! optional image blocks. `ui`/`image_render` decide how to paint those rows.

use std::path::PathBuf;

use crate::style::Style;

/// A run of text sharing one style.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Span {
    pub text: String,
    pub style: Style,
}

impl Span {
    pub fn new(text: impl Into<String>, style: Style) -> Self {
        Self {
            text: text.into(),
            style,
        }
    }
}

/// One fully laid-out preview row (already wrapped to the preview width).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Line {
    /// Leading indentation in cells (used for centred display math, for example).
    pub indent: usize,
    pub spans: Vec<Span>,
}

impl Line {
    pub fn new(indent: usize, spans: Vec<Span>) -> Self {
        Self { indent, spans }
    }

    pub fn plain(text: impl Into<String>) -> Self {
        Self {
            indent: 0,
            spans: vec![Span::new(text, Style::new())],
        }
    }

    pub fn empty() -> Self {
        Self::default()
    }

    /// Visible width of this row in terminal cells.
    pub fn width(&self) -> usize {
        self.indent
            + self
                .spans
                .iter()
                .map(|s| unicode_width::UnicodeWidthStr::width(s.text.as_str()))
                .sum::<usize>()
    }
}

/// A rendered picture ready for a picture-capable terminal or block fallback.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageBlock {
    /// PNG-encoded pixels (used by Kitty/iTerm2 and cached for repaints).
    pub png: Vec<u8>,
    /// RGBA8 pixels, row-major, `pixel_width * pixel_height * 4` bytes.
    pub rgba: Vec<u8>,
    pub pixel_width: u32,
    pub pixel_height: u32,
    /// Size the image should occupy on the terminal grid.
    pub width_cells: u16,
    pub height_cells: u16,
    pub alt: String,
}

/// A row in the preview: either styled text or an inline picture block.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PreviewRow {
    Line(Line),
    Image(ImageBlock),
}

/// How the preview should draw pictures (Markdown images and Mermaid diagrams).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageMode {
    /// Use graphics protocols when available, otherwise fall back to blocks.
    Auto,
    /// Force graphics protocols (falls back to blocks if unsupported).
    Graphics,
    /// Always draw pictures with true-colour half blocks.
    Blocks,
    /// Never draw pictures; show alt text / placeholders.
    Off,
}

impl ImageMode {
    pub fn cycle(self) -> Self {
        match self {
            ImageMode::Auto => ImageMode::Graphics,
            ImageMode::Graphics => ImageMode::Blocks,
            ImageMode::Blocks => ImageMode::Off,
            ImageMode::Off => ImageMode::Auto,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ImageMode::Auto => "auto",
            ImageMode::Graphics => "graphics",
            ImageMode::Blocks => "blocks",
            ImageMode::Off => "off",
        }
    }
}

/// Picture protocols understood by `image_render`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GraphicsProtocol {
    Kitty,
    Iterm2,
    Sixel,
}

/// Everything the preview renderers need to know about their destination.
#[derive(Debug, Clone)]
pub struct PreviewConfig {
    /// Total text width available for the rendered document, in cells.
    pub width: usize,
    /// Height of the preview viewport, in rows (used to bound image height).
    pub height: usize,
    pub mode: ImageMode,
    /// `Some` when the terminal can display pictures with a graphics protocol.
    pub graphics: Option<GraphicsProtocol>,
    /// Directory used to resolve relative image links.
    pub base_dir: PathBuf,
    /// Approximate terminal cell size in pixels (width, height).
    pub cell_px: (u32, u32),
}

impl PreviewConfig {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width: width.max(20),
            height: height.max(4),
            mode: ImageMode::Auto,
            graphics: None,
            base_dir: PathBuf::from("."),
            cell_px: (8, 16),
        }
    }

    pub fn columns(&self) -> usize {
        self.width.max(20)
    }
}

/// Result of rendering a Markdown document.
#[derive(Debug, Clone, Default)]
pub struct PreviewDoc {
    pub rows: Vec<PreviewRow>,
    pub warnings: Vec<String>,
}

impl PreviewDoc {
    pub fn line_count(&self) -> usize {
        self.rows.len()
    }
}
