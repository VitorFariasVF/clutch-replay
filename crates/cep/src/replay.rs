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
