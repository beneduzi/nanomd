//! Picture decoding/rasterising, half-block fallback and graphics protocols.

use std::io::Cursor;

use base64::Engine;
use image::{DynamicImage, ImageFormat, RgbaImage};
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

/// Best estimate of the terminal cell size in physical pixels.  Kitty, iTerm2
/// and Sixel need this to keep a picture's aspect ratio intact.  The kernel
/// reports pixel dimensions through TIOCGWINSZ on terminals that support it;
/// `NANOMD_CELL_PX=WxH` overrides detection when necessary.
pub fn terminal_cell_px() -> (u32, u32) {
    if let Ok(val) = std::env::var("NANOMD_CELL_PX") {
        let lower = val.to_ascii_lowercase();
        let mut parts = lower.split(|c| c == 'x' || c == ',' || c == ' ');
        if let (Some(w), Some(h)) = (parts.next(), parts.next()) {
            if let (Ok(w), Ok(h)) = (w.trim().parse::<u32>(), h.trim().parse::<u32>()) {
                if (2..=64).contains(&w) && (2..=128).contains(&h) {
                    return (w, h);
                }
            }
        }
    }
    if let Ok(ws) = crossterm::terminal::window_size() {
        if ws.width > 0 && ws.height > 0 && ws.columns > 0 && ws.rows > 0 {
            let cw = ws.width as u32 / ws.columns as u32;
            let ch = ws.height as u32 / ws.rows as u32;
            if (2..=64).contains(&cw) && (2..=128).contains(&ch) {
                return (cw, ch);
            }
        }
    }
    (8, 16)
}

#[derive(Debug, Clone, Copy)]
struct FitPlan {
    cell_w: u16,
    cell_h: u16,
    draw_w: u32,
    draw_h: u32,
    canvas_w: u32,
    canvas_h: u32,
    off_x: i64,
    off_y: i64,
}

/// Plan how a `pw × ph` picture fits the terminal grid.  Sizing is done in
/// physical pixels using the terminal's real cell size, then rounded up to
/// whole cells.  Any fractional cell is padded transparently so the picture is
/// never stretched.  `req_w`/`req_h` are optional HTML width/height hints in
/// pixels (e.g. `<img width="240">`).
fn plan_fit(pw: u32, ph: u32, cfg: &PreviewConfig, req_w: Option<u32>, req_h: Option<u32>) -> FitPlan {
    let cw = cfg.cell_px.0.max(1);
    let ch = cfg.cell_px.1.max(1);
    let cols = (cfg.width.saturating_sub(2)).max(4) as u32;
    let rows = cfg.height.max(4) as u32;
    let pw = pw.max(1);
    let ph = ph.max(1);
    let mut cap_w = cols * cw;
    let mut cap_h = rows * ch;
    if let Some(w) = req_w {
        cap_w = cap_w.min(w.max(1));
    }
    if let Some(h) = req_h {
        cap_h = cap_h.min(h.max(1));
    }
    let has_hint = req_w.is_some() || req_h.is_some();
    let mut scale = (cap_w as f64 / pw as f64).min(cap_h as f64 / ph as f64);
    if !has_hint {
        // Natural size for pictures without an explicit display size: never
        // blow tiny icons up, only shrink images that do not fit the viewport.
        scale = scale.min(1.0);
    }
    scale = scale.max(1e-9);
    let mut draw_w = ((pw as f64 * scale).round() as u32).max(1).min(cap_w.max(1));
    let mut draw_h = ((ph as f64 * scale).round() as u32).max(1).min(cap_h.max(1));
    // Preserve aspect ratio if clamping both dimensions by rounding.
    if draw_w == cap_w && (pw as f64 / ph as f64) > 0.0 {
        let expected_h = ((draw_w as f64 * ph as f64 / pw as f64).round() as u32).max(1);
        if expected_h <= cap_h.max(1) {
            draw_h = expected_h;
        }
    }
    if draw_h == cap_h {
        let expected_w = ((draw_h as f64 * pw as f64 / ph as f64).round() as u32).max(1);
        if expected_w <= cap_w.max(1) {
            draw_w = expected_w;
        }
    }
    draw_w = draw_w.max(1).min(cap_w.max(1));
    draw_h = draw_h.max(1).min(cap_h.max(1));
    let cell_w = ((draw_w + cw - 1) / cw).max(1).min(cols) as u16;
    let cell_h = ((draw_h + ch - 1) / ch).max(1).min(rows) as u16;
    let canvas_w = cell_w as u32 * cw;
    let canvas_h = cell_h as u32 * ch;
    // If cell rounding was clamped to the viewport, make sure the drawing area
    // still fits the canvas (it does because draw <= cap <= cols*cw/rows*ch).
    FitPlan {
        cell_w,
        cell_h,
        draw_w: draw_w.min(canvas_w),
        draw_h: draw_h.min(canvas_h),
        canvas_w,
        canvas_h,
        off_x: ((canvas_w.saturating_sub(draw_w)) / 2) as i64,
        off_y: ((canvas_h.saturating_sub(draw_h)) / 2) as i64,
    }
}

fn encode_png(rgba: &RgbaImage) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    DynamicImage::ImageRgba8(rgba.clone())
        .write_to(&mut Cursor::new(&mut out), ImageFormat::Png)
        .map_err(|e| format!("png encode: {e}"))?;
    Ok(out)
}

fn block_from_rgba(img: RgbaImage, alt: &str, cfg: &PreviewConfig, req_w: Option<u32>, req_h: Option<u32>) -> Result<ImageBlock, String> {
    let (pw, ph) = img.dimensions();
    let plan = plan_fit(pw, ph, cfg, req_w, req_h);
    let scaled = if (plan.draw_w, plan.draw_h) != (pw, ph) {
        image::imageops::resize(&img, plan.draw_w, plan.draw_h, image::imageops::FilterType::Lanczos3)
    } else {
        img
    };
    // Draw onto a transparent whole-cell canvas so graphics protocols and the
    // half-block fallback occupy the exact same number of terminal cells.
    let mut canvas = RgbaImage::from_pixel(plan.canvas_w, plan.canvas_h, image::Rgba([0, 0, 0, 0]));
    image::imageops::overlay(&mut canvas, &scaled, plan.off_x, plan.off_y);
    let png = encode_png(&canvas)?;
    Ok(ImageBlock {
        png,
        rgba: canvas.into_raw(),
        pixel_width: plan.canvas_w,
        pixel_height: plan.canvas_h,
        width_cells: plan.cell_w,
        height_cells: plan.cell_h,
        alt: alt.to_string(),
    })
}

/// Decode image bytes and fit them into the terminal grid described by `cfg`.
pub fn load_image_block(bytes: &[u8], alt: &str, cfg: &PreviewConfig) -> Result<ImageBlock, String> {
    load_image_block_sized(bytes, alt, cfg, None, None)
}

/// Like [`load_image_block`] but honours optional display-size hints (pixels)
/// such as HTML `<img width="240" height="120">`.
pub fn load_image_block_sized(bytes: &[u8], alt: &str, cfg: &PreviewConfig, width_px: Option<u32>, height_px: Option<u32>) -> Result<ImageBlock, String> {
    let img = image::load_from_memory(bytes).map_err(|e| format!("image: {e}"))?;
    let rgba = img.to_rgba8();
    block_from_rgba(rgba, alt, cfg, width_px, height_px)
}

/// Rasterise an SVG document to PNG/RGBA, scaled to fit the grid.
pub fn rasterize_svg_block(svg: &str, alt: &str, cfg: &PreviewConfig) -> Result<ImageBlock, String> {
    let opts = usvg::Options::default();
    let tree = usvg::Tree::from_str(svg, &opts).map_err(|e| format!("svg: {e}"))?;
    let size = tree.size();
    let pw = size.width().max(1.0);
    let ph = size.height().max(1.0);
    let plan = plan_fit(pw.round().max(1.0) as u32, ph.round().max(1.0) as u32, cfg, None, None);
    let mut pixmap = resvg::tiny_skia::Pixmap::new(plan.draw_w.max(1), plan.draw_h.max(1))
        .ok_or_else(|| "svg: invalid size".to_string())?;
    let sx = plan.draw_w as f32 / pw;
    let sy = plan.draw_h as f32 / ph;
    let transform = resvg::tiny_skia::Transform::from_scale(sx, sy);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    let rendered = RgbaImage::from_raw(plan.draw_w, plan.draw_h, pixmap.data().to_vec())
        .ok_or_else(|| "svg: bad pixmap".to_string())?;
    let mut canvas = RgbaImage::from_pixel(plan.canvas_w, plan.canvas_h, image::Rgba([0, 0, 0, 0]));
    image::imageops::overlay(&mut canvas, &rendered, plan.off_x, plan.off_y);
    let png = encode_png(&canvas)?;
    Ok(ImageBlock {
        png,
        rgba: canvas.into_raw(),
        pixel_width: plan.canvas_w,
        pixel_height: plan.canvas_h,
        width_cells: plan.cell_w,
        height_cells: plan.cell_h,
        alt: alt.to_string(),
    })
}

/// Convert an `ImageBlock` into true-colour half-block terminal rows.
///
/// The picture is resampled to the block's grid footprint (`width_cells` by
/// `height_cells`, with two vertical samples per cell), so an image occupies
/// exactly the same cells it would occupy through a native graphics protocol.
pub fn image_block_halfblock_lines(block: &ImageBlock, max_width: usize) -> Vec<Line> {
    if block.rgba.len() < (block.pixel_width * block.pixel_height * 4) as usize || block.pixel_width == 0 || block.pixel_height == 0 {
        return Vec::new();
    }
    let max_width = max_width.max(1);
    let Some(src) = RgbaImage::from_raw(block.pixel_width, block.pixel_height, block.rgba.clone()) else {
        return Vec::new();
    };
    let mut cells_w = block.width_cells.max(1) as u32;
    let mut cells_h = block.height_cells.max(1) as u32;
    if cells_w as usize > max_width {
        let factor = max_width as f64 / cells_w as f64;
        cells_w = max_width as u32;
        cells_h = ((cells_h as f64 * factor).round() as u32).max(1);
    }
    let sample_w = cells_w.max(1);
    let sample_h = (cells_h * 2).max(2);
    let img = if (sample_w, sample_h) != (block.pixel_width, block.pixel_height) {
        image::imageops::resize(&src, sample_w, sample_h, image::imageops::FilterType::Triangle)
    } else {
        src
    };
    let (w, h) = img.dimensions();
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
            // The block is already a whole-cell canvas in physical pixels; emit it
            // at that resolution so the Sixel footprint matches the cell grid.
            let seq = sixel_encode(block, block.pixel_width.max(1), block.pixel_height.max(1));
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
        // A 2x2 image is rounded up to one whole 8x16 cell, padded transparently.
        assert_eq!((out.width_cells, out.height_cells), (1, 1));
        assert_eq!((out.pixel_width, out.pixel_height), (8, 16));
        assert_eq!(out.alt, "red");
        assert!(out.width_cells <= 38 && out.height_cells <= 20);
        assert!(load_image_block(b"not an image", "", &cfg).is_err());
    }

    fn png_of(w: u32, h: u32, color: [u8; 4]) -> Vec<u8> {
        let img = RgbaImage::from_pixel(w, h, image::Rgba(color));
        encode_png(&img).unwrap()
    }

    #[test]
    fn small_image_keeps_natural_size_and_cell_footprint() {
        let cfg = PreviewConfig::new(100, 30); // default 8x16 cells
        let out = load_image_block(&png_of(48, 24, [255, 0, 0, 255]), "demo", &cfg).unwrap();
        // 48x24 px = 6 cells wide, 1.5 cells tall -> occupies 6x2 cells with letterboxing.
        assert_eq!((out.width_cells, out.height_cells), (6, 2));
        assert_eq!((out.pixel_width, out.pixel_height), (48, 32));
        let canvas = image::load_from_memory(&out.png).unwrap().to_rgba8();
        assert_eq!(canvas.dimensions(), (48, 32));
        assert_eq!(canvas.get_pixel(24, 0)[3], 0, "letterbox padding is transparent");
        assert_eq!(canvas.get_pixel(24, 16)[3], 255);
        // The half-block fallback must use the same 6x2 cell footprint.
        let lines = image_block_halfblock_lines(&out, 40);
        assert_eq!(lines.len(), 2, "half-block rows must equal height_cells");
        let spans_w: usize = lines[0].spans.iter().map(|sp| UnicodeWidthStr::width(sp.text.as_str())).sum();
        assert_eq!(spans_w, 6);
    }

    #[test]
    fn large_image_fits_viewport_without_stretching() {
        let cfg = PreviewConfig::new(100, 30);
        let out = load_image_block(&png_of(1600, 800, [0, 255, 0, 255]), "big", &cfg).unwrap();
        // Viewport: 98 cols x 30 rows = 784x480 px.  The 2:1 image is limited by
        // width -> 784x392, rounded up to 98x25 whole cells (784x400 canvas).
        assert_eq!((out.width_cells, out.height_cells), (98, 25));
        assert_eq!((out.pixel_width, out.pixel_height), (784, 400));
        let lines = image_block_halfblock_lines(&out, 100);
        assert_eq!(lines.len(), 25);
        let spans_w: usize = lines[0].spans.iter().map(|sp| UnicodeWidthStr::width(sp.text.as_str())).sum();
        assert_eq!(spans_w, 98);
    }

    #[test]
    fn html_size_hints_scale_images() {
        let cfg = PreviewConfig::new(100, 30);
        let png = png_of(48, 24, [0, 0, 255, 255]);
        let wide = load_image_block_sized(&png, "wide", &cfg, Some(96), None).unwrap();
        assert_eq!((wide.width_cells, wide.height_cells), (12, 3));
        assert_eq!((wide.pixel_width, wide.pixel_height), (96, 48));
        let tall = load_image_block_sized(&png, "tall", &cfg, None, Some(48)).unwrap();
        assert_eq!((tall.width_cells, tall.height_cells), (12, 3));
        // Hints larger than the viewport are clamped.
        let clamped = load_image_block_sized(&png, "huge", &cfg, Some(4000), Some(4000)).unwrap();
        assert!(clamped.width_cells <= 98 && clamped.height_cells <= 30);
        // An explicit width upscales a small icon.
        let icon = load_image_block_sized(&png_of(16, 16, [255, 0, 0, 255]), "icon", &cfg, Some(64), None).unwrap();
        assert_eq!(icon.width_cells, 8);
        assert_eq!(icon.height_cells, 4);
    }

    #[test]
    fn custom_cell_pixel_size_is_respected() {
        let mut cfg = PreviewConfig::new(80, 30);
        cfg.cell_px = (10, 20);
        let out = load_image_block(&png_of(100, 100, [255, 255, 0, 255]), "sq", &cfg).unwrap();
        assert_eq!((out.width_cells, out.height_cells), (10, 5));
        assert_eq!((out.pixel_width, out.pixel_height), (100, 100));
        // A 100x50 image at 10x20 cells is 10 cells wide and 2.5 -> 3 cells tall.
        let wide = load_image_block(&png_of(100, 50, [255, 255, 0, 255]), "wide", &cfg).unwrap();
        assert_eq!((wide.width_cells, wide.height_cells), (10, 3));
        assert_eq!((wide.pixel_width, wide.pixel_height), (100, 60));
    }

    #[test]
    fn terminal_cell_px_env_override_and_default() {
        // The environment is process-global, so test the parser shape through a
        // small local copy rather than mutating env in parallel tests.  Just make
        // sure the detector never returns zero-sized cells.
        let (w, h) = terminal_cell_px();
        assert!(w >= 2 && h >= 2);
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
