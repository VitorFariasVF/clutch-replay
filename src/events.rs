use std::{sync::{Arc, Mutex}, time::Instant};

/// Jogo detectado no momento (None = nenhum).
pub type SharedGame = Arc<Mutex<Option<Game>>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Game {
    Cs2,
    Lol,
    Pubg,
    Manual,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Kill,
    MultiKill(u8),
    Assist,
    Death,
    Objective,
    Knockout,
    Headshot,
    Knocked,
    FirstBlood,
    Ace,
    Victory,
    Defeat,
    /// Fronteiras de partida: nunca viram clip.
    MatchStart,
    MatchEnd,
    Manual,
    Voice,
}

impl Kind {
    pub fn slug(self) -> String {
        match self {
            Kind::Kill => "kill".into(),
            Kind::MultiKill(n) => format!("multikill{n}"),
            Kind::Assist => "assist".into(),
            Kind::Death => "death".into(),
            Kind::Objective => "objective".into(),
            Kind::Knockout => "knockout".into(),
            Kind::Headshot => "headshot".into(),
            Kind::Knocked => "knocked".into(),
            Kind::FirstBlood => "firstblood".into(),
            Kind::Ace => "ace".into(),
            Kind::Victory => "victory".into(),
            Kind::Defeat => "defeat".into(),
            Kind::MatchStart => "match_start".into(),
            Kind::MatchEnd => "match_end".into(),
            Kind::Manual => "manual".into(),
            Kind::Voice => "voz".into(),
        }
    }
}

/// Algo que merece virar clip. `at` é o instante em que aconteceu.
#[derive(Debug, Clone, Copy)]
pub struct TriggerEvent {
    pub game: Game,
    pub kind: Kind,
    pub at: Instant,
    /// Relógio da partida segundo o próprio jogo (LoL), em segundos.
    pub game_time: Option<f32>,
    /// Número do round (CS2).
    pub round: Option<u16>,
}

impl TriggerEvent {
    pub fn now(game: Game, kind: Kind) -> Self {
        Self { game, kind, at: Instant::now(), game_time: None, round: None }
    }
    pub fn at(mut self, at: Instant) -> Self {
        self.at = at;
        self
    }
    pub fn clock(mut self, secs: f32) -> Self {
        self.game_time = Some(secs);
        self
    }
    pub fn round(mut self, r: Option<u16>) -> Self {
        self.round = r;
        self
    }
}

type Info = std::sync::Mutex<std::collections::HashMap<Game, Vec<(String, String)>>>;
static INFO: std::sync::OnceLock<Info> = std::sync::OnceLock::new();

/// Dado solto da partida (campeão, mapa, modo) para o `match.json`.
/// A fonte chama isto logo antes de enviar `MatchStart`.
pub fn set_info(game: Game, key: &str, value: &str) {
    let m = INFO.get_or_init(Default::default);
    if let Ok(mut m) = m.lock() {
        m.entry(game).or_default().push((key.into(), value.into()));
    }
}

pub fn take_info(game: Game) -> Vec<(String, String)> {
    INFO.get_or_init(Default::default).lock().ok().and_then(|mut m| m.remove(&game)).unwrap_or_default()
}
