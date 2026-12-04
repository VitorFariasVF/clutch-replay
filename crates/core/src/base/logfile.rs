//! Registro do que o motor faz, também em arquivo: `<pasta de dados>\logs\clutch-<data>.log`.
//! Sem console à vista (app em segundo plano), é por aqui que dá para saber por que algo falhou
//! (por exemplo, o áudio do jogo não abriu). Até 5 MB por dia.
use std::{fs::OpenOptions, io::Write, path::PathBuf, sync::Mutex};

const MAX_BYTES: u64 = 5 * 1024 * 1024;
static LOCK: Mutex<()> = Mutex::new(());

/// Pasta dos logs.
pub fn dir() -> PathBuf {
    crate::base::config::config_path().parent().map(|p| p.join("logs")).unwrap_or_else(|| PathBuf::from("logs"))
}

/// Escreve uma linha no console (stderr) e no arquivo do dia.
pub fn line(text: &str) {
    eprintln!("{text}");
    let _g = LOCK.lock();
    let d = dir();
    if std::fs::create_dir_all(&d).is_err() {
        return;
    }
    let now = chrono::Local::now();
    let path = d.join(format!("clutch-{}.log", now.format("%Y-%m-%d")));
    if std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0) > MAX_BYTES {
        return;
    }
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(path) {
        let _ = writeln!(f, "{} {text}", now.format("%H:%M:%S%.3f"));
    }
}

/// `clog!("[audio] erro: {e}")`: igual a `eprintln!`, mas também grava no arquivo de log.
#[macro_export]
macro_rules! clog {
    ($($t:tt)*) => { $crate::base::logfile::line(&format!($($t)*)) };
}
