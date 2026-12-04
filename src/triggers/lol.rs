//! LoL via Live Client Data API (https://127.0.0.1:2999), exposta pelo
//! próprio cliente durante a partida. Certificado autoassinado, só localhost.
use crate::events::{Game, Kind, TriggerEvent};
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

    /// Recebe o JSON de /eventlist e devolve os eventos novos relevantes.
    pub fn feed(&mut self, list: &Value) -> Vec<Kind> {
        let mut out = vec![];
        let Some(events) = list.get("Events").and_then(Value::as_array) else { return out };
        for e in events {
            let id = e.get("EventID").and_then(Value::as_i64).unwrap_or(-1);
            if id < self.next_id {
                continue;
            }
            self.next_id = id + 1;
            let killer = e.get("KillerName").and_then(Value::as_str);
            match e.get("EventName").and_then(Value::as_str) {
                Some("ChampionKill") => {
                    let assisted = e.get("Assisters").and_then(Value::as_array)
                        .is_some_and(|a| a.iter().any(|n| self.is_me(n.as_str())));
                    if self.is_me(killer) {
                        out.push(Kind::Kill);
                    } else if assisted {
                        out.push(Kind::Assist);
                    } else if self.is_me(e.get("VictimName").and_then(Value::as_str)) {
                        out.push(Kind::Death);
                    }
                }
                Some("Multikill") if self.is_me(killer) => {
                    let n = e.get("KillStreak").and_then(Value::as_i64).unwrap_or(2);
                    out.push(Kind::MultiKill(n.clamp(2, 5) as u8));
                }
                Some("FirstBlood") if self.is_me(e.get("Recipient").and_then(Value::as_str)) => out.push(Kind::FirstBlood),
                Some("Ace") if self.is_me(e.get("Acer").and_then(Value::as_str)) => out.push(Kind::Ace),
                Some("GameEnd") => match e.get("Result").and_then(Value::as_str) {
                    Some("Win") => out.extend([Kind::Victory, Kind::MatchEnd]),
                    Some("Lose") => out.extend([Kind::Defeat, Kind::MatchEnd]),
                    _ => out.push(Kind::MatchEnd),
                },
                Some("DragonKill") | Some("BaronKill") | Some("HeraldKill") | Some("TurretKilled") | Some("InhibKilled") if self.is_me(killer) => {
                    out.push(Kind::Objective)
                }
                _ => {}
            }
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
    let _ = tx.send(TriggerEvent::now(Game::Lol, Kind::MatchStart));
    loop {
        match get(&agent, "/eventlist") {
            Some(v) => {
                for k in t.feed(&v) {
                    let _ = tx.send(TriggerEvent::now(Game::Lol, k));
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
