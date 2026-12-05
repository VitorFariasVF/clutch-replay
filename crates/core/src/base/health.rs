//! Saúde das fontes de eventos: o que cada uma está fazendo agora e quando foi
//! a última vez que chegou dado ou evento. Aparece na tela de configuração, para
//! distinguir "não tem nada acontecendo" de "a fonte não está funcionando".
use crate::base::events::Game;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    sync::{Mutex, OnceLock},
    time::Instant,
};

#[derive(Default)]
struct Entry {
    status: String,
    data_at: Option<Instant>,
    event_at: Option<Instant>,
}

const SOURCES: [(&str, &str); 5] = [("lol", "League of Legends"), ("cs2", "Counter-Strike 2"), ("pubg", "PUBG"), ("audio", "Áudio dos clips"), ("overlay", "Avisos na tela")];

fn map() -> &'static Mutex<HashMap<&'static str, Entry>> {
    static M: OnceLock<Mutex<HashMap<&'static str, Entry>>> = OnceLock::new();
    M.get_or_init(Default::default)
}

fn with(src: &'static str, f: impl FnOnce(&mut Entry)) {
    if let Ok(mut m) = map().lock() {
        f(m.entry(src).or_default());
    }
}

/// Define o texto de estado da fonte.
pub fn status(src: &'static str, s: &str) {
    with(src, |e| {
        if e.status != s {
            e.status = s.to_string();
        }
    });
}

/// A fonte recebeu dado do jogo agora (mesmo que não tenha virado evento).
pub fn data(src: &'static str) {
    with(src, |e| e.data_at = Some(Instant::now()));
}

/// Um evento dessa fonte chegou ao saver.
pub fn event(game: Game) {
    let src = match game {
        Game::Lol => "lol",
        Game::Cs2 => "cs2",
        Game::Pubg => "pubg",
        Game::Manual | Game::Other(_) => return,
    };
    with(src, |e| e.event_at = Some(Instant::now()));
}

type Levels = Option<(Instant, Vec<(String, f32)>)>;
static LEVELS: Mutex<Levels> = Mutex::new(None);

/// Picos de áudio (0.0 a 1.0 ou mais, já com o volume) para o medidor da tela.
pub fn set_levels(v: Vec<(String, f32)>) {
    if let Ok(mut l) = LEVELS.lock() {
        *l = Some((Instant::now(), v));
    }
}

/// Últimos picos; vazio se a gravação de áudio parou (nada novo há 1 s).
pub fn levels() -> Vec<Value> {
    let Ok(l) = LEVELS.lock() else { return vec![] };
    match l.as_ref() {
        Some((at, v)) if at.elapsed().as_secs() < 1 => v.iter().map(|(name, peak)| json!({"name": name, "peak": peak})).collect(),
        _ => vec![],
    }
}

/// Estado de todas as fontes, com idades em segundos (null = nunca).
pub fn snapshot() -> Vec<Value> {
    let m = map().lock().ok();
    SOURCES
        .iter()
        .map(|(id, name)| {
            let e = m.as_ref().and_then(|m| m.get(id));
            let age = |t: Option<Instant>| t.map(|t| t.elapsed().as_secs());
            json!({
                "id": id,
                "name": name,
                "status": e.map(|e| e.status.as_str()).filter(|s| !s.is_empty()).unwrap_or("Parado"),
                "data_secs_ago": e.and_then(|e| age(e.data_at)),
                "event_secs_ago": e.and_then(|e| age(e.event_at)),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_show_the_latest_peaks() {
        set_levels(vec![("Mic".into(), 0.5)]);
        let l = levels();
        assert_eq!(l[0]["name"], "Mic");
        assert_eq!(l[0]["peak"], 0.5);
    }

    #[test]
    fn tracks_status_data_and_events() {
        status("lol", "Conectado");
        data("lol");
        event(Game::Lol);
        let s = snapshot();
        let lol = s.iter().find(|v| v["id"] == "lol").unwrap();
        assert_eq!(lol["status"], "Conectado");
        assert_eq!(lol["data_secs_ago"], 0);
        assert_eq!(lol["event_secs_ago"], 0);
        let pubg = s.iter().find(|v| v["id"] == "pubg").unwrap();
        assert!(pubg["data_secs_ago"].is_null());
        event(Game::Manual); // não derruba
    }
}
