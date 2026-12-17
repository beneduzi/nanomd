//! STUB: implemented by config lane.
use crate::style::InterfaceColors;
#[derive(Debug, Clone)]
pub struct Settings { pub colors: InterfaceColors }
impl Default for Settings { fn default() -> Self { Self { colors: InterfaceColors::default() } } }
