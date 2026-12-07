//! Modelo de evento do CEP: jogos, tipos de evento e o evento em si.
use std::time::Instant;

/// Jogo de onde veio o evento.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Game {
    /// Counter-Strike 2.
    Cs2,
    /// League of Legends.
    Lol,
    /// PUBG.
    Pubg,
    /// Nenhum jogo detectado (clip manual no desktop).
    Manual,
    /// Reconhecido só pelo nome do processo: grava e aceita clip manual/voz, sem eventos.
    /// O texto é o nome mostrado e o nome da pasta.
    Other(&'static str),
}

/// Tipo padronizado de evento, igual para todos os jogos.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Você abateu alguém.
    Kill,
    /// Sequência de abates; o número é o tamanho (2 = duplo, 5 = penta).
    MultiKill(u8),
    /// Você ajudou num abate.
    Assist,
    /// Você morreu.
    Death,
    /// Objetivo do jogo (torre, dragão, bomba...).
    Objective,
    /// Você derrubou um inimigo (PUBG).
    Knockout,
    /// Abate com tiro na cabeça (PUBG).
    Headshot,
    /// Você foi derrubado (PUBG).
    Knocked,
    /// Primeiro abate da partida.
    FirstBlood,
    /// Seu time eliminou todos os inimigos.
    Ace,
    /// Vitória.
    Victory,
    /// Derrota.
    Defeat,
    /// Começou uma partida. Fronteira: nunca vira clip.
    MatchStart,
    /// Terminou a partida. Fronteira: nunca vira clip.
    MatchEnd,
    /// Pedido por tecla.
    Manual,
    /// Pedido por voz.
    Voice,
    /// Pedido por tecla, com mais segundos antes (clip longo).
    ManualLong,
    /// Marca um momento para rever depois. Nunca vira clip.
    Marker,
}

impl Kind {
    /// Nome estável em texto (usado nos arquivos): `kill`, `multikill3`, `match_end`...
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
            Kind::ManualLong => "manual_longo".into(),
            Kind::Marker => "marcador".into(),
        }
    }
}

/// Algo que merece virar clip. `at` é o instante em que aconteceu.
#[derive(Debug, Clone, Copy)]
pub struct TriggerEvent {
    /// Jogo de origem.
    pub game: Game,
    /// Tipo do evento.
    pub kind: Kind,
    /// Instante em que aconteceu (usado para cortar o clip no buffer).
    pub at: Instant,
    /// Relógio da partida segundo o próprio jogo (LoL), em segundos.
    pub game_time: Option<f32>,
    /// Número do round (CS2).
    pub round: Option<u16>,
}

impl TriggerEvent {
    /// Evento que acontece agora, sem relógio de jogo nem round.
    pub fn now(game: Game, kind: Kind) -> Self {
        Self { game, kind, at: Instant::now(), game_time: None, round: None }
    }
    /// Troca o instante (por exemplo, para datar o evento pelo relógio do jogo).
    pub fn at(mut self, at: Instant) -> Self {
        self.at = at;
        self
    }
    /// Define o relógio da partida segundo o jogo, em segundos.
    pub fn clock(mut self, secs: f32) -> Self {
        self.game_time = Some(secs);
        self
    }
    /// Define o número do round (CS2).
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

/// Pega (e apaga) os dados soltos guardados por [`set_info`] para este jogo.
pub fn take_info(game: Game) -> Vec<(String, String)> {
    INFO.get_or_init(Default::default).lock().ok().and_then(|mut m| m.remove(&game)).unwrap_or_default()
}
