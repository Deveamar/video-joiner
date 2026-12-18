//! video-joiner: une varios videos en uno solo, con pantalla de titulo y
//! fundidos a negro entre secciones, mostrando progreso y tiempo restante.

mod ffmpeg;
mod ffmpeg_bin;
mod probe;
mod util;

use std::collections::HashMap;
use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use ffmpeg::Settings;
use probe::VideoInfo;
use util::{fmt_dur, human_size, natural_cmp, parse_hms, wrap_text};

fn main() {
    if let Err(e) = run() {
        println!("\n[ERROR] {}", e);
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    banner();
    let ffmpeg_exe = ffmpeg_path()?;
    check_ffmpeg(&ffmpeg_exe)?;

    // ---------- 1. Carpeta origen ----------
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let source_dir = loop {
        let input = ask("Carpeta origen de los videos", &cwd.to_string_lossy());
        let p = normalize_path(&input);
        if p.is_dir() {
            break p;
        }
        println!("  ! La carpeta no existe: {}", p.display());
    };

    // ---------- 2. Escaneo ----------
    let mut files: Vec<PathBuf> = fs::read_dir(&source_dir)
        .map_err(|e| format!("No se pudo leer '{}': {}", source_dir.display(), e))?
        .filter_map(|e| e.ok())
        .map(|e| e.path())
        .filter(|p| p.is_file() && probe::is_video_file(p))
        .collect();

    if files.is_empty() {
        return Err(format!(
            "No se encontraron videos en '{}'",
            source_dir.display()
        ));
    }
    files.sort_by(|a, b| {
        natural_cmp(
            &a.file_name().unwrap_or_default().to_string_lossy(),
            &b.file_name().unwrap_or_default().to_string_lossy(),
        )
    });

    println!("\nAnalizando {} archivo(s)...", files.len());
    let mut videos: Vec<VideoInfo> = Vec::new();
    for (i, f) in files.iter().enumerate() {
        print!("\r  [{}/{}] {}", i + 1, files.len(), truncate(&f.to_string_lossy(), 60));
        let _ = io::stdout().flush();
        match probe::probe(&ffmpeg_exe, f) {
            Ok(info) => videos.push(info),
            Err(e) => {
                print!("\r{}\r", " ".repeat(78));
                println!("  ! Omitido: {}", e);
            }
        }
    }
    print!("\r{}\r", " ".repeat(78));
    if videos.is_empty() {
        return Err("Ningun archivo pudo analizarse como video".to_string());
    }

    let total_videos: f64 = videos.iter().map(|v| v.duration).sum();
    println!("\nVideos detectados (en este orden se uniran):\n");
    println!(
        "  {:>3}  {:<44} {:>11} {:>7} {:>9} {:>6}",
        "#", "Archivo", "Resolucion", "FPS", "Duracion", "Audio"
    );
    println!("  {}", "-".repeat(86));
    for (i, v) in videos.iter().enumerate() {
        println!(
            "  {:>3}  {:<44} {:>11} {:>7.2} {:>9} {:>6}",
            i + 1,
            truncate(&v.path.file_name().unwrap_or_default().to_string_lossy(), 44),
            v.label(),
            v.fps,
            fmt_dur(v.duration),
            if v.has_audio { "si" } else { "no" }
        );
    }
    println!("  {}", "-".repeat(86));
    println!(
        "  Total videos: {}   Duracion videos: {}",
        videos.len(),
        fmt_dur(total_videos)
    );

    // ---------- 3. Datos de salida ----------
    let out_name = loop {
        let mut name = ask("Nombre del archivo final", "video_final.mp4");
        if !name.to_ascii_lowercase().ends_with(".mp4") {
            name.push_str(".mp4");
        }
        if name.contains(['/', '\\', ':', '*', '?', '"', '<', '>', '|']) {
            println!("  ! El nombre no puede contener / \\ : * ? \" < > |");
            continue;
        }
        break name;
    };

    println!();
    let title = ask("Titulo (pantalla negra de inicio)", "");
    let description_raw = ask("Descripcion (opcional, Enter para omitir)", "");
    let description = description_raw.replace("\\n", "\n");

    let intro_secs = loop {
        let raw = ask("Duracion de la pantalla de inicio (HH:MM:SS)", "00:00:05");
        match parse_hms(&raw) {
            Some(v) if v >= 0.5 && v <= 3600.0 => break v,
            _ => println!("  ! Formato invalido. Ejemplo: 00:00:05"),
        }
    };

    let dest_dir = loop {
        let raw = ask("Carpeta destino", &source_dir.to_string_lossy());
        let p = normalize_path(&raw);
        if p.as_os_str().is_empty() {
            break source_dir.clone();
        }
        if p.is_dir() {
            break p;
        }
        match fs::create_dir_all(&p) {
            Ok(_) => {
                println!("  + Carpeta creada: {}", p.display());
                break p;
            }
            Err(e) => println!("  ! No se pudo crear '{}': {}", p.display(), e),
        }
    };

    let default_res = choose_resolution(&videos);
    let (width, height) = loop {
        let res_hint = format!("{}x{}", default_res.0, default_res.1);
        let raw = ask(
            "Resolucion de salida (auto = respeta la mayor del grupo)",
            &res_hint,
        );
        let r = raw.trim().to_ascii_lowercase();
        if r.is_empty() || r == "auto" {
            break default_res;
        }
        if let Some((w, h)) = parse_res(&r) {
            break (w, h);
        }
        println!("  ! Formato invalido. Ejemplo: 1920x1080");
    };

    let crf = loop {
        let raw = ask("Calidad (CRF 0-51, menor = mejor calidad)", "18");
        match raw.trim().parse::<u32>() {
            Ok(v) if v <= 51 => break v,
            _ => println!("  ! Valor invalido (0-51)"),
        }
    };

    let preset = loop {
        let raw = ask(
            "Velocidad de codificacion (ultrafast..veryslow; mas lento = mejor compresion)",
            "medium",
        );
        let p = raw.trim().to_ascii_lowercase();
        const PRESETS: [&str; 9] = [
            "ultrafast", "superfast", "veryfast", "faster", "fast", "medium", "slow", "slower",
            "veryslow",
        ];
        if PRESETS.contains(&p.as_str()) {
            break p;
        }
        println!("  ! Preset invalido");
    };

    let volume_count = loop {
        let raw = ask("Cantidad de volumenes (0 = un solo video)", "0");
        match raw.trim().parse::<usize>() {
            Ok(0) | Ok(1) => break 0usize,
            Ok(v) if v <= videos.len() => break v,
            Ok(_) => println!("  ! No puede superar la cantidad de videos ({})", videos.len()),
            Err(_) => println!("  ! Valor invalido (0 = un solo video)"),
        }
    };

    // ---------- 4. Resumen y confirmacion ----------
    let volumes = split_volumes(&dest_dir, &out_name, &videos, volume_count);
    for (output, _) in &volumes {
        if output.exists() {
            println!("\n  ! Ya existe: {}", output.display());
            if !confirm("Sobrescribir", false) {
                return Err("Cancelado por el usuario".to_string());
            }
        }
        for v in &videos {
            if v.path.as_path() == output.as_path() {
                return Err("El archivo de salida no puede ser uno de los videos de entrada".to_string());
            }
        }
    }

    let fps = choose_fps(&videos);
    let total = intro_secs + total_videos;
    println!("\n{}", "=".repeat(70));
    println!("  RESUMEN");
    println!("{}", "=".repeat(70));
    println!("  Videos          : {}", videos.len());
    if volume_count == 0 {
        println!("  Salida          : {}", volumes[0].0.display());
    } else {
        println!("  Volumenes       : {}", volumes.len());
        for (i, (output, vids)) in volumes.iter().enumerate() {
            let dur: f64 = vids.iter().map(|v| v.duration).sum();
            println!(
                "    Vol{} -> {} ({} videos, {})",
                i + 1,
                output.display(),
                vids.len(),
                fmt_dur(intro_secs + dur)
            );
        }
    }
    println!("  Resolucion      : {}x{} @ {:.2} fps", width, height, fps);
    println!("  Titulo          : {}", if title.is_empty() { "(sin titulo)" } else { title.as_str() });
    println!(
        "  Descripcion     : {}",
        if description.is_empty() { "(sin descripcion)" } else { description.as_str() }
    );
    println!("  Pantalla inicio : {}", fmt_dur(intro_secs));
    println!(
        "  Duracion final  : {}",
        if volume_count == 0 {
            fmt_dur(total)
        } else {
            format!("{} por volumen (aprox.)", fmt_dur(total / volumes.len() as f64))
        }
    );
    println!("  Calidad         : CRF {} / preset {}", crf, preset);
    println!("{}", "=".repeat(70));

    if !confirm("Iniciar el proceso", true) {
        return Err("Cancelado por el usuario".to_string());
    }

    // ---------- 5. Archivos de texto temporales para drawtext ----------
    let tmp_dir = std::env::temp_dir().join(format!("video_joiner_{}", std::process::id()));
    fs::create_dir_all(&tmp_dir).map_err(|e| format!("No se pudo crear temporales: {}", e))?;
    let title_file = tmp_dir.join("title.txt");
    let desc_file = tmp_dir.join("desc.txt");

    let title_chars = ((width as f64) / (height as f64) * 24.0).round().max(20.0) as usize;
    let desc_chars = ((width as f64) / (height as f64) * 52.0).round().max(30.0) as usize;
    fs::write(&title_file, wrap_text(&title, title_chars)).map_err(|e| e.to_string())?;
    fs::write(&desc_file, wrap_text(&description, desc_chars)).map_err(|e| e.to_string())?;

    let font = ffmpeg::find_font()
        .ok_or_else(|| "No se encontro una fuente TTF en el sistema para el titulo".to_string())?;

    let mut results: Vec<(PathBuf, f64, u64, f64)> = Vec::new();
    let total_volumes = volumes.len();
    let mut overall_result: Result<(), String> = Ok(());

    for (vi, (output, vids)) in volumes.into_iter().enumerate() {
        let vol_duration: f64 = vids.iter().map(|v| v.duration).sum();
        let vol_total = intro_secs + vol_duration;
        if total_volumes > 1 {
            println!(
                "\n[Volumen {}/{}] {} videos -> {}",
                vi + 1,
                total_volumes,
                vids.len(),
                output.file_name().unwrap_or_default().to_string_lossy()
            );
        }
        let vol_title = if total_volumes > 1 {
            if title.trim().is_empty() {
                format!("(Vol.{})", vi + 1)
            } else {
                format!("{} (Vol.{})", title, vi + 1)
            }
        } else {
            title.clone()
        };
        let vol_title_file = if total_volumes > 1 {
            let f = tmp_dir.join(format!("title_{}.txt", vi + 1));
            fs::write(&f, wrap_text(&vol_title, title_chars)).map_err(|e| e.to_string())?;
            f
        } else {
            title_file.clone()
        };
        let settings = Settings {
            output: output.clone(),
            videos: vids,
            width,
            height,
            fps,
            title: vol_title,
            description: description.clone(),
            intro_secs,
            crf,
            preset: preset.clone(),
            title_file: vol_title_file,
            desc_file: desc_file.clone(),
            filter_file: tmp_dir.join(format!("filters_{}.txt", vi + 1)),
            font_file: font.clone(),
        };

        if let Err(e) = fs::write(&settings.filter_file, ffmpeg::build_filter(&settings))
            .map_err(|e| format!("No se pudo escribir el grafo de filtros: {}", e))
        {
            overall_result = Err(e);
            break;
        }
        let args = ffmpeg::build_args(&settings);

        println!("Procesando (se re-codifica una sola vez, sin perdidas de escalado)...\n");
        let started = Instant::now();
        let result = ffmpeg::run_with_progress(&ffmpeg_exe, &args, vol_total);
        if let Err(e) = result {
            overall_result = Err(e);
            break;
        }
        let elapsed = started.elapsed().as_secs_f64();
        let size = fs::metadata(&output).map(|m| m.len()).unwrap_or(0);
        results.push((output, vol_total, size, elapsed));
    }
    let _ = fs::remove_dir_all(&tmp_dir);
    overall_result?;

    println!("\n{}", "=".repeat(70));
    println!("  LISTO");
    println!("{}", "=".repeat(70));
    for (output, dur, size, elapsed) in &results {
        println!("  Archivo    : {}", output.display());
        println!("  Tamano     : {}", human_size(*size));
        println!("  Duracion   : {}", fmt_dur(*dur));
        println!("  Tiempo real: {}", fmt_dur(*elapsed));
        if *elapsed > 0.0 {
            println!("  Velocidad  : {:.2}x", dur / elapsed);
        }
        if results.len() > 1 {
            println!("  {}", "-".repeat(50));
        }
    }
    println!("{}", "=".repeat(70));

    Ok(())
}

/// Divide la lista de videos en volumenes equitativos y genera sus rutas de salida.
/// `volumes == 0` devuelve un unico archivo con el nombre original.
fn split_volumes(
    dest_dir: &Path,
    out_name: &str,
    videos: &[VideoInfo],
    volumes: usize,
) -> Vec<(PathBuf, Vec<VideoInfo>)> {
    if volumes <= 1 {
        return vec![(dest_dir.join(out_name), videos.to_vec())];
    }
    let p = Path::new(out_name);
    let stem = p
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| out_name.to_string());
    let ext = p
        .extension()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or_else(|| "mp4".to_string());

    let n = videos.len();
    let base = n / volumes;
    let rem = n % volumes;
    let mut out = Vec::with_capacity(volumes);
    let mut start = 0usize;
    for i in 0..volumes {
        let count = base + if i < rem { 1 } else { 0 };
        let end = (start + count).min(n);
        let name = format!("{}_vol{}.{}", stem, i + 1, ext);
        out.push((dest_dir.join(name), videos[start..end].to_vec()));
        start = end;
    }
    out
}

// ------------------------- UI -------------------------

fn banner() {
    println!("{}", "=".repeat(70));
    println!("  VIDEO JOINER  -  union de videos con fundidos y pantalla de titulo");
    println!("{}", "=".repeat(70));
}

fn ask(label: &str, default: &str) -> String {
    let d = default.trim();
    if d.is_empty() {
        print!("{}: ", label);
    } else {
        print!("{} [{}]: ", label, d);
    }
    let _ = io::stdout().flush();
    let mut line = String::new();
    if io::stdin().read_line(&mut line).is_err() {
        return default.to_string();
    }
    let v = line.trim().trim_matches('"').trim().to_string();
    if v.is_empty() {
        default.to_string()
    } else {
        v
    }
}

fn confirm(label: &str, default_yes: bool) -> bool {
    let def = if default_yes { "S/n" } else { "s/N" };
    print!("{}? [{}]: ", label, def);
    let _ = io::stdout().flush();
    let mut line = String::new();
    if io::stdin().read_line(&mut line).is_err() {
        return default_yes;
    }
    match line.trim().to_ascii_lowercase().as_str() {
        "" => default_yes,
        "s" | "si" | "sí" | "y" | "yes" => true,
        _ => false,
    }
}

fn normalize_path(input: &str) -> PathBuf {
    let s = input.trim().trim_matches('"').trim();
    if s.is_empty() {
        return PathBuf::from(".");
    }
    PathBuf::from(s)
}

fn truncate(s: &str, max: usize) -> String {
    let chars: Vec<char> = s.chars().collect();
    if chars.len() <= max {
        s.to_string()
    } else {
        let mut out: String = chars[..max.saturating_sub(3)].iter().collect();
        out.push_str("...");
        out
    }
}

fn parse_res(s: &str) -> Option<(u32, u32)> {
    let (w, h) = s.split_once(['x', 'X'])?;
    let w: u32 = w.trim().parse().ok()?;
    let h: u32 = h.trim().parse().ok()?;
    if w >= 64 && h >= 64 && w <= 7680 && h <= 7680 {
        Some((w & !1, h & !1))
    } else {
        None
    }
}

/// Resolucion mas frecuente (ponderada por duracion); empate -> mayor area.
fn choose_resolution(videos: &[VideoInfo]) -> (u32, u32) {
    let mut weights: HashMap<(u32, u32), f64> = HashMap::new();
    let mut counts: HashMap<(u32, u32), usize> = HashMap::new();
    for v in videos {
        *weights.entry((v.width, v.height)).or_insert(0.0) += v.duration;
        *counts.entry((v.width, v.height)).or_insert(0) += 1;
    }
    let mut best = (1920, 1080);
    let mut best_key = (0.0f64, 0usize, 0u64);
    for (res, w) in &weights {
        let key = (*w, counts[res], (res.0 as u64) * (res.1 as u64));
        if key > best_key {
            best_key = key;
            best = *res;
        }
    }
    (best.0 & !1, best.1 & !1)
}

/// FPS objetivo: el mayor del grupo, acotado a 60.
fn choose_fps(videos: &[VideoInfo]) -> f64 {
    let max = videos
        .iter()
        .map(|v| v.fps)
        .fold(0.0f64, |a, b| if b > a { b } else { a });
    let capped = max.min(60.0).max(15.0);
    (capped * 100.0).round() / 100.0
}

// ------------------------- ffmpeg -------------------------

fn ffmpeg_path() -> Result<String, String> {
    ffmpeg_bin::resolve().map(|p| p.to_string_lossy().to_string())
}

fn check_ffmpeg(exe: &str) -> Result<(), String> {
    match Command::new(exe).arg("-version").output() {
        Ok(out) if out.status.success() => Ok(()),
        _ => Err(format!(
            "No se encontro ffmpeg ('{}'). Instalalo o define la variable FFMPEG_PATH apuntando a ffmpeg.exe",
            exe
        )),
    }
}


