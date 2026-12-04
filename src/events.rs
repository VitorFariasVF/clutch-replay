use std::{sync::{Arc, Mutex}, time::Instant};

/// Jogo detectado no momento (None = nenhum).
pub type SharedGame = Arc<Mutex<Option<Game>>>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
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
}

impl TriggerEvent {
    pub fn now(game: Game, kind: Kind) -> Self {
        Self { game, kind, at: Instant::now() }
    }
}
