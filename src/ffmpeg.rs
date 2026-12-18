//! Construccion del grafo de filtros de ffmpeg y ejecucion con progreso.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Instant;

use crate::probe::VideoInfo;
use crate::util::fmt_dur;

pub struct Settings {
    pub output: PathBuf,
    pub videos: Vec<VideoInfo>,
    pub width: u32,
    pub height: u32,
    pub fps: f64,
    pub title: String,
    pub description: String,
    pub intro_secs: f64,
    pub crf: u32,
    pub preset: String,
    pub title_file: PathBuf,
    pub desc_file: PathBuf,
    pub filter_file: PathBuf,
    pub font_file: String,
}



/// Ruta lista para usar como valor de filtro: comillas simples y caracteres
/// especiales escapados (probado con ffmpeg en Windows: requiere ambos).
fn quoted(path: &Path) -> String {
    let s = path.to_string_lossy().replace('\\', "/");
    let mut out = String::with_capacity(s.len() + 8);
    for c in s.chars() {
        match c {
            ':' => out.push_str("\\:"),
            '\'' => out.push_str("\\'"),
            ',' => out.push_str("\\,"),
            ';' => out.push_str("\\;"),
            '[' => out.push_str("\\["),
            ']' => out.push_str("\\]"),
            '%' => out.push_str("\\%"),
            _ => out.push(c),
        }
    }
    format!("'{}'", out)
}

fn num(v: f64) -> String {
    let s = format!("{:.3}", v);
    let s = s.trim_end_matches('0').trim_end_matches('.').to_string();
    if s.is_empty() {
        "0".to_string()
    } else {
        s
    }
}

/// Construye el filter_complex completo.
pub fn build_filter(s: &Settings) -> String {
    let (w, h) = (s.width, s.height);
    let fps = num(s.fps);
    let intro = s.intro_secs.max(0.5);
    let mut parts: Vec<String> = Vec::new();

    // ---- Pantalla de inicio: negro + titulo + descripcion ----
    let mut intro_chain = String::from("format=yuv420p,setsar=1");
    let title_size = ((h as f64) / 12.0).round().max(18.0) as u32;
    let desc_size = ((h as f64) / 26.0).round().max(14.0) as u32;
    let has_title = !s.title.trim().is_empty();
    let has_desc = !s.description.trim().is_empty();
    let line_spacing = (title_size as f64 * 0.25).round().max(4.0) as u32;

    let title_y = if has_desc {
        format!("(h*0.42-text_h/2)")
    } else {
        "(h-text_h)/2".to_string()
    };
    if has_title {
        intro_chain.push_str(&format!(
            ",drawtext=fontfile={}:textfile={}:fontcolor=white:fontsize={}:line_spacing={}:x=(w-text_w)/2:y={}",
            quoted(Path::new(&s.font_file)),
            quoted(&s.title_file),
            title_size,
            line_spacing,
            title_y
        ));
    }
    if has_desc {
        intro_chain.push_str(&format!(
            ",drawtext=fontfile={}:textfile={}:fontcolor=0xDDDDDD:fontsize={}:line_spacing={}:x=(w-text_w)/2:y=(h*0.42+text_h/2+{}):alpha=0.92",
            quoted(Path::new(&s.font_file)),
            quoted(&s.desc_file),
            desc_size,
            (desc_size as f64 * 0.3).round().max(3.0) as u32,
            title_size + 24
        ));
    }
    let intro_fade = (intro / 4.0).min(0.7).max(0.15);
    intro_chain.push_str(&format!(
        ",fade=t=out:st={}:d={}",
        num(intro - intro_fade),
        num(intro_fade)
    ));
    parts.push(format!("[0:v]{}[v0]", intro_chain));
    parts.push(format!(
        "anullsrc=r=48000:cl=stereo,atrim=0:{},aformat=sample_fmts=fltp:sample_rates=48000:channel_layouts=stereo,asetpts=N/SR/TB[a0]",
        num(intro)
    ));

    // ---- Cada video: normalizado a la resolucion objetivo, sin deformar ----
    for (i, v) in s.videos.iter().enumerate() {
        let idx = i + 1;
        let d = v.duration;
        let fi = (d * 0.25).min(1.0).max(0.15);
        let fo = (d * 0.25).min(1.0).max(0.15);
        let fo_start = (d - fo).max(0.0);

        let video_chain = format!(
            "[{idx}:v]trim=0:{dur},setpts=PTS-STARTPTS,\
scale={w}:{h}:force_original_aspect_ratio=decrease:flags=lanczos,\
crop=trunc(iw/2)*2:trunc(ih/2)*2,\
pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:color=black,setsar=1,fps={fps},format=yuv420p,\
fade=t=in:st=0:d={fi},fade=t=out:st={fost}:d={fo}[v{idx}]",
            idx = idx,
            dur = num(d),
            w = w,
            h = h,
            fps = fps,
            fi = num(fi),
            fost = num(fo_start),
            fo = num(fo)
        );
        parts.push(video_chain);

        let audio_src = if v.has_audio {
            format!("[{}:a]", idx)
        } else {
            "anullsrc=r=48000:cl=stereo,".to_string()
        };
        let audio_chain = format!(
            "{src}aformat=sample_fmts=fltp:sample_rates=48000:channel_layouts=stereo,\
apad,atrim=0:{dur},asetpts=N/SR/TB,\
afade=t=in:st=0:d={fi},afade=t=out:st={fost}:d={fo}[a{idx}]",
            src = audio_src,
            dur = num(d),
            fi = num(fi),
            fost = num(fo_start),
            fo = num(fo)
        );
        parts.push(audio_chain);
    }

    // ---- Concatenacion ----
    let mut concat_inputs = String::new();
    concat_inputs.push_str("[v0][a0]");
    for i in 1..=s.videos.len() {
        concat_inputs.push_str(&format!("[v{}][a{}]", i, i));
    }
    let n = s.videos.len() + 1;
    parts.push(format!(
        "{}concat=n={}:v=1:a=1[vout][aout]",
        concat_inputs, n
    ));

    parts.join(";\n")
}

/// Argumentos completos para ffmpeg.
pub fn build_args(s: &Settings) -> Vec<String> {
    let mut args: Vec<String> = Vec::new();
    let push = |args: &mut Vec<String>, v: &str| args.push(v.to_string());

    push(&mut args, "-hide_banner");
    push(&mut args, "-nostdin");
    push(&mut args, "-y");
    push(&mut args, "-loglevel");
    push(&mut args, "error");
    push(&mut args, "-nostats");
    push(&mut args, "-progress");
    push(&mut args, "pipe:1");

    // Entrada 0: pantalla negra de inicio
    push(&mut args, "-f");
    push(&mut args, "lavfi");
    push(&mut args, "-i");
    args.push(format!(
        "color=c=black:s={}x{}:r={}:d={}",
        s.width,
        s.height,
        num(s.fps),
        num(s.intro_secs.max(0.5))
    ));

    for v in &s.videos {
        push(&mut args, "-i");
        args.push(v.path.to_string_lossy().to_string());
    }

    // El grafo se pasa por archivo: soporta muchos videos sin topar el limite
    // de longitud de la linea de comandos en Windows.
    push(&mut args, "-filter_complex_script");
    args.push(s.filter_file.to_string_lossy().to_string());

    push(&mut args, "-map");
    push(&mut args, "[vout]");
    push(&mut args, "-map");
    push(&mut args, "[aout]");

    push(&mut args, "-c:v");
    push(&mut args, "libx264");
    push(&mut args, "-preset");
    args.push(s.preset.clone());
    push(&mut args, "-crf");
    args.push(s.crf.to_string());
    push(&mut args, "-pix_fmt");
    push(&mut args, "yuv420p");
    push(&mut args, "-profile:v");
    push(&mut args, "high");
    push(&mut args, "-g");
    args.push((s.fps.round() as u32 * 2).max(48).to_string());

    push(&mut args, "-c:a");
    push(&mut args, "aac");
    push(&mut args, "-b:a");
    push(&mut args, "192k");
    push(&mut args, "-ar");
    push(&mut args, "48000");
    push(&mut args, "-ac");
    push(&mut args, "2");

    push(&mut args, "-movflags");
    push(&mut args, "+faststart");
    push(&mut args, "-max_muxing_queue_size");
    push(&mut args, "2048");

    args.push(s.output.to_string_lossy().to_string());
    args
}

/// Ejecuta ffmpeg mostrando barra de progreso, tiempo transcurrido y ETA.
pub fn run_with_progress(exe: &str, args: &[String], total: f64) -> Result<(), String> {
    let mut child = Command::new(exe)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| format!("No se pudo ejecutar '{}': {}", exe, e))?;

    // stderr en hilo aparte para evitar bloqueo del pipe.
    let stderr = child.stderr.take().expect("stderr");
    let stderr_handle = std::thread::spawn(move || {
        let mut tail: Vec<String> = Vec::new();
        for line in BufReader::new(stderr).lines().map_while(Result::ok) {
            let l = line.trim().to_string();
            if l.is_empty() {
                continue;
            }
            tail.push(l);
            if tail.len() > 40 {
                tail.remove(0);
            }
        }
        tail
    });

    let stdout = child.stdout.take().expect("stdout");
    let start = Instant::now();
    let mut out_time: Option<f64> = None;
    let mut printed = false;
    let mut last_draw = Instant::now() - std::time::Duration::from_millis(200);

    for line in BufReader::new(stdout).lines().map_while(Result::ok) {
        let Some((key, value)) = line.split_once('=') else {
            continue;
        };
        let key = key.trim();
        let value = value.trim();
        let secs = match key {
            "out_time_us" | "out_time_ms" => value.parse::<f64>().ok().map(|v| v / 1_000_000.0),
            "out_time" => parse_hhmmss(value),
            _ => None,
        };
        if let Some(secs) = secs {
            out_time = Some(secs);
            // Limita redibujados a ~10/segundo para no saturar la consola.
            if last_draw.elapsed().as_millis() >= 100 {
                draw_progress(secs, total, start);
                last_draw = Instant::now();
                printed = true;
            }
        }
    }

    if let Some(secs) = out_time {
        draw_progress(secs, total, start);
        printed = true;
    }
    let status = child.wait().map_err(|e| format!("ffmpeg: {}", e))?;
    let tail = stderr_handle.join().unwrap_or_default();
    if printed {
        print!("\r{}\r", " ".repeat(96));
        let _ = std::io::stdout().flush();
    }

    if !status.success() {
        let detail = if tail.is_empty() {
            "sin detalles".to_string()
        } else {
            tail.join("\n")
        };
        return Err(format!(
            "ffmpeg termino con codigo {}. Detalle:\n{}",
            status.code().unwrap_or(-1),
            detail
        ));
    }
    Ok(())
}

fn parse_hhmmss(v: &str) -> Option<f64> {
    let parts: Vec<&str> = v.split(':').collect();
    if parts.len() != 3 {
        return None;
    }
    let h: f64 = parts[0].parse().ok()?;
    let m: f64 = parts[1].parse().ok()?;
    let s: f64 = parts[2].parse().ok()?;
    Some(h * 3600.0 + m * 60.0 + s)
}

fn draw_progress(out_time: f64, total: f64, start: Instant) {
    let total = if total > 0.0 { total } else { 1.0 };
    let pct = (out_time / total).clamp(0.0, 1.0);
    let elapsed = start.elapsed().as_secs_f64();
    let speed = if elapsed > 0.3 { out_time / elapsed } else { 0.0 };
    let eta = if speed > 0.01 {
        ((total - out_time) / speed).max(0.0)
    } else {
        f64::NAN
    };

    const WIDTH: usize = 28;
    let filled = ((pct * WIDTH as f64).round() as usize).min(WIDTH);
    let mut bar = String::with_capacity(WIDTH);
    for i in 0..WIDTH {
        if i < filled {
            bar.push('=');
        } else if i == filled && filled < WIDTH {
            bar.push('>');
        } else {
            bar.push(' ');
        }
    }
    let eta_txt = if eta.is_finite() { fmt_dur(eta) } else { "--:--:--".to_string() };
    let speed_txt = if speed > 0.0 { format!("{:.2}x", speed) } else { " -- ".to_string() };
    print!(
        "\r  [{}] {:5.1}%  {} / {}  restante ~{}  {}   ",
        bar,
        pct * 100.0,
        fmt_dur(elapsed),
        fmt_dur(total),
        eta_txt,
        speed_txt
    );
    let _ = std::io::stdout().flush();
}

/// Busca una fuente ttf usable en el sistema.
pub fn find_font() -> Option<String> {
    let candidates = [
        "C:/Windows/Fonts/segoeui.ttf",
        "C:/Windows/Fonts/arial.ttf",
        "C:/Windows/Fonts/calibri.ttf",
        "C:/Windows/Fonts/verdana.ttf",
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/System/Library/Fonts/Supplemental/Arial.ttf",
    ];
    candidates
        .iter()
        .find(|p| Path::new(p).exists())
        .map(|p| p.to_string())
}
