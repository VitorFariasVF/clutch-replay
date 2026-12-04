//! O modelo de evento vem da crate `cep`; aqui fica só o que é do app.
use std::sync::{Arc, Mutex};

pub use cep::{set_info, Game, Kind, TriggerEvent};

/// Jogo detectado no momento (None = nenhum).
pub type SharedGame = Arc<Mutex<Option<Game>>>;
