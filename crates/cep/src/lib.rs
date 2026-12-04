#![warn(missing_docs)]
//! # CEP: Clutch Event Provider
//!
//! Transforma o que cada jogo expõe (API local, GSI) em **eventos padronizados** e organiza
//! esses eventos em **partidas**, com linha do tempo e metadados. Não captura vídeo, não faz
//! rede e não injeta nada no jogo: recebe JSON e devolve eventos.
//!
//! - [`event`]: `Game`, `Kind`, `TriggerEvent` (o modelo).
//! - [`lol`]: `LolTracker`, lê o `eventlist` da Live Client Data API.
//! - [`cs2`]: `Cs2Tracker`, lê o JSON do Game State Integration; instalação do arquivo de integração.
//! - [`matches`](mod@matches): `Matches`, decide início/fim/“mesma partida” e cria as pastas.
//! - [`replay`]: reproduz um arquivo de dados crus e mostra os eventos que saem dele.
//! - [`files`]: formato do `.json` de cada clip e do `timeline.jsonl`.
//!
//! Veja `examples/` para um uso completo.
pub mod cs2;
pub mod event;
pub mod files;
pub mod lol;
pub mod matches;
pub mod replay;

pub use event::{set_info, take_info, Game, Kind, TriggerEvent};
