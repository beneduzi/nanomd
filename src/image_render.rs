//! Picture decoding/rasterising, half-block fallback and graphics protocols.

use std::io::Cursor;

use base64::Engine;
use image::{DynamicImage, GenericImageView, ImageFormat, RgbaImage};
use unicode_width::UnicodeWidthStr;

use crate::preview::{GraphicsProtocol, ImageBlock, Line, PreviewConfig, Span};
use crate::style::{Color, Style};

#[derive(Debug, Clone)]
pub struct RasterImage {
    pub png: Vec<u8>,
    pub rgba: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

fn fit_pixels(pw: u32, ph: u32, cfg: &PreviewConfig) -> (u32, u32, u16, u16) {
    let (cw, ch) = (cfg.cell_px.0.max(1), cfg.cell_px.1.max(1));
    let cols = (cfg.width.saturating_sub(2)).max(4) as u32;
    let rows = cfg.height.min(24).max(4) as u32;
    let max_w = cols * cw;
    let max_h = rows * ch;
    let mut nw = pw.max(1);
    let mut nh = ph.max(1);
    if nw > max_w || nh > max_h {
        let sx = max_w as f64 / nw as f64;
        let sy = max_h as f64 / nh as f64;
        let s = sx.min(sy);
        nw = ((nw as f64 * s).round() as u32).max(1);
        nh = ((nh as f64 * s).round() as u32).max(1);
    }
    let cell_w = ((nw + cw - 1) / cw).max(1).min(cols) as u16;
    let cell_h = ((nh + ch - 1) / ch).max(1).min(rows) as u16;
    (nw, nh, cell_w, cell_h)
}

fn encode_png(rgba: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    DynamicImage::ImageRgba8(rgba.clone())
        .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
        .map_err(|e| format!("png encode: {e}"))?;
    Ok(out)
}

fn block_from_rgba(img: RgbaImage, alt: &str, cfg: &PreviewConfig) -> Result<ImageBlock, String> {
    let (pw, ph) = img.dimensions();
    let (nw, nh, cw, ch) = fit_pixels(pw, ph, cfg);
    let scaled = if (nw, nh) != (pw, ph) {
        image::imageops::resize(&img, nw, nh, image::imageops::FilterType::Triangle)
    } else {
        img
    };
    let png = encode_png(&scaled)?;
    Ok(ImageBlock {
        png,
        rgba: scaled.into_raw(),
        pixel_width: nw,
        pixel_height: nh,
        width_cells: cw,
        height_cells: ch,
        alt: alt.to_string(),
    })
}

/// Decode image bytes and fit them into the terminal grid described by `cfg`.
pub fn load_image_block(bytes: &[u8], alt: &str, cfg: &PreviewConfig) -> Result<ImageBlock, String> {
    let img = image::load_from_memory(bytes).map_err(|e| format!("image: {e}"))?;
    let rgba = img.to_rgba8();
    block_from_rgba(rgba, alt, cfg)
}

/// Rasterise an SVG document to PNG/RGBA, scaled to fit the grid.
pub fn rasterize_svg_block(svg: &str, alt: &str, cfg: &PreviewConfig) -> Result<ImageBlock, String> {
    let opts = usvg::Options::default();
    let tree = usvg::Tree::from_str(svg, &opts).map_err(|e| format!("svg: {e}"))?;
    let size = tree.size();
    let pw = size.width().max(1.0);
    let ph = size.height().max(1.0);
    let (cw, ch) = (cfg.cell_px.0.max(1), cfg.cell_px.1.max(1));
    let max_w = ((cfg.width.saturating_sub(2)).max(4) as u32) * cw;
    let max_h = (cfg.height.min(24).max(4) as u32) * ch;
    let mut scale = 1.0f32;
    if pw > max_w as f32 || ph > max_h as f32 {
        scale = (max_w as f32 / pw).min(max_h as f32 / ph).min(1.0);
    }
    let nw = ((pw * scale).ceil() as u32).max(1);
    let nh = ((ph * scale).ceil() as u32).max(1);
    let mut pixmap = resvg::tiny_skia::Pixmap::new(nw, nh).ok_or_else(|| "svg: invalid size".to_string())?;
    let sx = nw as f32 / pw;
    let sy = nh as f32 / ph;
    let transform = resvg::tiny_skia::Transform::from_scale(sx, sy);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    let png = pixmap.encode_png().map_err(|e| format!("svg png: {e}"))?;
    let rgba = RgbaImage::from_raw(nw, nh, pixmap.data().to_vec()).ok_or_else(|| "svg: bad pixmap".to_string())?;
    let (_, _, cell_w, cell_h) = fit_pixels(nw, nh, cfg);
    Ok(ImageBlock {
        png,
        rgba: rgba.into_raw(),
        pixel_width: nw,
        pixel_height: nh,
        width_cells: cell_w,
        height_cells: cell_h,
        alt: alt.to_string(),
    })
}

/// Convert an `ImageBlock` into true-colour half-block terminal rows.
pub fn image_block_halfblock_lines(block: &ImageBlock, max_width: usize) -> Vec<Line> {
    if block.rgba.len() < (block.pixel_width * block.pixel_height * 4) as usize || block.pixel_width == 0 || block.pixel_height == 0 {
        return Vec::new();
    }
    let max_width = max_width.max(1);
    let max_px_w = max_width as u32;
    let max_px_h = (max_width as u32) * 4; // at most 2 rows per column
    let mut img = RgbaImage::from_raw(block.pixel_width, block.pixel_height, block.rgba.clone()).unwrap();
    let (pw, ph) = img.dimensions();
    if pw > max_px_w || ph > max_px_h {
        let s = (max_px_w as f64 / pw as f64).min(max_px_h as f64 / ph as f64);
        let nw = ((pw as f64 * s).round() as u32).max(1);
        let nh = ((ph as f64 * s).round() as u32).max(1);
        img = image::imageops::resize(&img, nw, nh, image::imageops::FilterType::Triangle);
    }
    let (w, h) = img.dimensions();
    let indent = max_width.saturating_sub(w as usize) / 2;
    let mut lines = Vec::new();
    let mut y = 0u32;
    while y < h {
        let mut spans: Vec<Span> = Vec::new();
        let mut cur_text = String::new();
        let mut cur_style: Option<Style> = None;
        for x in 0..w {
            let top = *img.get_pixel(x, y);
            let bot = if y + 1 < h { Some(*img.get_pixel(x, y + 1)) } else { None };
            let alpha = |p: image::Rgba<u8>| p[3] >= 16;
            let (ch, style) = if !alpha(top) && !bot.map(alpha).unwrap_or(false) {
                (" ".to_string(), Style::new())
            } else if let Some(b) = bot.filter(|b| alpha(*b)) {
                let sf = if alpha(top) { Some(Color::Rgb(top[0], top[1], top[2])) } else { None };
                let sb = Some(Color::Rgb(b[0], b[1], b[2]));
                ("▀".to_string(), Style { fg: sf, bg: sb, ..Style::new() })
            } else if alpha(top) {
                ("▀".to_string(), Style { fg: Some(Color::Rgb(top[0], top[1], top[2])), bg: None, ..Style::new() })
            } else {
                (" ".to_string(), Style::new())
            };
            if cur_style == Some(style) {
                cur_text.push_str(&ch);
            } else {
                if let Some(st) = cur_style {
                    if !cur_text.is_empty() {
                        spans.push(Span::new(std::mem::take(&mut cur_text), st));
                    }
                }
                cur_style = Some(style);
                cur_text.push_str(&ch);
            }
        }
        if let Some(st) = cur_style {
            if !cur_text.is_empty() {
                spans.push(Span::new(cur_text, st));
            }
        }
        let width: usize = spans.iter().map(|s| UnicodeWidthStr::width(s.text.as_str())).sum();
        let outer = max_width.saturating_sub(width) / 2;
        lines.push(Line::new(outer, spans));
        y += 2;
    }
    lines
}

fn cur_fg_unused() -> Option<Color> {
    None
}

/// Detect picture support from environment variables.
pub fn detect_protocol() -> Option<GraphicsProtocol> {
    detect_protocol_with(&|k| std::env::var(k).ok())
}

fn detect_protocol_with(get: &dyn Fn(&str) -> Option<String>) -> Option<GraphicsProtocol> {
    if let Some(ov) = get("NANOMD_IMAGE_PROTOCOL") {
        return match ov.to_ascii_lowercase().as_str() {
            "kitty" => Some(GraphicsProtocol::Kitty),
            "iterm2" | "iterm" => Some(GraphicsProtocol::Iterm2),
            "sixel" => Some(GraphicsProtocol::Sixel),
            _ => None,
        };
    }
    let term = get("TERM").unwrap_or_default().to_ascii_lowercase();
    let program = get("TERM_PROGRAM").unwrap_or_default().to_ascii_lowercase();
    let lc_term = get("LC_TERMINAL").unwrap_or_default().to_ascii_lowercase();
    if get("KITTY_WINDOW_ID").is_some() || term.contains("kitty") || term.contains("ghostty") || program == "ghostty" || program == "wezterm" {
        return Some(GraphicsProtocol::Kitty);
    }
    if program == "iterm.app" || lc_term.contains("iterm") || program == "vscode" {
        return Some(GraphicsProtocol::Iterm2);
    }
    if term.contains("sixel") || term.contains("foot") || term.contains("mlterm") || term.contains("contour") || term.contains("yaft") || get("NANOMD_SIXEL").is_some() {
        return Some(GraphicsProtocol::Sixel);
    }
    None
}

pub fn protocol_label(p: GraphicsProtocol) -> &'static str {
    match p {
        GraphicsProtocol::Kitty => "kitty",
        GraphicsProtocol::Iterm2 => "iterm2",
        GraphicsProtocol::Sixel => "sixel",
    }
}

fn tmux_wrap(payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + 16);
    out.extend_from_slice(b"\x1bPtmux;\x1b");
    for &b in payload {
        if b == 0x1b {
            out.push(0x1b);
        }
        out.push(b);
    }
    out.extend_from_slice(b"\x1b\\");
    out
}

fn wrap_for_tmux(payload: &[u8]) -> Vec<u8> {
    if std::env::var_os("TMUX").is_some() {
        tmux_wrap(payload)
    } else {
        payload.to_vec()
    }
}

fn sixel_encode(block: &ImageBlock, max_w: u32, max_h: u32) -> Vec<u8> {
    if block.rgba.is_empty() || block.pixel_width == 0 || block.pixel_height == 0 {
        return Vec::new();
    }
    let Some(img0) = RgbaImage::from_raw(block.pixel_width, block.pixel_height, block.rgba.clone()) else { return Vec::new() };
    let (pw, ph) = img0.dimensions();
    let mut img = img0;
    if pw > max_w || ph > max_h {
        let s = (max_w as f64 / pw as f64).min(max_h as f64 / ph as f64);
        let nw = ((pw as f64 * s).round() as u32).max(1);
        let nh = ((ph as f64 * s).round() as u32).max(1);
        img = image::imageops::resize(&img, nw, nh, image::imageops::FilterType::Triangle);
    }
    let (w, h) = img.dimensions();
    let levels = [0u8, 85, 170, 255];
    let mut out = Vec::new();
    out.extend_from_slice(format!("\x1bPq\"1;1;{};{}", w, h).as_bytes());
    // Palette: 4x4x4 fixed cube, registers 0..=63.
    for r in 0..4u8 {
        for g in 0..4u8 {
            for b in 0..4u8 {
                let idx = r * 16 + g * 4 + b;
                out.extend_from_slice(format!("#{};2;{};{};{}", idx, levels[r as usize] as u32 * 100 / 255, levels[g as usize] as u32 * 100 / 255, levels[b as usize] as u32 * 100 / 255).as_bytes());
            }
        }
    }
    let quant = |v: u8| -> u8 {
        if v < 43 { 0 } else if v < 128 { 1 } else if v < 213 { 2 } else { 3 }
    };
    let mut y0 = 0u32;
    while y0 < h {
        let rows = (h - y0).min(6);
        let mut used = [false; 64];
        for y in 0..rows {
            for x in 0..w {
                let p = *img.get_pixel(x, y0 + y);
                let (r, g, b) = if p[3] < 128 { (0, 0, 0) } else { (quant(p[0]), quant(p[1]), quant(p[2])) };
                used[(r * 16 + g * 4 + b) as usize] = true;
            }
        }
        let mut first_color = true;
        for (ci, is_used) in used.iter().enumerate() {
            if !is_used {
                continue;
            }
            if !first_color {
                out.push(b'$');
            }
            first_color = false;
            out.extend_from_slice(format!("#{}", ci).as_bytes());
            let mut x = 0u32;
            let mut run_char: Option<u8> = None;
            let mut run_len = 0u32;
            let flush = |out: &mut Vec<u8>, ch: Option<u8>, len: u32| {
                if let Some(c) = ch {
                    if len > 3 {
                        out.extend_from_slice(format!("!{}{}", len, c as char).as_bytes());
                    } else {
                        for _ in 0..len {
                            out.push(c);
                        }
                    }
                }
            };
            while x < w {
                let p = *img.get_pixel(x, y0 + (0..rows).next().unwrap_or(0));
                // Determine the sixel glyph for this column and color.
                let mut bits = 0u8;
                for y in 0..6u32 {
                    if y < rows {
                        let p = *img.get_pixel(x, y0 + y);
                        let (r, g, b) = if p[3] < 128 { (0, 0, 0) } else { (quant(p[0]), quant(p[1]), quant(p[2])) };
                        let idx = (r * 16 + g * 4 + b) as usize;
                        if idx == ci {
                            bits |= 1 << y;
                        }
                    }
                }
                let c = 63 + bits;
                let _ = p;
                if run_char == Some(c) {
                    run_len += 1;
                } else {
                    flush(&mut out, run_char, run_len);
                    run_char = Some(c);
                    run_len = 1;
                }
                x += 1;
            }
            flush(&mut out, run_char, run_len);
        }
        out.push(b'-');
        y0 += 6;
    }
    out.extend_from_slice(b"\x1b\\");
    out
}

/// Raw bytes that position the cursor at `(x_cell, y_cell)` and paint `block`.
pub fn emit_image_sequence(protocol: GraphicsProtocol, block: &ImageBlock, x_cell: u16, y_cell: u16) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(format!("\x1b[{};{}H", y_cell.saturating_add(1), x_cell.saturating_add(1)).as_bytes());
    let b64 = base64::engine::general_purpose::STANDARD.encode(&block.png);
    match protocol {
        GraphicsProtocol::Kitty => {
            let payload = format!("\x1b_Ga=T,f=100,t=d,c={},r={},C=1,q=2;{}\x1b\\", block.width_cells.max(1), block.height_cells.max(1), b64);
            out.extend_from_slice(&wrap_for_tmux(payload.as_bytes()));
        }
        GraphicsProtocol::Iterm2 => {
            let payload = format!("\x1b]1337;File=inline=1;width={};height={};preserveAspectRatio=1:{}\x07", block.width_cells.max(1), block.height_cells.max(1), b64);
            out.extend_from_slice(&wrap_for_tmux(payload.as_bytes()));
        }
        GraphicsProtocol::Sixel => {
            let seq = sixel_encode(block, (block.width_cells.max(1) as u32) * 8, (block.height_cells.max(1) as u32) * 16);
            out.extend_from_slice(&wrap_for_tmux(&seq));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn test_block() -> ImageBlock {
        // 2x2 RGBA: top row red/green, bottom row blue/white.
        let rgba = vec![
            255, 0, 0, 255, 0, 255, 0, 255,
            0, 0, 255, 255, 255, 255, 255, 255,
        ];
        let img = RgbaImage::from_raw(2, 2, rgba.clone()).unwrap();
        let png = encode_png(&img).unwrap();
        ImageBlock { png, rgba, pixel_width: 2, pixel_height: 2, width_cells: 2, height_cells: 1, alt: "t".into() }
    }

    #[test]
    fn halfblock_uses_fg_and_bg() {
        let b = test_block();
        let lines = image_block_halfblock_lines(&b, 10);
        assert_eq!(lines.len(), 1);
        let l = &lines[0];
        assert_eq!(l.spans.len(), 2);
        assert_eq!(l.spans[0].text, "▀");
        assert_eq!(l.spans[0].style.fg, Some(Color::Rgb(255, 0, 0)));
        assert_eq!(l.spans[0].style.bg, Some(Color::Rgb(0, 0, 255)));
        assert_eq!(l.spans[1].style.fg, Some(Color::Rgb(0, 255, 0)));
        assert_eq!(l.spans[1].style.bg, Some(Color::Rgb(255, 255, 255)));
        assert_eq!(l.indent, 4);
        assert_eq!(l.width(), 6);
    }

    #[test]
    fn odd_height_and_transparency() {
        let rgba = vec![255, 0, 0, 255, 0, 0, 0, 0, 0, 0, 0, 0, 0, 255, 0, 255];
        let img = RgbaImage::from_raw(2, 2, rgba.clone()).unwrap();
        let png = encode_png(&img).unwrap();
        let b = ImageBlock { png, rgba, pixel_width: 2, pixel_height: 2, width_cells: 2, height_cells: 1, alt: "".into() };
        let lines = image_block_halfblock_lines(&b, 4);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].spans[0].style.bg, None);
        assert_eq!(lines[0].spans[1].style.fg, None);
        assert_eq!(lines[0].spans[1].style.bg, Some(Color::Rgb(0, 255, 0)));
        assert_eq!(lines[0].spans[0].text, "▀");
        assert_eq!(lines[0].spans[1].text, "▀");
    }

    #[test]
    fn load_image_block_from_png() {
        let b = test_block();
        let cfg = PreviewConfig::new(40, 20);
        let out = load_image_block(&b.png, "red", &cfg).unwrap();
        assert_eq!(out.pixel_width, 2);
        assert_eq!(out.alt, "red");
        assert!(out.width_cells <= 38 && out.height_cells <= 20);
        assert!(load_image_block(b"not an image", "", &cfg).is_err());
    }

    #[test]
    fn protocol_detection() {
        let env = |pairs: &'static [(&'static str, &'static str)]| {
            move |k: &str| pairs.iter().find(|(a, _)| *a == k).map(|(_, v)| v.to_string())
        };
        assert_eq!(detect_protocol_with(&env(&[("KITTY_WINDOW_ID", "1")])), Some(GraphicsProtocol::Kitty));
        assert_eq!(detect_protocol_with(&env(&[("TERM", "xterm-kitty")])), Some(GraphicsProtocol::Kitty));
        assert_eq!(detect_protocol_with(&env(&[("TERM_PROGRAM", "iTerm.app")])), Some(GraphicsProtocol::Iterm2));
        assert_eq!(detect_protocol_with(&env(&[("TERM", "foot")])), Some(GraphicsProtocol::Sixel));
        assert_eq!(detect_protocol_with(&env(&[("TERM", "xterm-256color")])), None);
        assert_eq!(detect_protocol_with(&env(&[("TERM", "xterm-kitty"), ("NANOMD_IMAGE_PROTOCOL", "off")])), None);
        assert_eq!(detect_protocol_with(&env(&[("NANOMD_IMAGE_PROTOCOL", "sixel")])), Some(GraphicsProtocol::Sixel));
    }

    #[test]
    fn emitters_have_protocol_markers() {
        let b = test_block();
        let kitty = emit_image_sequence(GraphicsProtocol::Kitty, &b, 3, 4);
        let s = String::from_utf8_lossy(&kitty);
        assert!(s.starts_with("\x1b[5;4H"));
        assert!(s.contains("\x1b_Ga=T,f=100,t=d,c=2,r=1,C=1,q=2;"));
        assert!(s.ends_with("\x1b\\"));
        let iterm = String::from_utf8_lossy(&emit_image_sequence(GraphicsProtocol::Iterm2, &b, 0, 0)).to_string();
        assert!(iterm.contains("\x1b]1337;File=inline=1;width=2;height=1;preserveAspectRatio=1:"));
        let sixel = emit_image_sequence(GraphicsProtocol::Sixel, &b, 0, 0);
        let ss = String::from_utf8_lossy(&sixel);
        assert!(ss.contains("\x1bPq\"1;1;2;2"));
        assert!(ss.ends_with("\x1b\\"));
        assert!(ss.contains("#0;2;"));
    }

    #[test]
    fn rasterize_simple_svg() {
        let svg = r##"<svg xmlns="http://www.w3.org/2000/svg" width="40" height="20"><rect width="40" height="20" fill="#ff0000"/></svg>"##;
        let cfg = PreviewConfig::new(40, 20);
        let b = rasterize_svg_block(svg, "mermaid", &cfg).unwrap();
        assert!(b.png.starts_with(&[0x89, b'P', b'N', b'G']));
        assert!(b.pixel_width > 0 && b.pixel_height > 0);
        assert!(rasterize_svg_block("<not-svg", "x", &cfg).is_err());
    }
}
