//! LoL via Live Client Data API (https://127.0.0.1:2999), exposta pelo
//! próprio cliente durante a partida. Certificado autoassinado, só localhost.
use crate::base::events::{Game, Kind, TriggerEvent};
use cep::lol::LolTracker;
use serde_json::Value;
use std::{sync::{atomic::{AtomicBool, Ordering::Relaxed}, mpsc::Sender, Arc}, time::{Duration, Instant}};

const BASE: &str = "https://127.0.0.1:2999/liveclientdata";

fn fetch(agent: &ureq::Agent, path: &str) -> Result<Value, ureq::Error> {
    agent.get(format!("{BASE}{path}")).call()?.body_mut().read_json()
}

fn get(agent: &ureq::Agent, path: &str) -> Option<Value> {
    fetch(agent, path).ok()
}

fn game_time(agent: &ureq::Agent) -> Option<f64> {
    get(agent, "/gamestats").and_then(|g| g.get("gameTime").and_then(Value::as_f64))
}

/// Relógio do jogo na última conexão: distingue partida nova de reconexão na mesma.
static LAST_CLOCK: std::sync::Mutex<Option<f64>> = std::sync::Mutex::new(None);

/// Partida nova = relógio no começo e menor que o visto antes. Sem relógio não dá para saber,
/// então não é (a primeira ação abre a partida).
fn is_new_match(now: Option<f64>, last: Option<f64>) -> bool {
    now.is_some_and(|n| n < 90.0 && last.is_none_or(|l| n < l))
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
    // Só conta como conectado quando a lista de eventos responde: sem ela não há o que ler, e
    // reconectar repetidamente abriria uma "partida nova" a cada tentativa.
    let mut reported = false;
    let (me, first_list) = loop {
        if stop.load(Relaxed) {
            return;
        }
        if let Some(Value::String(n)) = get(&agent, "/activeplayername") {
            match fetch(&agent, "/eventdata") {
                Ok(list) => break (n, list),
                Err(e) => {
                    health::status("lol", "A partida respondeu, mas a lista de eventos não");
                    if !std::mem::replace(&mut reported, true) {
                        crate::clog!("[lol] /eventdata falhou: {e}");
                    }
                }
            }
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
    let _ = t.feed_timed(&first_list);
    let now = game_time(&agent);
    let last = {
        let mut clock = LAST_CLOCK.lock().unwrap();
        let last = *clock;
        *clock = now.or(last);
        last
    };
    if is_new_match(now, last) {
        let _ = tx.send(TriggerEvent::now(Game::Lol, Kind::MatchStart));
    }
    let mut fails = 0;
    while !stop.load(Relaxed) {
        match get(&agent, "/eventdata") {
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
                    let now_game = game_time(&agent);
                    if let Some(n) = now_game {
                        *LAST_CLOCK.lock().unwrap() = Some(n);
                    }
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


#[cfg(test)]
mod tests {
    use super::is_new_match;

    #[test]
    fn reconnecting_does_not_open_a_new_match() {
        assert!(is_new_match(Some(3.0), None), "primeira conexão no começo");
        assert!(!is_new_match(Some(12.0), Some(3.0)), "reconexão nos primeiros segundos");
        assert!(!is_new_match(None, None), "sem relógio não inventa partida");
        assert!(!is_new_match(Some(600.0), None), "app aberto no meio");
        assert!(is_new_match(Some(5.0), Some(1800.0)), "partida seguinte");
    }
}
