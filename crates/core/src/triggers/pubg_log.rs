//! Coleta do log local do PUBG (`%LOCALAPPDATA%\TslGame\Saved\Logs\TslGame.log`), só para estudo.
//!
//! Ninguém documentou o que o PUBG escreve nesse arquivo nem se ele sinaliza o início e o fim da
//! partida. Com "Gravar os dados crus" ligado, as linhas novas vão para `raw/pubg-log-<data>.jsonl`;
//! com uma partida real gravada dá para ver se vale a pena ler o log como fonte de eventos.
//! Apenas leitura de arquivo (o mesmo que abrir o log no Bloco de Notas): nada no processo do jogo.
use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::PathBuf,
    sync::{atomic::{AtomicBool, Ordering::Relaxed}, Arc},
    time::Duration,
};

/// Caminho padrão do log.
pub fn log_path() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(|a| PathBuf::from(a).join("TslGame").join("Saved").join("Logs").join("TslGame.log"))
}

/// Lê o que foi acrescentado desde `pos`. Se o arquivo encolheu (o jogo criou um novo), recomeça do 0.
/// No Windows o Rust abre com compartilhamento de leitura e escrita, então não trava o jogo.
pub fn read_new(path: &std::path::Path, pos: &mut u64) -> Option<String> {
    let mut f = File::open(path).ok()?;
    let len = f.metadata().ok()?.len();
    if len < *pos {
        *pos = 0;
    }
    if len == *pos {
        return None;
    }
    // Lê no máximo 1 MB por vez.
    let take = (len - *pos).min(1 << 20);
    f.seek(SeekFrom::Start(*pos)).ok()?;
    let mut buf = vec![0; take as usize];
    f.read_exact(&mut buf).ok()?;
    // Só até a última quebra de linha completa.
    let end = buf.iter().rposition(|&b| b == b'\n').map(|i| i + 1).unwrap_or(0);
    if end == 0 {
        return None;
    }
    *pos += end as u64;
    Some(String::from_utf8_lossy(&buf[..end]).into_owned())
}

/// Acompanha o log a cada segundo enquanto a gravação de dados crus estiver ligada.
pub fn run(stop: Arc<AtomicBool>) {
    let Some(path) = log_path() else { return };
    // Começa do fim: o que já estava no arquivo é de antes.
    let mut pos = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
    while !stop.load(Relaxed) {
        if crate::base::rawlog::enabled() {
            while let Some(text) = read_new(&path, &mut pos) {
                crate::base::rawlog::append_text("pubg-log", &text);
            }
        } else {
            pos = std::fs::metadata(&path).map(|m| m.len()).unwrap_or(0);
        }
        crate::triggers::lol::nap(&stop, Duration::from_secs(1));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    #[test]
    fn le_so_linhas_novas_e_completas_e_recomeca_se_o_arquivo_encolher() {
        let p = std::env::temp_dir().join(format!("tsl-{}.log", std::process::id()));
        std::fs::write(&p, "a\nb\n").unwrap();
        let mut pos = 0;
        assert_eq!(read_new(&p, &mut pos).as_deref(), Some("a\nb\n"));
        assert_eq!(read_new(&p, &mut pos), None);
        std::fs::OpenOptions::new().append(true).open(&p).unwrap().write_all(b"c\nmeia").unwrap();
        assert_eq!(read_new(&p, &mut pos).as_deref(), Some("c\n"));
        std::fs::OpenOptions::new().append(true).open(&p).unwrap().write_all(b" linha\n").unwrap();
        assert_eq!(read_new(&p, &mut pos).as_deref(), Some("meia linha\n"));
        std::fs::write(&p, "novo\n").unwrap(); // jogo reaberto: arquivo novo e menor
        assert_eq!(read_new(&p, &mut pos).as_deref(), Some("novo\n"));
        let _ = std::fs::remove_file(&p);
    }
}
