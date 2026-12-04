//! Partidas: cada jogo tem no máximo uma partida aberta. Quando ela começa,
//! termina ou passa tempo demais sem eventos, o app fecha a anterior e abre
//! outra. Cada partida vira uma pasta com seus clips, `timeline.jsonl` e
//! `match.json`.
use crate::{
    base::config::{clip_dir, Config},
    base::events::{Game, Kind, TriggerEvent},
};
use chrono::{DateTime, Local};
use std::{
    collections::HashMap,
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

/// Sem nenhum evento por tanto tempo = partida nova (usado quando o jogo não avisa o fim).
pub const GAP: Duration = Duration::from_secs(45 * 60);

struct State {
    dir: PathBuf,
    id: String,
    n: u32,
    started: DateTime<Local>,
    start_i: Instant,
    last_i: Instant,
    clips: u32,
    events: u32,
    implicit: bool,
    counts: std::collections::BTreeMap<String, u32>,
    clip_list: Vec<serde_json::Value>,
    info: Vec<(String, String)>,
}

/// Um clip salvo dentro da partida.
pub struct ClipInfo {
    pub file: String,
    pub start_t: f64,
    pub secs: f64,
    pub kinds: Vec<String>,
}

/// Onde e quando, dentro da partida, caiu um evento.
#[derive(Debug, Clone)]
pub struct Ctx {
    pub dir: PathBuf,
    pub id: String,
    /// Segundos desde o início da partida.
    pub t: f64,
}

#[derive(Default)]
pub struct Matches {
    open: HashMap<Game, State>,
}

impl Matches {
    /// Processa um evento. Devolve a partida em que ele caiu (None se desligado
    /// nas configurações, jogo "Manual"/desktop, ou evento só de fronteira).
    pub fn handle(&mut self, c: &Config, ev: &TriggerEvent, wall: DateTime<Local>) -> Option<Ctx> {
        if !c.separate_matches || ev.game == Game::Manual {
            return None;
        }
        match ev.kind {
            Kind::MatchStart => {
                self.close(ev.game, wall, "new_match");
                self.open(c, ev, wall, false);
                return self.ctx(ev);
            }
            Kind::MatchEnd => {
                self.close(ev.game, wall, "end_event");
                return None;
            }
            _ => {}
        }
        if self.open.get(&ev.game).is_some_and(|s| ev.at.saturating_duration_since(s.last_i) > GAP) {
            self.close(ev.game, wall, "gap");
        }
        if !self.open.contains_key(&ev.game) {
            self.open(c, ev, wall, true);
        }
        if let Some(s) = self.open.get_mut(&ev.game) {
            s.last_i = s.last_i.max(ev.at);
            s.events += 1;
            *s.counts.entry(ev.kind.slug()).or_default() += 1;
        }
        self.ctx(ev)
    }

    fn ctx(&self, ev: &TriggerEvent) -> Option<Ctx> {
        let s = self.open.get(&ev.game)?;
        Some(Ctx { dir: s.dir.clone(), id: s.id.clone(), t: ev.at.saturating_duration_since(s.start_i).as_secs_f64() })
    }

    /// Conta um clip na partida aberta daquele jogo.
    pub fn clip_saved(&mut self, game: Game, wall: DateTime<Local>, c: ClipInfo) {
        if let Some(s) = self.open.get_mut(&game) {
            s.clips += 1;
            let r = |x: f64| (x * 10.0).round() / 10.0;
            s.clip_list.push(serde_json::json!({"file": c.file, "starts_at_secs": r(c.start_t), "duration_secs": r(c.secs), "events": c.kinds}));
            write_json(s, game, wall, None);
        }
    }

    fn open(&mut self, c: &Config, ev: &TriggerEvent, wall: DateTime<Local>, implicit: bool) {
        let day = clip_dir(c, ev.game, wall.date_naive());
        let n = fs::read_dir(&day)
            .map(|d| d.filter_map(Result::ok).filter(|e| e.file_name().to_string_lossy().starts_with("partida-")).count() as u32)
            .unwrap_or(0)
            + 1;
        let id = format!("partida-{n:02}_{}", wall.format("%H-%M-%S"));
        let dir = day.join(&id);
        if let Err(e) = fs::create_dir_all(&dir) {
            return eprintln!("[partida] não consegui criar {}: {e}", dir.display());
        }
        let s = State { dir, id, n, started: wall, start_i: ev.at, last_i: ev.at, clips: 0, events: 0, implicit, counts: Default::default(), clip_list: vec![], info: crate::base::events::take_info(ev.game) };
        write_json(&s, ev.game, wall, None);
        println!("[partida] {} aberta ({:?}{})", s.id, ev.game, if implicit { ", inferida" } else { "" });
        self.open.insert(ev.game, s);
    }

    fn close(&mut self, game: Game, wall: DateTime<Local>, why: &str) {
        if let Some(s) = self.open.remove(&game) {
            write_json(&s, game, wall, Some(why));
            println!("[partida] {} fechada ({why}): {} clips, {} eventos", s.id, s.clips, s.events);
        }
    }
}

fn write_json(s: &State, game: Game, now: DateTime<Local>, ended_by: Option<&str>) {
    let v = serde_json::json!({
        "game": format!("{game:?}").to_lowercase(),
        "number": s.n,
        "folder": s.id,
        "started_at": s.started.to_rfc3339(),
        "ended_at": ended_by.map(|_| now.to_rfc3339()),
        "ended_by": ended_by,
        "start_inferred": s.implicit,
        "duration_secs": s.last_i.saturating_duration_since(s.start_i).as_secs(),
        "info": s.info.iter().map(|(k, v)| (k.clone(), serde_json::Value::from(v.clone()))).collect::<serde_json::Map<_, _>>(),
        "clips": s.clips,
        "events": s.events,
        "events_by_kind": s.counts,
        "clip_files": s.clip_list,
    });
    let _ = fs::write(s.dir.join("match.json"), serde_json::to_string_pretty(&v).unwrap_or_default());
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cfg(dir: &std::path::Path) -> Config {
        let mut c = Config::default();
        c.output_dir = dir.to_path_buf();
        c
    }
    fn ev(g: Game, k: Kind, at: Instant) -> TriggerEvent {
        TriggerEvent::now(g, k).at(at)
    }

    #[test]
    fn splits_matches_by_start_end_and_gap() {
        let tmp = std::env::temp_dir().join(format!("cr-match-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let c = cfg(&tmp);
        let (mut m, t0, w) = (Matches::default(), Instant::now(), Local::now());

        let a = m.handle(&c, &ev(Game::Lol, Kind::MatchStart, t0), w).unwrap();
        let k = m.handle(&c, &ev(Game::Lol, Kind::Kill, t0 + Duration::from_secs(90)), w).unwrap();
        assert_eq!(a.id, k.id, "mesma partida");
        assert!((k.t - 90.0).abs() < 0.01);
        assert!(a.id.starts_with("partida-01_"));
        m.clip_saved(Game::Lol, w, ClipInfo { file: "a.mp4".into(), start_t: 79.0, secs: 14.0, kinds: vec!["kill".into()] });

        assert!(m.handle(&c, &ev(Game::Lol, Kind::MatchEnd, t0 + Duration::from_secs(120)), w).is_none());
        let j: serde_json::Value = serde_json::from_str(&fs::read_to_string(a.dir.join("match.json")).unwrap()).unwrap();
        assert_eq!((j["ended_by"].as_str(), j["clips"].as_u64()), (Some("end_event"), Some(1)));
        assert_eq!(j["clip_files"][0]["file"], "a.mp4");
        assert_eq!(j["events_by_kind"]["kill"], 1);

        // sem MatchStart: abre inferida, e é outra partida
        let b = m.handle(&c, &ev(Game::Lol, Kind::Kill, t0 + Duration::from_secs(200)), w).unwrap();
        assert!(b.id.starts_with("partida-02_"));
        // longo silêncio fecha por "gap" e abre a 03
        let d = m.handle(&c, &ev(Game::Lol, Kind::Kill, t0 + Duration::from_secs(200) + GAP + Duration::from_secs(5)), w).unwrap();
        assert!(d.id.starts_with("partida-03_"));
        let jb: serde_json::Value = serde_json::from_str(&fs::read_to_string(b.dir.join("match.json")).unwrap()).unwrap();
        assert_eq!(jb["ended_by"], "gap");
        // jogos independentes
        let o = m.handle(&c, &ev(Game::Cs2, Kind::Kill, t0), w).unwrap();
        assert!(o.dir.starts_with(tmp.join("CS2")) || o.dir != d.dir);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn off_or_desktop_gives_no_match() {
        let tmp = std::env::temp_dir().join("cr-match-off");
        let mut c = cfg(&tmp);
        let (mut m, t0, w) = (Matches::default(), Instant::now(), Local::now());
        assert!(m.handle(&c, &ev(Game::Manual, Kind::Manual, t0), w).is_none());
        c.separate_matches = false;
        assert!(m.handle(&c, &ev(Game::Lol, Kind::Kill, t0), w).is_none());
    }
}
