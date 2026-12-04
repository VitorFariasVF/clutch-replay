//! CS2 via Game State Integration (GSI): o próprio jogo faz POST de JSON
//! para um servidor local. Zero custo de captura e seguro com VAC.
use crate::base::events::{Game, Kind, TriggerEvent};
use cep::cs2::Cs2Tracker;
use serde_json::Value;
use std::sync::mpsc::Sender;

pub fn run(port: u16, tx: Sender<TriggerEvent>) {
    let server = match tiny_http::Server::http(("127.0.0.1", port)) {
        Ok(s) => s,
        Err(e) => {
            crate::base::health::status("cs2", &format!("Erro: não abriu a porta {port} ({e}). Outro programa a usa?"));
            return eprintln!("[cs2] não consegui abrir a porta {port}: {e}");
        }
    };
    crate::base::health::status("cs2", "Aguardando dados do jogo. Se o CS2 já está aberto, instale a integração e reinicie o CS2.");
    let mut tracker = Cs2Tracker::default();
    for mut req in server.incoming_requests() {
        let mut body = String::new();
        let _ = req.as_reader().read_to_string(&mut body);
        let _ = req.respond(tiny_http::Response::empty(200));
        if let Ok(v) = serde_json::from_str::<Value>(&body) {
            crate::base::health::data("cs2");
            crate::base::rawlog::append("cs2", &body);
            crate::base::health::status("cs2", "Recebendo dados do jogo");
            let kinds = tracker.feed(&v);
            if kinds.contains(&Kind::MatchStart) {
                if let Some(m) = &tracker.map {
                    crate::base::events::set_info(Game::Cs2, "map", m);
                }
                if let Some(m) = &tracker.mode {
                    crate::base::events::set_info(Game::Cs2, "mode", m);
                }
            }
            for k in kinds {
                let _ = tx.send(TriggerEvent::now(Game::Cs2, k).round(tracker.round));
            }
        }
    }
}

