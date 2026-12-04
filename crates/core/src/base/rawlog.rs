//! Gravação opcional dos dados crus das fontes (LoL e CS2), uma linha JSON por registro.
//! Serve para depuração e para criar testes com partidas reais: o que a API mandou de
//! verdade vira arquivo que os trackers podem reler. Desligado por padrão.
use std::{
    collections::HashMap,
    fs::OpenOptions,
    hash::{Hash, Hasher},
    io::Write,
    path::PathBuf,
    sync::{atomic::{AtomicBool, Ordering::Relaxed}, Mutex, OnceLock},
    time::{Duration, Instant},
};

/// Limite por arquivo (um por fonte e por dia).
const MAX_BYTES: u64 = 20 * 1024 * 1024;
/// Intervalo mínimo entre registros da mesma fonte (o GSI manda ~10 por segundo).
const MIN_GAP: Duration = Duration::from_millis(500);

static ON: AtomicBool = AtomicBool::new(false);

pub fn set_enabled(on: bool) {
    ON.store(on, Relaxed);
}

pub fn enabled() -> bool {
    ON.load(Relaxed)
}

pub fn dir() -> PathBuf {
    crate::base::config::config_path().parent().map(|p| p.join("raw")).unwrap_or_else(|| PathBuf::from("raw"))
}

struct Last {
    at: Instant,
    hash: u64,
}

/// Grava `text` (um JSON) para a fonte `src`. Ignora repetições idênticas e respeita
/// o intervalo mínimo. Não faz nada se a gravação está desligada.
pub fn append(src: &str, text: &str) {
    if !enabled() {
        return;
    }
    append_in(&dir(), src, text);
}

fn append_in(dir: &std::path::Path, src: &str, text: &str) {
    static LAST: OnceLock<Mutex<HashMap<String, Last>>> = OnceLock::new();
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    let hash = h.finish();
    if let Ok(mut m) = LAST.get_or_init(Default::default).lock() {
        if let Some(l) = m.get(src) {
            if l.hash == hash || l.at.elapsed() < MIN_GAP {
                return;
            }
        }
        m.insert(src.to_string(), Last { at: Instant::now(), hash });
    }
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let path = dir.join(format!("{src}-{}.jsonl", chrono::Local::now().format("%Y-%m-%d")));
    if std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0) > MAX_BYTES {
        return;
    }
    let line = serde_json::json!({"t": chrono::Local::now().to_rfc3339(), "data": serde_json::from_str::<serde_json::Value>(text).unwrap_or(serde_json::Value::Null)});
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{line}");
    }
}

/// Grava linhas de texto (log de jogo) sem filtrar repetição nem intervalo: cada lote é um registro.
pub fn append_text(src: &str, text: &str) {
    if !enabled() || text.is_empty() {
        return;
    }
    append_text_in(&dir(), src, text);
}

fn append_text_in(dir: &std::path::Path, src: &str, text: &str) {
    if std::fs::create_dir_all(dir).is_err() {
        return;
    }
    let path = dir.join(format!("{src}-{}.jsonl", chrono::Local::now().format("%Y-%m-%d")));
    if std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0) > MAX_BYTES {
        return;
    }
    let line = serde_json::json!({"t": chrono::Local::now().to_rfc3339(), "text": text});
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{line}");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn skips_duplicates_and_writes_json_lines() {
        let d = std::env::temp_dir().join(format!("cr-raw-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        append_in(&d, "t", r#"{"a":1}"#);
        append_in(&d, "t", r#"{"a":1}"#); // repetido
        std::thread::sleep(MIN_GAP + Duration::from_millis(50));
        append_in(&d, "t", r#"{"a":2}"#);
        let f = std::fs::read_dir(&d).unwrap().next().unwrap().unwrap().path();
        let lines: Vec<_> = std::fs::read_to_string(f).unwrap().lines().map(str::to_string).collect();
        assert_eq!(lines.len(), 2);
        let v: serde_json::Value = serde_json::from_str(&lines[1]).unwrap();
        assert_eq!(v["data"]["a"], 2);
        let _ = std::fs::remove_dir_all(&d);
    }
}
