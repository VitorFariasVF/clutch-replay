//! Partidas: cada jogo tem no máximo uma partida aberta. Quando ela começa,
//! termina ou passa tempo demais sem eventos, o app fecha a anterior e abre
//! outra. Cada partida vira uma pasta com seus clips, `timeline.jsonl` e
//! `match.json`.
use crate::event::{take_info, Game, Kind, TriggerEvent};
use chrono::{DateTime, Local};
use std::{
    collections::HashMap,
    fs,
    path::{Path, PathBuf},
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
    /// Nome do arquivo do clip.
    pub file: String,
    /// Segundo da partida em que o clip começa.
    pub start_t: f64,
    /// Duração do clip, em segundos.
    pub secs: f64,
    /// Tipos (`slug`) dos eventos que o compõem.
    pub kinds: Vec<String>,
}

/// Onde e quando, dentro da partida, caiu um evento.
#[derive(Debug, Clone)]
pub struct Ctx {
    /// Pasta da partida.
    pub dir: PathBuf,
    /// Nome da pasta (identifica a partida).
    pub id: String,
    /// Segundos desde o início da partida.
    pub t: f64,
}

/// Decide a que partida cada evento pertence e mantém uma partida aberta por jogo.
#[derive(Default)]
pub struct Matches {
    open: HashMap<Game, State>,
}

impl Matches {
    /// Processa um evento. Devolve a partida em que ele caiu (None se desligado,
    /// jogo `Manual`/desktop, ou evento só de fronteira).
    ///
    /// - `enabled`: false = não separa por partida.
    /// - `day_dir`: pasta do dia desse jogo; as pastas `partida-NN_...` nascem dentro dela.
    pub fn handle(&mut self, enabled: bool, day_dir: &Path, ev: &TriggerEvent, wall: DateTime<Local>) -> Option<Ctx> {
        if !enabled || ev.game == Game::Manual {
            return None;
        }
        match ev.kind {
            Kind::MatchStart => {
                self.close(ev.game, wall, "new_match");
                self.open(day_dir, ev, wall, false);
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
            self.open(day_dir, ev, wall, true);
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

    fn open(&mut self, day: &Path, ev: &TriggerEvent, wall: DateTime<Local>, implicit: bool) {
        let n = fs::read_dir(day)
            .map(|d| d.filter_map(Result::ok).filter(|e| e.file_name().to_string_lossy().starts_with("partida-")).count() as u32)
            .unwrap_or(0)
            + 1;
        let id = format!("partida-{n:02}_{}", wall.format("%H-%M-%S"));
        let dir = day.join(&id);
        if fs::create_dir_all(&dir).is_err() {
            return; // sem pasta, sem partida: os eventos caem na pasta do dia
        }
        let s = State { dir, id, n, started: wall, start_i: ev.at, last_i: ev.at, clips: 0, events: 0, implicit, counts: Default::default(), clip_list: vec![], info: take_info(ev.game) };
        write_json(&s, ev.game, wall, None);
        self.open.insert(ev.game, s);
    }

    fn close(&mut self, game: Game, wall: DateTime<Local>, why: &str) {
        if let Some(s) = self.open.remove(&game) {
            write_json(&s, game, wall, Some(why));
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

/// Procura `match.json` com `ended_at: null` (o app caiu no meio da partida) e os fecha com
/// `ended_by: "interrupted"`. O fim é a última modificação da pasta. Roda uma vez, na
/// abertura do app, antes de qualquer partida nova. Devolve quantas foram corrigidas.
pub fn recover_interrupted(root: &Path) -> usize {
    fn walk(dir: &Path, depth: u32, fixed: &mut usize) {
        if depth > 5 {
            return;
        }
        let Ok(rd) = fs::read_dir(dir) else { return };
        for e in rd.filter_map(Result::ok) {
            let p = e.path();
            if !p.is_dir() {
                continue;
            }
            let mj = p.join("match.json");
            if mj.is_file() {
                if fix_one(&mj) {
                    *fixed += 1;
                }
            } else {
                walk(&p, depth + 1, fixed);
            }
        }
    }
    fn fix_one(mj: &Path) -> bool {
        let Ok(t) = fs::read_to_string(mj) else { return false };
        let Ok(mut v) = serde_json::from_str::<serde_json::Value>(&t) else { return false };
        if !v.get("ended_at").is_some_and(serde_json::Value::is_null) {
            return false;
        }
        let last = [mj.parent().map(|d| d.join("timeline.jsonl")), Some(mj.to_path_buf())]
            .into_iter()
            .flatten()
            .filter_map(|f| fs::metadata(f).ok()?.modified().ok())
            .max();
        let end: DateTime<Local> = last.map(Into::into).unwrap_or_else(Local::now);
        v["ended_at"] = end.to_rfc3339().into();
        v["ended_by"] = "interrupted".into();
        fs::write(mj, serde_json::to_string_pretty(&v).unwrap_or_default()).is_ok()
    }
    let mut fixed = 0;
    walk(root, 0, &mut fixed);
    fixed
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ev(g: Game, k: Kind, at: Instant) -> TriggerEvent {
        TriggerEvent::now(g, k).at(at)
    }

    #[test]
    fn splits_matches_by_start_end_and_gap() {
        let tmp = std::env::temp_dir().join(format!("cr-match-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let day = tmp.join("CS2-dia");
        let (mut m, t0, w) = (Matches::default(), Instant::now(), Local::now());

        let a = m.handle(true, &day, &ev(Game::Lol, Kind::MatchStart, t0), w).unwrap();
        let k = m.handle(true, &day, &ev(Game::Lol, Kind::Kill, t0 + Duration::from_secs(90)), w).unwrap();
        assert_eq!(a.id, k.id, "mesma partida");
        assert!((k.t - 90.0).abs() < 0.01);
        assert!(a.id.starts_with("partida-01_"));
        m.clip_saved(Game::Lol, w, ClipInfo { file: "a.mp4".into(), start_t: 79.0, secs: 14.0, kinds: vec!["kill".into()] });

        assert!(m.handle(true, &day, &ev(Game::Lol, Kind::MatchEnd, t0 + Duration::from_secs(120)), w).is_none());
        let j: serde_json::Value = serde_json::from_str(&fs::read_to_string(a.dir.join("match.json")).unwrap()).unwrap();
        assert_eq!((j["ended_by"].as_str(), j["clips"].as_u64()), (Some("end_event"), Some(1)));
        assert_eq!(j["clip_files"][0]["file"], "a.mp4");
        assert_eq!(j["events_by_kind"]["kill"], 1);

        // sem MatchStart: abre inferida, e é outra partida
        let b = m.handle(true, &day, &ev(Game::Lol, Kind::Kill, t0 + Duration::from_secs(200)), w).unwrap();
        assert!(b.id.starts_with("partida-02_"));
        // longo silêncio fecha por "gap" e abre a 03
        let d = m.handle(true, &day, &ev(Game::Lol, Kind::Kill, t0 + Duration::from_secs(200) + GAP + Duration::from_secs(5)), w).unwrap();
        assert!(d.id.starts_with("partida-03_"));
        let jb: serde_json::Value = serde_json::from_str(&fs::read_to_string(b.dir.join("match.json")).unwrap()).unwrap();
        assert_eq!(jb["ended_by"], "gap");
        // jogos independentes
        let other = tmp.join("outro-jogo");
        let o = m.handle(true, &other, &ev(Game::Cs2, Kind::Kill, t0), w).unwrap();
        assert!(o.dir.starts_with(&other) && o.dir != d.dir);
        let _ = fs::remove_dir_all(&tmp);
    }

    #[test]
    fn recovers_matches_left_open_by_a_crash() {
        let tmp = std::env::temp_dir().join(format!("cr-recover-{}", std::process::id()));
        let _ = fs::remove_dir_all(&tmp);
        let c = Config2::new(&tmp);
        let (mut m, t0, w) = (Matches::default(), Instant::now(), Local::now());
        let open = m.handle(true, &c.day, &ev(Game::Lol, Kind::Kill, t0), w).unwrap(); // fica aberta: "queda"
        let closed = {
            let mut m2 = Matches::default();
            let c2 = m2.handle(true, &c.day, &ev(Game::Cs2, Kind::MatchStart, t0), w).unwrap();
            m2.handle(true, &c.day, &ev(Game::Cs2, Kind::MatchEnd, t0), w);
            c2
        };
        assert_eq!(recover_interrupted(&tmp), 1, "só a aberta");
        let j: serde_json::Value = serde_json::from_str(&fs::read_to_string(open.dir.join("match.json")).unwrap()).unwrap();
        assert_eq!(j["ended_by"], "interrupted");
        assert!(j["ended_at"].is_string());
        let k: serde_json::Value = serde_json::from_str(&fs::read_to_string(closed.dir.join("match.json")).unwrap()).unwrap();
        assert_eq!(k["ended_by"], "end_event", "a fechada não muda");
        assert_eq!(recover_interrupted(&tmp), 0, "idempotente");
        let _ = fs::remove_dir_all(&tmp);
    }

    struct Config2 {
        day: PathBuf,
    }
    impl Config2 {
        fn new(root: &Path) -> Self {
            Self { day: root.join("Jogo").join("2026-01-01") }
        }
    }

    #[test]
    fn off_or_desktop_gives_no_match() {
        let day = std::env::temp_dir().join("cr-match-off");
        let (mut m, t0, w) = (Matches::default(), Instant::now(), Local::now());
        assert!(m.handle(true, &day, &ev(Game::Manual, Kind::Manual, t0), w).is_none());
        assert!(m.handle(false, &day, &ev(Game::Lol, Kind::Kill, t0), w).is_none());
    }
}
