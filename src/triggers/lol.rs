//! LoL via Live Client Data API (https://127.0.0.1:2999), exposta pelo
//! próprio cliente durante a partida. Certificado autoassinado, só localhost.
use crate::base::events::{Game, Kind, TriggerEvent};
use serde_json::Value;
use std::{sync::mpsc::Sender, thread::sleep, time::Duration};

const BASE: &str = "https://127.0.0.1:2999/liveclientdata";

pub struct LolTracker {
    me: String,
    next_id: i64,
}

impl LolTracker {
    pub fn new(me: &str) -> Self {
        // activeplayername pode vir como "Nome#TAG"; os eventos usam só o nome.
        Self { me: me.split('#').next().unwrap_or(me).to_string(), next_id: 0 }
    }

    fn is_me(&self, name: Option<&str>) -> bool {
        name.map(|n| n.split('#').next().unwrap_or(n) == self.me).unwrap_or(false)
    }

    /// Só os tipos (usado nos testes).
    #[cfg(test)]
    pub fn feed(&mut self, list: &Value) -> Vec<Kind> {
        self.feed_timed(list).into_iter().map(|(k, _)| k).collect()
    }

    /// Recebe o JSON de /eventlist e devolve os eventos novos relevantes,
    /// cada um com o `EventTime` (segundos de jogo) em que o jogo o registrou.
    pub fn feed_timed(&mut self, list: &Value) -> Vec<(Kind, Option<f64>)> {
        let mut out: Vec<(Kind, Option<f64>)> = vec![];
        let Some(events) = list.get("Events").and_then(Value::as_array) else { return out };
        for e in events {
            let id = e.get("EventID").and_then(Value::as_i64).unwrap_or(-1);
            if id < self.next_id {
                continue;
            }
            self.next_id = id + 1;
            let killer = e.get("KillerName").and_then(Value::as_str);
            let time = e.get("EventTime").and_then(Value::as_f64);
            let mut ks: Vec<Kind> = vec![];
            match e.get("EventName").and_then(Value::as_str) {
                Some("ChampionKill") => {
                    let assisted = e.get("Assisters").and_then(Value::as_array)
                        .is_some_and(|a| a.iter().any(|n| self.is_me(n.as_str())));
                    if self.is_me(killer) {
                        ks.push(Kind::Kill);
                    } else if assisted {
                        ks.push(Kind::Assist);
                    } else if self.is_me(e.get("VictimName").and_then(Value::as_str)) {
                        ks.push(Kind::Death);
                    }
                }
                Some("Multikill") if self.is_me(killer) => {
                    let n = e.get("KillStreak").and_then(Value::as_i64).unwrap_or(2);
                    ks.push(Kind::MultiKill(n.clamp(2, 5) as u8));
                }
                Some("FirstBlood") if self.is_me(e.get("Recipient").and_then(Value::as_str)) => ks.push(Kind::FirstBlood),
                Some("Ace") if self.is_me(e.get("Acer").and_then(Value::as_str)) => ks.push(Kind::Ace),
                Some("GameEnd") => match e.get("Result").and_then(Value::as_str) {
                    Some("Win") => ks.extend([Kind::Victory, Kind::MatchEnd]),
                    Some("Lose") => ks.extend([Kind::Defeat, Kind::MatchEnd]),
                    _ => ks.push(Kind::MatchEnd),
                },
                Some("DragonKill") | Some("BaronKill") | Some("HeraldKill") | Some("TurretKilled") | Some("InhibKilled") if self.is_me(killer) => {
                    ks.push(Kind::Objective)
                }
                _ => {}
            }
            out.extend(ks.into_iter().map(|k| (k, time)));
        }
        out
    }
}

fn get(agent: &ureq::Agent, path: &str) -> Option<Value> {
    agent.get(format!("{BASE}{path}")).call().ok()?.body_mut().read_json().ok()
}

pub fn run(tx: Sender<TriggerEvent>) {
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
                let _ = tx.send(TriggerEvent::now(Game::Lol, Kind::MatchEnd));
                return; // partida acabou: o supervisor reinicia quando voltar
            }
        }
        sleep(Duration::from_millis(1000));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn kills_multikill_objectives_only_mine() {
        let mut t = LolTracker::new("Eu#BR1");
        let list = json!({"Events": [
            {"EventID":0,"EventName":"GameStart"},
            {"EventID":1,"EventName":"ChampionKill","KillerName":"Eu","VictimName":"X"},
            {"EventID":2,"EventName":"ChampionKill","KillerName":"Outro","VictimName":"Y"},
            {"EventID":3,"EventName":"Multikill","KillerName":"Eu","KillStreak":3},
            {"EventID":4,"EventName":"BaronKill","KillerName":"Eu"},
            {"EventID":5,"EventName":"DragonKill","KillerName":"Outro"},
        ]});
        assert_eq!(t.feed(&list), vec![Kind::Kill, Kind::MultiKill(3), Kind::Objective]);
        assert!(t.feed(&list).is_empty(), "não repete eventos já vistos");
    }

    #[test]
    fn first_blood_ace_and_game_end() {
        let mut t = LolTracker::new("Eu");
        let list = json!({"Events":[
            {"EventID":0,"EventName":"FirstBlood","Recipient":"Eu"},
            {"EventID":1,"EventName":"FirstBlood","Recipient":"Outro"},
            {"EventID":2,"EventName":"Ace","Acer":"Eu","AcingTeam":"ORDER"},
            {"EventID":3,"EventName":"Ace","Acer":"Outro"},
            {"EventID":4,"EventName":"GameEnd","Result":"Win"},
        ]});
        assert_eq!(t.feed(&list), vec![Kind::FirstBlood, Kind::Ace, Kind::Victory, Kind::MatchEnd]);
        let mut t = LolTracker::new("Eu");
        let list = json!({"Events":[{"EventID":0,"EventName":"GameEnd","Result":"Lose"}]});
        assert_eq!(t.feed(&list), vec![Kind::Defeat, Kind::MatchEnd]);
    }

    #[test]
    fn events_carry_game_time() {
        let mut t = LolTracker::new("Eu");
        let list = json!({"Events":[
            {"EventID":0,"EventName":"ChampionKill","KillerName":"Eu","VictimName":"X","EventTime":312.4},
            {"EventID":1,"EventName":"GameEnd","Result":"Win","EventTime":1800.0},
        ]});
        assert_eq!(t.feed_timed(&list), vec![
            (Kind::Kill, Some(312.4)), (Kind::Victory, Some(1800.0)), (Kind::MatchEnd, Some(1800.0))]);
    }

    #[test]
    fn death_assist_and_structures() {
        let mut t = LolTracker::new("Eu");
        let list = json!({"Events":[
            {"EventID":0,"EventName":"ChampionKill","KillerName":"A","VictimName":"Eu","Assisters":[]},
            {"EventID":1,"EventName":"ChampionKill","KillerName":"Aliado","VictimName":"B","Assisters":["Eu"]},
            {"EventID":2,"EventName":"ChampionKill","KillerName":"Aliado","VictimName":"C","Assisters":["Outro"]},
            {"EventID":3,"EventName":"TurretKilled","KillerName":"Eu"},
            {"EventID":4,"EventName":"InhibKilled","KillerName":"Outro"},
        ]});
        assert_eq!(t.feed(&list), vec![Kind::Death, Kind::Assist, Kind::Objective]);
    }
}
