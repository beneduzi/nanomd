//! STUB: implemented by config lane.
use crate::options::Cli;
use crate::settings::Settings;
#[derive(Debug, Clone, Default)]
pub struct Config { pub settings: Settings }
impl Config { pub fn load(_cli: &Cli) -> Config { Config::default() } }
