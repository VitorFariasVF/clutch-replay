//! Reprodução de dados crus: lê um arquivo `.jsonl` gravado pelo app (uma linha
//! `{"t": hora, "data": <JSON da fonte>}`) e mostra que eventos o CEP tira dele.
//! Serve para conferir partidas reais sem abrir o jogo e para criar testes.
use crate::{cs2::Cs2Tracker, event::Kind, lol::LolTracker};
use serde_json::Value;

/// Eventos tirados de uma linha do arquivo.
#[derive(Debug, Clone, PartialEq)]
pub struct Step {
    /// Hora da gravação (campo `t`).
    pub time: String,
    /// Tipo, e o `EventTime` do jogo quando a fonte informa (LoL).
    pub events: Vec<(Kind, Option<f64>)>,
}

/// `source`: `"lol"` ou `"cs2"`. `me`: nome do jogador (obrigatório no LoL, que não grava isso).
pub fn replay(source: &str, me: Option<&str>, jsonl: &str) -> Result<Vec<Step>, String> {
    enum T {
        Lol(LolTracker),
        Cs2(Cs2Tracker),
    }
    let mut t = match source {
        "lol" => T::Lol(LolTracker::new(me.ok_or("No LoL informe o nome do jogador (--me Nome#TAG).")?)),
        "cs2" => T::Cs2(Cs2Tracker::default()),
        other => return Err(format!("Fonte desconhecida: {other} (use lol ou cs2).")),
    };
    let mut out = vec![];
    for (i, line) in jsonl.lines().enumerate().filter(|(_, l)| !l.trim().is_empty()) {
        let v: Value = serde_json::from_str(line).map_err(|e| format!("linha {}: JSON inválido ({e})", i + 1))?;
        let data = v.get("data").ok_or_else(|| format!("linha {}: sem o campo data", i + 1))?;
        let events = match &mut t {
            T::Lol(l) => l.feed_timed(data),
            T::Cs2(c) => c.feed(data).into_iter().map(|k| (k, None)).collect(),
        };
        if !events.is_empty() {
            out.push(Step { time: v["t"].as_str().unwrap_or("").to_string(), events });
        }
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replays_lol_and_cs2_files() {
        let lol = r#"{"t":"2026-12-04T14:00:01-03:00","data":{"Events":[{"EventID":0,"EventName":"GameStart"}]}}
{"t":"2026-12-04T14:03:10-03:00","data":{"Events":[{"EventID":0,"EventName":"GameStart"},{"EventID":1,"EventName":"ChampionKill","KillerName":"Eu","VictimName":"X","EventTime":190.5}]}}
"#;
        let s = replay("lol", Some("Eu#BR1"), lol).unwrap();
        assert_eq!(s.len(), 1);
        assert_eq!(s[0].events, vec![(Kind::Kill, Some(190.5))]);
        assert!(replay("lol", None, lol).is_err());

        let cs2 = r#"{"t":"a","data":{"provider":{"steamid":"1"},"map":{"name":"de_x","phase":"live"},"player":{"steamid":"1","match_stats":{"kills":0}}}}
{"t":"b","data":{"provider":{"steamid":"1"},"map":{"name":"de_x","phase":"live"},"player":{"steamid":"1","match_stats":{"kills":1}}}}
"#;
        let s = replay("cs2", None, cs2).unwrap();
        assert_eq!(s.iter().flat_map(|x| x.events.iter().map(|e| e.0)).collect::<Vec<_>>(), vec![Kind::MatchStart, Kind::Kill]);
        assert!(replay("lol", Some("Eu"), "lixo").unwrap_err().contains("linha 1"));
        assert!(replay("pubg", None, "").is_err());
    }
}

/// Testes com dados quebrados: o CEP lê JSON de fora (APIs de jogos, arquivos), então
/// nenhuma entrada pode derrubar o app.
#[cfg(test)]
mod robustez {
    use super::*;
    use serde_json::{json, Value};

    struct Lcg(u64);
    impl Lcg {
        fn next(&mut self) -> u64 {
            self.0 = self.0.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            self.0 >> 33
        }
        fn pick<'a>(&mut self, v: &[&'a str]) -> &'a str {
            v[self.next() as usize % v.len()]
        }
        /// JSON aleatório que usa os nomes de campo que os trackers procuram.
        fn value(&mut self, depth: u32) -> Value {
            const KEYS: [&str; 22] = ["Events", "EventID", "EventName", "KillerName", "VictimName", "Assisters", "KillStreak", "EventTime", "Result",
                "Recipient", "Acer", "map", "name", "phase", "round", "player", "provider", "steamid", "match_stats", "kills", "state", "round_kills"];
            const NAMES: [&str; 9] = ["ChampionKill", "Multikill", "FirstBlood", "Ace", "GameEnd", "DragonKill", "TurretKilled", "warmup", "gameover"];
            match self.next() % 9 {
                0 => Value::Null,
                1 => json!(self.next() as i64 - (1 << 30)),
                2 => json!(u64::MAX - self.next() % 3),
                3 => json!(i64::MIN + (self.next() % 3) as i64),
                4 => json!(self.next() as f64 / 7.0 - 1e9),
                5 => json!(self.pick(&NAMES)),
                6 => json!(self.next() % 2 == 0),
                7 if depth < 4 => Value::Array((0..self.next() % 4).map(|_| self.value(depth + 1)).collect()),
                _ if depth < 4 => {
                    let mut m = serde_json::Map::new();
                    for _ in 0..self.next() % 6 {
                        m.insert(self.pick(&KEYS).to_string(), self.value(depth + 1));
                    }
                    Value::Object(m)
                }
                _ => json!("x"),
            }
        }
    }

    #[test]
    fn random_json_never_panics() {
        let mut g = Lcg(42);
        let mut lol = LolTracker::new("Eu#BR1");
        let mut cs2 = Cs2Tracker::default();
        for _ in 0..20_000 {
            let v = g.value(0);
            let _ = lol.feed_timed(&v);
            let _ = cs2.feed(&v);
        }
    }

    #[test]
    fn hostile_but_well_formed_payloads() {
        let mut cs2 = Cs2Tracker::default();
        for round in [json!(65535u64), json!(u64::MAX), json!(-1), json!("3"), json!(null)] {
            let _ = cs2.feed(&json!({"provider":{"steamid":"1"},"map":{"name":"m","phase":"live","round":round},
                "player":{"steamid":"1","match_stats":{"kills":i64::MAX,"deaths":i64::MIN,"assists":0},"state":{"round_kills":i64::MAX}}}));
            let _ = cs2.feed(&json!({"provider":{"steamid":"1"},"player":{"steamid":"1","match_stats":{"kills":0,"deaths":0}}}));
        }
        let mut lol = LolTracker::new("Eu");
        let list = json!({"Events":[
            {"EventID":i64::MAX,"EventName":"Multikill","KillerName":"Eu","KillStreak":i64::MAX},
            {"EventID":-5,"EventName":"ChampionKill","KillerName":"Eu"},
            {"EventID":"7","EventName":"ChampionKill","KillerName":"Eu"},
            {"EventName":"GameEnd","Result":null},
            {"EventID":1,"EventName":null},
            "texto solto", 42, null
        ]});
        let _ = lol.feed_timed(&list);
        let _ = lol.feed_timed(&json!({"Events":"não é lista"}));
        let _ = lol.feed_timed(&json!([]));
    }

    #[test]
    fn replay_survives_garbage_lines() {
        let txt = "\n\n{\"t\":1,\"data\":null}\n{\"data\":{\"Events\":[]}}\n{\"t\":\"x\"}\n";
        assert!(replay("lol", Some("Eu"), txt).is_err(), "linha sem data é erro claro, não pânico");
        let ok = "{\"t\":1,\"data\":null}\n{\"data\":[1,2,3]}\n";
        assert_eq!(replay("cs2", None, ok).unwrap(), vec![]);
    }
}
