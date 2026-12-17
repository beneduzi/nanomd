//! STUB: implemented by preview-text lane.
use crate::preview::Line;

pub fn render_math(_tex: &str, _display: bool, _max_width: usize) -> Result<Vec<Line>, String> {
    Err("math renderer not implemented".into())
}
