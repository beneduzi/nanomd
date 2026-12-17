use std::io::Write;
use std::process::ExitCode;

use nanomd::app;
use nanomd::config::Config;
use nanomd::options::{self, CliAction};

fn main() -> ExitCode {
    unsafe { libc::setlocale(libc::LC_ALL, b"\0".as_ptr() as *const libc::c_char); }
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
        CliAction::Run | CliAction::ListSyntaxes => {}
    }
    let cfg = Config::load(&cli);
    if cli.action == CliAction::ListSyntaxes {
        if !cli.ignorercfiles && !cfg.syntaxes.is_empty() {
            print!("Available syntaxes:\n");
            let mut width = 0usize;
            for syntax in cfg.syntaxes.iter().rev() {
                if width > 45 {
                    println!();
                    width = 0;
                }
                print!(" {}", syntax.name);
                width += unicode_width::UnicodeWidthStr::width(syntax.name.as_str());
            }
            println!();
        }
        return ExitCode::SUCCESS;
    }
    let code = app::run(cli, cfg);
    ExitCode::from((code & 0xff) as u8)
}
