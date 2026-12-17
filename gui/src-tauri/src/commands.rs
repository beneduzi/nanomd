// NanoMD - File commands module
// All IPC commands exposed to the frontend

use std::env;
use std::fs;
use std::path::PathBuf;

/// Collects existing CLI paths using nanomd's nano-compatible CLI parser,
/// falling back to scanning raw arguments for existing paths.
fn collect_cli_args(args: &[String]) -> Vec<String> {
    if let Ok(cli) = nanomd::options::parse_cli(args) {
        let mut files = Vec::new();
        for file in cli.files {
            let path = PathBuf::from(&file.path);
            if path.exists() {
                let resolved = fs::canonicalize(&path).unwrap_or_else(|_| path.clone());
                files.push(resolved.to_string_lossy().to_string());
            }
        }
        if !files.is_empty() {
            return files;
        }
    }

    let mut files = Vec::new();
    for arg in args {
        if !arg.starts_with('-') {
            let path = PathBuf::from(arg);
            if path.exists() {
                if let Ok(abs_path) = fs::canonicalize(&path) {
                    files.push(abs_path.to_string_lossy().to_string());
                } else {
                    files.push(path.to_string_lossy().to_string());
                }
            }
        }
    }
    files
}

/// Returns the first file path passed as CLI argument (if any).
#[tauri::command]
pub fn get_cli_file() -> Option<String> {
    let args: Vec<String> = env::args().skip(1).collect();
    collect_cli_args(&args).into_iter().next()
}

/// Reads the full content of a file at `path` and returns it as UTF-8 text.
#[tauri::command]
pub fn read_file_content(path: String) -> Result<String, String> {
    fs::read_to_string(&path).map_err(|e| format!("Erro ao ler '{}': {}", path, e))
}

/// Saves `content` to the file at `path`, creating it if necessary.
#[tauri::command]
pub fn save_file_content(path: String, content: String) -> Result<(), String> {
    fs::write(&path, content).map_err(|e| format!("Erro ao salvar '{}': {}", path, e))
}

/// Returns the canonicalized absolute path and basename for display purposes.
#[tauri::command]
pub fn file_info(path: String) -> Result<(String, String), String> {
    let p = PathBuf::from(&path);
    let canonical = p.canonicalize().map_err(|e| e.to_string())?;
    let basename = canonical
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    let full = canonical.to_string_lossy().to_string();
    Ok((full, basename))
}

/// Returns all CLI arguments passed (except switches).
#[tauri::command]
pub fn get_cli_args() -> Vec<String> {
    let args: Vec<String> = env::args().skip(1).collect();
    collect_cli_args(&args)
}

/// Lists all .md/.markdown files in a directory.
#[tauri::command]
pub fn list_directory_md_files(path: String) -> Result<Vec<(String, String)>, String> {
    let dir = PathBuf::from(&path);
    if !dir.is_dir() {
        return Err("Não é um diretório".to_string());
    }

    let mut files = Vec::new();
    if let Ok(entries) = fs::read_dir(dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_file() {
                if let Some(ext) = path.extension() {
                    let ext_str = ext.to_string_lossy().to_lowercase();
                    if ext_str == "md" || ext_str == "markdown" {
                        let full_path = path.to_string_lossy().to_string();
                        let file_name = path.file_name().unwrap_or_default().to_string_lossy().to_string();
                        files.push((full_path, file_name));
                    }
                }
            }
        }
    }

    files.sort_by(|a, b| a.1.cmp(&b.1));
    Ok(files)
}

// ── Tests ──────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_read_file_content_not_found() {
        let result = read_file_content("/tmp/__nanomd_nonexistent_xyz.md".to_string());
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("Erro ao ler"));
    }

    #[test]
    fn test_save_and_read_file_content() {
        let path = "/tmp/nanomd_test_phase2.md".to_string();
        let content = "# Fase 2 Test\n\nConteúdo UTF-8: áéíóú ñ 中文 🦀".to_string();

        let save_result = save_file_content(path.clone(), content.clone());
        assert!(save_result.is_ok(), "Deve salvar sem erros: {:?}", save_result);

        let read_result = read_file_content(path.clone());
        assert!(read_result.is_ok(), "Deve ler sem erros: {:?}", read_result);
        assert_eq!(read_result.unwrap(), content);

        let _ = fs::remove_file(&path);
    }

    #[test]
    fn test_save_creates_new_file() {
        let path = "/tmp/nanomd_new_file_test.md".to_string();
        let _ = fs::remove_file(&path);

        let result = save_file_content(path.clone(), "Novo arquivo".to_string());
        assert!(result.is_ok());
        assert!(PathBuf::from(&path).exists());

        let _ = fs::remove_file(&path);
    }

    #[test]
    fn test_file_info_existing() {
        let result = file_info("/tmp".to_string());
        assert!(result.is_ok());
        let (full, _basename) = result.unwrap();
        assert!(full.starts_with('/'));
    }

    #[test]
    fn test_file_info_nonexistent() {
        let result = file_info("/tmp/__nanomd_no_such_dir__".to_string());
        assert!(result.is_err());
    }

    #[test]
    fn test_collect_cli_args_uses_core_parser() {
        let args = vec!["/tmp".to_string()];
        let files = collect_cli_args(&args);
        assert_eq!(files, vec!["/tmp".to_string()]);
    }

    #[test]
    fn test_collect_cli_args_skips_missing_and_flags() {
        let args = vec!["--unknown-flag".to_string(), "/tmp/__nanomd_missing__.md".to_string()];
        assert!(collect_cli_args(&args).is_empty());
    }
}
