//! Formato dos arquivos que acompanham os clips: metadados do clip e linha do tempo.
use crate::{
    event::{Game, Kind, TriggerEvent},
    matches::Ctx,
};
use std::{fs, path::Path};

/// Metadados que ficam ao lado do MP4 (mesmo nome, extensão .json).
pub fn sidecar(game: Game, events: &[(Kind, f64)], started: chrono::DateTime<chrono::Local>, secs: f64) -> serde_json::Value {
    serde_json::json!({
        "game": format!("{game:?}").to_lowercase(),
        "kind": events.first().map(|e| e.0.slug()),
        "started_at": started.to_rfc3339(),
        "duration_secs": (secs * 10.0).round() / 10.0,
        "events": events.iter().map(|(k, o)| serde_json::json!({"kind": k.slug(), "at_secs": (o * 10.0).round() / 10.0})).collect::<Vec<_>>(),
    })
}

/// Acrescenta uma linha ao `timeline.jsonl`: na pasta da partida, ou em `fallback_dir`
/// (pasta do dia) quando não há partida. Registra TODOS os eventos, viraram clip ou não.
pub fn append_timeline(fallback_dir: &Path, ev: &TriggerEvent, clipped: bool, m: Option<&Ctx>) {
    use std::io::Write;
    let dir = m.map(|m| m.dir.clone()).unwrap_or_else(|| fallback_dir.to_path_buf());
    if fs::create_dir_all(&dir).is_err() {
        return;
    }
    let line = serde_json::json!({
        "time": chrono::Local::now().to_rfc3339(),
        "game": format!("{:?}", ev.game).to_lowercase(),
        "kind": ev.kind.slug(),
        "clipped": clipped,
        "match_t_secs": m.map(|m| (m.t * 10.0).round() / 10.0),
        "game_time_secs": ev.game_time.map(|g| (g * 10.0).round() / 10.0),
        "round": ev.round,
    });
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(dir.join("timeline.jsonl")) {
        let _ = writeln!(f, "{line}");
    }
}


#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidecar_lists_events_with_offsets() {
        let t = chrono::Local::now();
        let j = sidecar(Game::Lol, &[(Kind::Kill, 11.04), (Kind::MultiKill(2), 14.0)], t, 17.26);
        assert_eq!(j["game"], "lol");
        assert_eq!(j["kind"], "kill");
        assert_eq!(j["duration_secs"], 17.3);
        assert_eq!(j["events"][1]["kind"], "multikill2");
        assert_eq!(j["events"][0]["at_secs"], 11.0);
    }

}
