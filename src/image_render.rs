//! STUB: implemented by preview-graphics lane.
use crate::preview::{ImageBlock, Line, PreviewConfig};

pub fn load_image_block(_bytes: &[u8], _alt: &str, _cfg: &PreviewConfig) -> Result<ImageBlock, String> {
    Err("image renderer not implemented".into())
}

pub fn image_block_halfblock_lines(_block: &ImageBlock, _max_width: usize) -> Vec<Line> {
    Vec::new()
}
