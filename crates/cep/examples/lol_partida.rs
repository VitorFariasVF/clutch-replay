//! Exemplo: uma partida de LoL (JSON de exemplo) vira eventos, partida, pasta e timeline.
//! Rode com: cargo run -p clutch-cep --example lol_partida
use cep::{files::append_timeline, lol::LolTracker, matches::Matches, set_info, Game, Kind, TriggerEvent};
use serde_json::json;
use std::time::{Duration, Instant};

fn main() {
    let dia = std::env::temp_dir().join("cep-exemplo").join("LoL");
    let mut partidas = Matches::default();
    let mut lol = LolTracker::new("Eu#BR1");
    let t0 = Instant::now();
    let agora = chrono::Local::now();

    // 1. A fonte avisa que a partida começou (dados soltos vão antes).
    set_info(Game::Lol, "champion", "Ahri");
    let inicio = TriggerEvent::now(Game::Lol, Kind::MatchStart).at(t0);
    partidas.handle(true, &dia, &inicio, agora);

    // 2. A API devolve o eventlist; o tracker traduz para eventos.
    let lista = json!({"Events": [
        {"EventID": 0, "EventName": "FirstBlood", "Recipient": "Eu", "EventTime": 190.0},
        {"EventID": 1, "EventName": "ChampionKill", "KillerName": "Eu", "VictimName": "X", "EventTime": 190.0},
        {"EventID": 2, "EventName": "GameEnd", "Result": "Win", "EventTime": 1500.0},
    ]});
    for (kind, tempo) in lol.feed_timed(&lista) {
        let ev = TriggerEvent::now(Game::Lol, kind)
            .at(t0 + Duration::from_secs_f64(tempo.unwrap_or(0.0)))
            .clock(tempo.unwrap_or(0.0) as f32);
        let partida = partidas.handle(true, &dia, &ev, agora);
        if !matches!(kind, Kind::MatchStart | Kind::MatchEnd) {
            append_timeline(&dia, &ev, true, partida.as_ref()); // fronteiras não entram na timeline
        }
        println!("{:>8} -> {:?}", kind.slug(), partida.map(|p| (p.id, p.t)));
    }
    println!("arquivos em {}", dia.display());
}
