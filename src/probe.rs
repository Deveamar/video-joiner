//! Sondeo de videos usando `ffmpeg -i` (no requiere ffprobe).

use std::path::{Path, PathBuf};
use std::process::Command;

#[derive(Clone, Debug)]
pub struct VideoInfo {
    pub path: PathBuf,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub duration: f64,
    pub has_audio: bool,
}

impl VideoInfo {
    pub fn label(&self) -> String {
        format!("{}x{}", self.width, self.height)
    }
}

/// Extensiones consideradas "video".
pub const VIDEO_EXTS: &[&str] = &[
    "mp4", "m4v", "mov", "mkv", "webm", "avi", "wmv", "flv", "ts", "m2ts", "mpg", "mpeg", "ogv",
    "3gp", "vob", "asf",
];

pub fn is_video_file(path: &Path) -> bool {
    match path.extension().and_then(|e| e.to_str()) {
        Some(ext) => VIDEO_EXTS.contains(&ext.to_ascii_lowercase().as_str()),
        None => false,
    }
}

/// Ejecuta `ffmpeg -i archivo` y parsea la salida (ffmpeg sale con codigo 1).
pub fn probe(exe: &str, path: &Path) -> Result<VideoInfo, String> {
    let out = Command::new(exe)
        .arg("-hide_banner")
        .arg("-nostdin")
        .arg("-i")
        .arg(path)
        .output()
        .map_err(|e| format!("No se pudo ejecutar '{}': {}", exe, e))?;

    let text = String::from_utf8_lossy(&out.stderr).to_string();
    parse_probe_output(&text, path)
}

pub fn parse_probe_output(text: &str, path: &Path) -> Result<VideoInfo, String> {
    let mut duration: Option<f64> = None;
    let mut meta_duration: Option<f64> = None;
    let mut width = 0u32;
    let mut height = 0u32;
    let mut fps = 0.0f64;
    let mut has_audio = false;
    let mut has_video = false;

    for line in text.lines() {
        if duration.is_none() {
            if let Some(idx) = line.find("Duration:") {
                let rest = &line[idx + "Duration:".len()..];
                let token = rest.split(',').next().unwrap_or("").trim();
                if token != "N/A" {
                    duration = parse_ffmpeg_time(token);
                }
            }
        }
        // Metadatos por stream: "DURATION : 00:01:30,353000000"
        if meta_duration.is_none() {
            let t = line.trim();
            if t.starts_with("DURATION") {
                if let Some(idx) = t.find(':') {
                    let token = t[idx + 1..].trim().replace(',', ".");
                    meta_duration = parse_ffmpeg_time(&token);
                }
            }
        }

        if !has_video && line.contains(": Video:") {
            has_video = true;
            let tokens: Vec<&str> = line
                .split(|c: char| c == ',' || c == ' ' || c == '[' || c == '(' || c == ')')
                .filter(|t| !t.is_empty())
                .collect();
            for t in &tokens {
                if let Some((w, h)) = parse_resolution(t) {
                    width = w;
                    height = h;
                    break;
                }
            }
            for part in line.split(',') {
                let p = part.trim();
                if let Some(v) = p.strip_suffix(" fps") {
                    if let Ok(f) = v.trim().parse::<f64>() {
                        if f > 0.0 {
                            fps = f;
                        }
                    }
                }
            }
        }

        if !has_audio && line.contains(": Audio:") {
            has_audio = true;
        }
    }

    if !has_video {
        return Err(format!(
            "'{}' no contiene pista de video valida",
            path.display()
        ));
    }
    let duration = duration
        .or(meta_duration)
        .filter(|d| d.is_finite() && *d > 0.0)
        .ok_or_else(|| format!("No se pudo obtener la duracion de '{}'", path.display()))?;

    if width == 0 || height == 0 {
        return Err(format!(
            "No se pudo obtener la resolucion de '{}'",
            path.display()
        ));
    }
    if fps <= 0.0 || fps > 240.0 {
        fps = 30.0;
    }

    Ok(VideoInfo {
        path: path.to_path_buf(),
        width,
        height,
        fps,
        duration,
        has_audio,
    })
}

/// "1920x1080" -> (1920, 1080)
fn parse_resolution(token: &str) -> Option<(u32, u32)> {
    let (a, b) = token.split_once('x')?;
    if a.starts_with('0') || !a.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    if !b.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let w: u32 = a.parse().ok()?;
    let h: u32 = b.parse().ok()?;
    if (32..=16384).contains(&w) && (32..=16384).contains(&h) {
        Some((w, h))
    } else {
        None
    }
}

/// "00:01:30.35" -> segundos
fn parse_ffmpeg_time(token: &str) -> Option<f64> {
    let token = token.trim();
    if token.is_empty() {
        return None;
    }
    let parts: Vec<&str> = token.split(':').collect();
    if parts.len() != 3 {
        return None;
    }
    let h: f64 = parts[0].trim().parse().ok()?;
    let m: f64 = parts[1].trim().parse().ok()?;
    let s: f64 = parts[2].trim().parse().ok()?;
    let total = h * 3600.0 + m * 60.0 + s;
    if total.is_finite() && total > 0.0 {
        Some(total)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"Input #0, mov,mp4,m4a,3gp,3g2,mj2, from 'x.mp4':
  Metadata:
    major_brand     : isom
  Duration: 00:00:22.03, start: 0.000000, bitrate: 3725 kb/s
    Stream #0:0(und): Video: h264 (High) (avc1 / 0x31637661), yuv420p, 1920x1080 [SAR 1:1 DAR 16:9], 3588 kb/s, 30 fps, 30 tbr, 30k tbn, 60 tbc (default)
    Stream #0:1(und): Audio: aac (LC) (mp4a / 0x6134706D), 44100 Hz, stereo, fltp, 128 kb/s (default)
"#;

    #[test]
    fn parses_mp4() {
        let info = parse_probe_output(SAMPLE, Path::new("x.mp4")).unwrap();
        assert_eq!(info.width, 1920);
        assert_eq!(info.height, 1080);
        assert!((info.fps - 30.0).abs() < 0.001);
        assert!(info.has_audio);
        assert!((info.duration - 22.03).abs() < 0.01);
    }

    #[test]
    fn parses_webm_with_metadata_duration() {
        let sample = r#"  Duration: 00:01:30.35, start: -0.007000, bitrate: 1308 kb/s
    Stream #0:0: Video: av1 (Main), yuv420p(tv, bt709), 1920x1080, SAR 1:1 DAR 16:9, 23.98 fps, 23.98 tbr, 1k tbn, 1k tbc (default)
      DURATION        : 00:01:30,353000000
    Stream #0:1(eng): Audio: opus, 48000 Hz, stereo, fltp (default)
"#;
        let info = parse_probe_output(sample, Path::new("x.webm")).unwrap();
        assert_eq!(info.width, 1920);
        assert!((info.fps - 23.98).abs() < 0.001);
        assert!(info.has_audio);
    }

    #[test]
    fn rejects_no_video() {
        let sample = "  Duration: 00:00:10.00, start: 0.0, bitrate: 100 kb/s\n    Stream #0:0: Audio: aac, 44100 Hz, stereo, fltp\n";
        assert!(parse_probe_output(sample, Path::new("x.m4a")).is_err());
    }
}
