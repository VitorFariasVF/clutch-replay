//! LoL via Live Client Data API (https://127.0.0.1:2999), exposta pelo
//! próprio cliente durante a partida. Certificado autoassinado, só localhost.
use crate::base::events::{Game, Kind, TriggerEvent};
use cep::lol::LolTracker;
use serde_json::Value;
use std::{sync::mpsc::Sender, thread::sleep, time::Duration};

const BASE: &str = "https://127.0.0.1:2999/liveclientdata";

fn get(agent: &ureq::Agent, path: &str) -> Option<Value> {
    agent.get(format!("{BASE}{path}")).call().ok()?.body_mut().read_json().ok()
}

pub fn run(tx: Sender<TriggerEvent>) {
    use crate::base::health;
    health::status("lol", "Aguardando partida (a API só existe durante a partida)");
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(ureq::tls::TlsConfig::builder().disable_verification(true).build())
        .timeout_global(Some(Duration::from_secs(2)))
        .build()
        .into();
    // A API só responde quando a partida começa; espera aqui.
    let me = loop {
        if let Some(Value::String(n)) = get(&agent, "/activeplayername") {
            break n;
        }
        sleep(Duration::from_secs(3));
    };
    let mut t = LolTracker::new(&me);
    health::status("lol", "Conectado à API da partida");
    // Dados soltos da partida para o match.json (melhor esforço).
    if let Some(g) = get(&agent, "/gamestats") {
        for (key, from) in [("mode", "gameMode"), ("map", "mapName")] {
            if let Some(v) = g.get(from).and_then(Value::as_str) {
                crate::base::events::set_info(Game::Lol, key, v);
            }
        }
    }
    if let Some(Value::Array(players)) = get(&agent, "/playerlist") {
        let mine = players.iter().find(|p| {
            let n = p.get("riotIdGameName").or_else(|| p.get("summonerName")).and_then(Value::as_str);
            n.is_some_and(|n| n.split('#').next() == Some(me.split('#').next().unwrap_or(&me)))
        });
        if let Some(c) = mine.and_then(|p| p.get("championName")).and_then(Value::as_str) {
            crate::base::events::set_info(Game::Lol, "champion", c);
        }
    }
    let _ = tx.send(TriggerEvent::now(Game::Lol, Kind::MatchStart));
    loop {
        match get(&agent, "/eventlist") {
            Some(v) => {
                health::data("lol");
                if crate::base::rawlog::enabled() {
                    crate::base::rawlog::append("lol", &v.to_string());
                }
                let found = t.feed_timed(&v);
                if !found.is_empty() {
                    // O jogo diz quando o evento aconteceu; a gente só o vê no próximo
                    // poll. Recua o instante pelo atraso para o clip sair centrado.
                    let now_game = get(&agent, "/gamestats").and_then(|g| g.get("gameTime").and_then(Value::as_f64));
                    for (k, time) in found {
                        let late = match (now_game, time) {
                            (Some(n), Some(e)) => (n - e).clamp(0.0, 10.0),
                            _ => 0.0,
                        };
                        let mut ev = TriggerEvent::now(Game::Lol, k);
                        if let Some(at) = ev.at.checked_sub(Duration::from_secs_f64(late)) {
                            ev = ev.at(at);
                        }
                        if let Some(e) = time {
                            ev = ev.clock(e as f32);
                        }
                        let _ = tx.send(ev);
                    }
                }
            }
            None => {
                health::status("lol", "Aguardando partida (a API só existe durante a partida)");
                let _ = tx.send(TriggerEvent::now(Game::Lol, Kind::MatchEnd));
                return; // partida acabou: o supervisor reinicia quando voltar
            }
        }
        sleep(Duration::from_millis(1000));
    }
}

