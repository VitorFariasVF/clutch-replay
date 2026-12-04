//! LoL via Live Client Data API (https://127.0.0.1:2999), exposta pelo
//! próprio cliente durante a partida. Certificado autoassinado, só localhost.
use crate::base::events::{Game, Kind, TriggerEvent};
use cep::lol::LolTracker;
use serde_json::Value;
use std::{sync::{atomic::{AtomicBool, Ordering::Relaxed}, mpsc::Sender, Arc}, time::{Duration, Instant}};

const BASE: &str = "https://127.0.0.1:2999/liveclientdata";

fn get(agent: &ureq::Agent, path: &str) -> Option<Value> {
    agent.get(format!("{BASE}{path}")).call().ok()?.body_mut().read_json().ok()
}

/// Dorme `d` em passos curtos, acordando cedo se `stop` for ligado.
pub fn nap(stop: &AtomicBool, d: Duration) {
    let end = Instant::now() + d;
    while !stop.load(Relaxed) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(100).min(d));
    }
}

/// Uma partida: espera a API, lê os eventos e volta quando a partida acaba ou `stop` é ligado.
pub fn run(tx: Sender<TriggerEvent>, stop: Arc<AtomicBool>) {
    use crate::base::health;
    health::status("lol", "Aguardando partida (a API só existe durante a partida)");
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .tls_config(ureq::tls::TlsConfig::builder().disable_verification(true).build())
        .timeout_global(Some(Duration::from_secs(2)))
        .build()
        .into();
    // A API só responde quando a partida começa; espera aqui.
    let me = loop {
        if stop.load(Relaxed) {
            return;
        }
        if let Some(Value::String(n)) = get(&agent, "/activeplayername") {
            break n;
        }
        nap(&stop, Duration::from_secs(3));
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
    // A lista de eventos traz a partida inteira. Na conexão, o que já está nela é passado
    // (app aberto no meio da partida, ou a API caiu e voltou): marca como visto sem gerar clip.
    if let Some(v) = get(&agent, "/eventlist") {
        let _ = t.feed_timed(&v);
    }
    // Só é início de partida se o relógio do jogo está no começo; senão é a mesma partida de antes.
    let game_time = get(&agent, "/gamestats").and_then(|g| g.get("gameTime").and_then(Value::as_f64)).unwrap_or(0.0);
    if game_time < 90.0 {
        let _ = tx.send(TriggerEvent::now(Game::Lol, Kind::MatchStart));
    }
    let mut fails = 0;
    while !stop.load(Relaxed) {
        match get(&agent, "/eventlist") {
            Some(v) => {
                fails = 0;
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
                // Uma falha solta (o jogo travou um instante) não encerra nada. O fim da partida vem
                // do próprio jogo (GameEnd) ou do processo do jogo fechando.
                fails += 1;
                if fails >= 5 {
                    health::status("lol", "Aguardando partida (a API só existe durante a partida)");
                    return; // o laço de fora reconecta quando a API voltar
                }
            }
        }
        nap(&stop, Duration::from_millis(1000));
    }
}

