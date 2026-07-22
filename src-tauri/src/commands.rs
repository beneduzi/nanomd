// Markdowsando - File commands module
// All IPC commands exposed to the frontend

use std::env;
use std::fs;
use std::path::PathBuf;

/// Returns the file path passed as CLI argument (if any).
#[tauri::command]
pub fn get_cli_file() -> Option<String> {
    let args: Vec<String> = env::args().collect();
    if args.len() > 1 {
        let arg_path = &args[1];
        if !arg_path.starts_with('-') {
            let path = PathBuf::from(arg_path);
            if path.exists() {
                return Some(path.to_string_lossy().to_string());
            }
        }
    }
    None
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

// ── Tests ──────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_read_file_content_not_found() {
        let result = read_file_content("/tmp/__markdowsando_nonexistent_xyz.md".to_string());
        assert!(result.is_err());
        assert!(result.unwrap_err().contains("Erro ao ler"));
    }

    #[test]
    fn test_save_and_read_file_content() {
        let path = "/tmp/markdowsando_test_phase2.md".to_string();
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
        let path = "/tmp/markdowsando_new_file_test.md".to_string();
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
        let result = file_info("/tmp/__markdowsando_no_such_dir__".to_string());
        assert!(result.is_err());
    }
}
