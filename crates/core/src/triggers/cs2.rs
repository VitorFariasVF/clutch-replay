//! CS2 via Game State Integration (GSI): o próprio jogo faz POST de JSON
//! para um servidor local. Zero custo de captura e seguro com VAC.
use crate::base::events::{Game, Kind, TriggerEvent};
use cep::cs2::Cs2Tracker;
use serde_json::Value;
use std::{
    sync::{
        atomic::{AtomicBool, Ordering::Relaxed},
        mpsc::Sender,
        Arc,
    },
    time::Duration,
};

/// Servidor do GSI. Roda até `stop` ser ligado (checa a cada 0,5 s).
pub fn run(port: u16, tx: Sender<TriggerEvent>, stop: Arc<AtomicBool>, cfg: crate::base::config::SharedCfg) {
    let server = match tiny_http::Server::http(("127.0.0.1", port)) {
        Ok(s) => s,
        Err(e) => {
            crate::base::health::status("cs2", &format!("Erro: não abriu a porta {port} ({e}). Outro programa a usa?"));
            return crate::clog!("[cs2] não consegui abrir a porta {port}: {e}");
        }
    };
    crate::base::health::status(
        "cs2",
        "Aguardando dados do jogo. Se o CS2 já está aberto, instale a integração e reinicie o CS2.",
    );
    let mut tracker = Cs2Tracker::default();
    // Cada envio é lido numa thread curta (corpo limitado a 1 MB): um cliente lento não trava esta.
    let (btx, brx) = std::sync::mpsc::channel::<String>();
    while !stop.load(Relaxed) {
        if let Ok(Some(mut req)) = server.recv_timeout(Duration::from_millis(500)) {
            let btx = btx.clone();
            std::thread::spawn(move || {
                let mut body = String::new();
                let _ = std::io::Read::read_to_string(&mut std::io::Read::take(req.as_reader(), 1 << 20), &mut body);
                let _ = req.respond(tiny_http::Response::empty(200));
                let _ = btx.send(body);
            });
        }
        while let Ok(body) = brx.try_recv() {
            let Ok(v) = serde_json::from_str::<Value>(&body) else { continue };
            let token = cfg.read().unwrap().cs2_token.clone();
            if !cep::cs2::token_ok(&v, &token) {
                crate::base::health::status("cs2", "Dados recusados: senha da integração diferente. Reinstale a integração do CS2.");
                continue;
            }
            {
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
}
