//! Utilidades: formato de tiempo, parseo, orden natural y ajuste de texto.

use std::cmp::Ordering;

/// Segundos -> "HH:MM:SS"
pub fn fmt_dur(secs: f64) -> String {
    if !secs.is_finite() || secs < 0.0 {
        return "--:--:--".to_string();
    }
    let total = secs.round() as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    format!("{:02}:{:02}:{:02}", h, m, s)
}

/// "HH:MM:SS" / "MM:SS" / "SS" / "1:02:03.5" -> segundos
pub fn parse_hms(input: &str) -> Option<f64> {
    let s = input.trim().replace(',', ".");
    if s.is_empty() {
        return None;
    }
    let parts: Vec<&str> = s.split(':').collect();
    if parts.len() > 3 {
        return None;
    }
    let mut total = 0.0f64;
    for p in &parts {
        let v: f64 = p.trim().parse().ok()?;
        if v < 0.0 {
            return None;
        }
        total = total * 60.0 + v;
    }
    Some(total)
}

/// Orden natural: "v2" < "v10"
pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let (mut i, mut j) = (0usize, 0usize);
    while i < a.len() && j < b.len() {
        let ca = a[i];
        let cb = b[j];
        if ca.is_ascii_digit() && cb.is_ascii_digit() {
            let si = i;
            while i < a.len() && a[i].is_ascii_digit() {
                i += 1;
            }
            let sj = j;
            while j < b.len() && b[j].is_ascii_digit() {
                j += 1;
            }
            let na: String = a[si..i].iter().collect();
            let nb: String = b[sj..j].iter().collect();
            let va = na.trim_start_matches('0');
            let vb = nb.trim_start_matches('0');
            let va = if va.is_empty() { "0" } else { va };
            let vb = if vb.is_empty() { "0" } else { vb };
            let ord = va.len().cmp(&vb.len()).then_with(|| va.cmp(vb));
            if ord != Ordering::Equal {
                return ord;
            }
        } else {
            let la = ca.to_ascii_lowercase();
            let lb = cb.to_ascii_lowercase();
            let ord = la.cmp(&lb);
            if ord != Ordering::Equal {
                return ord;
            }
            i += 1;
            j += 1;
        }
    }
    a.len().cmp(&b.len())
}

/// Ajuste de texto por palabras a un ancho maximo en caracteres.
pub fn wrap_text(text: &str, width: usize) -> String {
    let mut out: Vec<String> = Vec::new();
    for raw_line in text.split('\n') {
        let mut line = String::new();
        for word in raw_line.split_whitespace() {
            if line.is_empty() {
                line.push_str(word);
            } else if line.chars().count() + 1 + word.chars().count() <= width {
                line.push(' ');
                line.push_str(word);
            } else {
                out.push(line.clone());
                line.clear();
                line.push_str(word);
            }
        }
        out.push(line);
    }
    out.join("\n")
}

/// Bytes -> texto legible
pub fn human_size(bytes: u64) -> String {
    const U: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut v = bytes as f64;
    let mut i = 0usize;
    while v >= 1024.0 && i < U.len() - 1 {
        v /= 1024.0;
        i += 1;
    }
    if i == 0 {
        format!("{:.0} {}", v, U[i])
    } else {
        format!("{:.2} {}", v, U[i])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hms_roundtrip() {
        assert_eq!(fmt_dur(3661.4), "01:01:01");
        assert_eq!(parse_hms("01:01:01"), Some(3661.0));
        assert_eq!(parse_hms("5"), Some(5.0));
        assert_eq!(parse_hms("1:05"), Some(65.0));
        assert_eq!(parse_hms(" 00:00:10 "), Some(10.0));
        assert_eq!(parse_hms("abc"), None);
    }

    #[test]
    fn natural_order() {
        assert_eq!(natural_cmp("video2.mp4", "video10.mp4"), Ordering::Less);
        assert_eq!(natural_cmp("A.mp4", "a.mp4"), Ordering::Equal);
    }
}
