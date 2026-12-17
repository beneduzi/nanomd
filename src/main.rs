use std::io::Write;
use std::process::ExitCode;

use nanomd::app;
use nanomd::config::Config;
use nanomd::options::{self, CliAction};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let cli = match options::parse_cli(&args) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("nanomd: {}", e);
            eprintln!("Try 'nanomd --help' for more information.");
            return ExitCode::from(1);
        }
    };
    match cli.action {
        CliAction::Help => {
            print!("{}", options::help_text());
            let _ = std::io::stdout().flush();
            return ExitCode::SUCCESS;
        }
        CliAction::Version => {
            print!("{}", options::version_text());
            let _ = std::io::stdout().flush();
            return ExitCode::SUCCESS;
        }
        CliAction::Run => {}
    }
    let cfg = Config::load(&cli);
    let code = app::run(cli, cfg);
    ExitCode::from((code & 0xff) as u8)
}
