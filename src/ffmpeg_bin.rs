//! ffmpeg incrustado en el ejecutable: se extrae una sola vez a disco y se reusa.

use std::fs;
use std::path::PathBuf;

/// ffmpeg.exe compilado estatico (sin DLLs) incluido en el binario.
static FFMPEG_BYTES: &[u8] = include_bytes!("../assets/ffmpeg.exe");

const FILE_NAME: &str = "ffmpeg.exe";

/// Devuelve la ruta a un ffmpeg utilizable.
/// Prioridad: FFMPEG_PATH (override) -> copia extraida del binario incrustado.
pub fn resolve() -> Result<PathBuf, String> {
    if let Ok(custom) = std::env::var("FFMPEG_PATH") {
        if !custom.trim().is_empty() {
            return Ok(PathBuf::from(custom));
        }
    }
    extract()
}

fn extract() -> Result<PathBuf, String> {
    let mut last_err = String::new();
    for dir in candidate_dirs() {
        let path = dir.join(FILE_NAME);
        if is_up_to_date(&path) {
            return Ok(path);
        }
        if let Err(e) = fs::create_dir_all(&dir) {
            last_err = format!("{}: {}", dir.display(), e);
            continue;
        }
        let tmp = dir.join("ffmpeg.exe.tmp");
        if let Err(e) = fs::write(&tmp, FFMPEG_BYTES) {
            last_err = format!("{}: {}", tmp.display(), e);
            continue;
        }
        let _ = fs::remove_file(&path);
        if let Err(e) = fs::rename(&tmp, &path) {
            let _ = fs::remove_file(&tmp);
            last_err = format!("{}: {}", path.display(), e);
            continue;
        }
        if is_up_to_date(&path) {
            return Ok(path);
        }
    }
    Err(format!(
        "No se pudo extraer ffmpeg del ejecutable ({})",
        if last_err.is_empty() {
            "sin detalle".to_string()
        } else {
            last_err
        }
    ))
}

fn is_up_to_date(path: &std::path::Path) -> bool {
    match fs::metadata(path) {
        Ok(m) => m.is_file() && m.len() == FFMPEG_BYTES.len() as u64,
        Err(_) => false,
    }
}

fn candidate_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(local) = std::env::var("LOCALAPPDATA") {
        dirs.push(PathBuf::from(local).join("video-joiner").join("bin"));
    }
    dirs.push(std::env::temp_dir().join("video-joiner").join("bin"));
    dirs
}

