mod audio;
mod base;
mod capture;
mod clips;
mod triggers;
mod ui;

use base::{config, events};
use capture::detect;
#[cfg(windows)]
use capture::gpu;
use clips::{ring, saver};
#[cfg(windows)]
use audio::win as win_audio;
#[cfg(windows)]
use capture::win;
use triggers::{hotkey, pubg};

use config::{Config, SharedCfg};
use events::{Game, SharedGame};
use std::{sync::{atomic::{AtomicBool, Ordering::Relaxed}, mpsc, Arc, Mutex, RwLock}, thread, time::Duration};

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--replay") {
        return replay_cli(&args[2..]);
    }
    let path = config::config_path();
    let cfg0 = Config::load(&path)?;
    if args.get(1).map(String::as_str) == Some("--install-cs2-cfg") {
        // Opcional: pasta do Steam como 2º argumento.
        let roots = args.get(2).map(|p| vec![std::path::PathBuf::from(p)]).unwrap_or_else(cep::cs2::default_steam_roots);
        match cep::cs2::install_cfg(&roots, cfg0.cs2_port) {
            Ok(p) => println!("Integração do CS2 gravada em {}. Reinicie o CS2.", p.display()),
            Err(e) => eprintln!("{e}"),
        }
        return Ok(());
    }
    if args.get(1).map(String::as_str) == Some("--print-cs2-cfg") {
        print!("{}", cep::cs2::GSI_CFG.replace("{PORT}", &cfg0.cs2_port.to_string()));
        return Ok(());
    }
    if let Some(e) = cfg0.validate().first() {
        eprintln!("[config] {e} Corrija na tela de configuração.");
    }
    // Partidas que ficaram abertas porque o app fechou de repente.
    let fixed = cep::matches::recover_interrupted(&cfg0.output_dir);
    if fixed > 0 {
        println!("[partida] {fixed} partida(s) interrompida(s) marcadas como tal");
    }
    base::rawlog::set_enabled(cfg0.record_raw);
    let ui_port = cfg0.ui_port;
    let cfg: SharedCfg = Arc::new(RwLock::new(cfg0));
    let game: SharedGame = Arc::new(Mutex::new(None));
    let (tx, rx) = mpsc::channel();
    let freeze = Arc::new(AtomicBool::new(false));
    let pubg_active = Arc::new(AtomicBool::new(false));
    let (small_tx, small_rx) = mpsc::sync_channel::<pubg::Gray>(2);
    let sink = pubg::SmallSink { tx: small_tx, active: pubg_active.clone() };
    let keep = cfg.read().unwrap().buffer_secs;
    let ring: ring::SharedRing = Arc::new(Mutex::new(ring::Ring::new(keep)));

    { let (cfg, ring) = (cfg.clone(), ring.clone()); thread::spawn(move || saver::run(cfg, ring, rx)); }
    { let (cfg, game, tx, fr) = (cfg.clone(), game.clone(), tx.clone(), freeze.clone()); thread::spawn(move || hotkey::run(cfg, game, tx, fr)); }
    { let (cfg, game, tx, fr) = (cfg.clone(), game.clone(), tx.clone(), freeze.clone()); thread::spawn(move || pubg::run(cfg, game, fr, small_rx, tx)); }
    { let tx = tx.clone(); let port = cfg.read().unwrap().cs2_port; thread::spawn(move || triggers::cs2::run(port, tx)); }
    { // LoL: a API só existe durante a partida; relança quando ela cai.
        let tx = tx.clone();
        thread::spawn(move || loop { triggers::lol::run(tx.clone()); thread::sleep(Duration::from_secs(5)); });
    }
    { let (cfg, ring) = (cfg.clone(), ring.clone()); thread::spawn(move || ui::run(cfg, ring, path)); }

    let url = format!("http://127.0.0.1:{ui_port}");
    println!("Clutch Replay ativo. Configuração: {url}");
    if args.get(1).map(String::as_str) == Some("--config") {
        open_browser(&url);
    }
    let mut detector = detect::Detector::new();
    let mut stop = Arc::new(AtomicBool::new(true));
    let mut recording_pid: Option<u32> = None;
    let mut last: Option<Game> = None;
    loop {
        let detected = detector.running_game();
        let game_now = detected.map(|d| d.0);
        if game_now != last {
            println!("[detect] jogo: {:?}", game_now);
            // O jogo fechou (ou trocou): a partida dele acabou, mesmo que a API não tenha avisado.
            if let Some(prev) = last {
                let _ = tx.send(events::TriggerEvent::now(prev, events::Kind::MatchEnd));
            }
            last = game_now;
            *game.lock().unwrap() = game_now;
        }
        // A leitura de tela do PUBG só fica ativa com o PUBG aberto e o recurso ligado.
        let pubg_on = cfg.read().unwrap().pubg.enabled;
        pubg_active.store(game_now == Some(Game::Pubg) && pubg_on, Relaxed);
        base::health::status("pubg", if !pubg_on { "Desligado (ative na tela de configuração)" } else if game_now == Some(Game::Pubg) { "Lendo a tela" } else { "Aguardando o PUBG abrir" });
        // Liga a gravação quando um jogo abre e desliga quando fecha (ou troca de processo).
        match (detected, recording_pid) {
            (Some((_, pid)), None) => {
                stop = Arc::new(AtomicBool::new(false));
                recording_pid = Some(pid);
                start_recorder(&cfg, ring.clone(), stop.clone(), pid, game.clone(), tx.clone(), sink.clone());
            }
            (Some((g, pid)), Some(rec)) if pid != rec => {
                // Processo novo do mesmo jogo = o anterior fechou: fim de partida.
                let _ = tx.send(events::TriggerEvent::now(g, events::Kind::MatchEnd));
                stop.store(true, Relaxed); // reinicia no próximo ciclo com o PID novo
                recording_pid = None;
            }
            (None, Some(_)) => {
                stop.store(true, Relaxed);
                recording_pid = None;
            }
            _ => {}
        }
        thread::sleep(Duration::from_secs(2));
    }
}

fn open_browser(url: &str) {
    #[cfg(windows)]
    let _ = std::process::Command::new("cmd").args(["/C", "start", "", url]).spawn();
    #[cfg(not(windows))]
    let _ = url;
}

#[cfg(windows)]
fn start_recorder(cfg: &SharedCfg, ring: ring::SharedRing, stop: Arc<AtomicBool>, pid: u32, game: SharedGame, tx: mpsc::Sender<events::TriggerEvent>, sink: pubg::SmallSink) {
    { let (cfg, stop) = (cfg.clone(), stop.clone()); thread::spawn(move || win_audio::run_voice(cfg, game, tx, stop)); }
    { let (cfg, ring, stop) = (cfg.clone(), ring.clone(), stop.clone()); thread::spawn(move || win_audio::run(cfg, pid, ring, stop)); }
    let cfg = cfg.clone();
    thread::spawn(move || {
        while !stop.load(Relaxed) {
            // Lê a config e a GPU a cada tentativa: mudanças valem na próxima abertura do jogo.
            let c = cfg.read().unwrap().clone();
            let report = gpu::detect();
            let Some(idx) = gpu::pick(&report, &c.gpu) else {
                eprintln!("[rec] sem GPU compatível ({}). Veja a tela de configuração.", report.summary);
                thread::sleep(Duration::from_secs(10));
                continue;
            };
            let vendor = report.adapters.iter().find(|v| v.adapter.index == idx).map(|v| v.adapter.vendor).unwrap_or(gpu::Vendor::Other);
            let s = win::Settings { fps: c.fps, bitrate_bps: c.bitrate_kbps * 1000, adapter: Some(idx), vendor_kw: vendor.keyword() };
            if let Err(e) = win::run(s, ring.clone(), &stop, sink.clone()) {
                eprintln!("[rec] erro na captura: {e}; tentando de novo em 5 s");
                thread::sleep(Duration::from_secs(5));
            }
        }
    });
}

#[cfg(not(windows))]
fn start_recorder(_: &SharedCfg, _: ring::SharedRing, _: Arc<AtomicBool>, _: u32, _: SharedGame, _: mpsc::Sender<events::TriggerEvent>, _: pubg::SmallSink) {
    eprintln!("[rec] captura só existe no Windows");
}

/// `--replay <arquivo.jsonl> [--me Nome#TAG]`: mostra que eventos o CEP tira de dados crus gravados.
fn replay_cli(args: &[String]) -> anyhow::Result<()> {
    let Some(file) = args.first() else {
        anyhow::bail!("Uso: clutch-replay --replay <arquivo.jsonl> [--me Nome#TAG]   (o nome do arquivo começa com lol ou cs2)");
    };
    let me = args.iter().position(|a| a == "--me").and_then(|i| args.get(i + 1)).map(String::as_str);
    let name = std::path::Path::new(file).file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
    let source = ["lol", "cs2"].into_iter().find(|s| name.starts_with(s)).ok_or_else(|| anyhow::anyhow!("Não sei a fonte: o nome do arquivo deve começar com lol ou cs2."))?;
    let text = std::fs::read_to_string(file)?;
    let steps = cep::replay::replay(source, me, &text).map_err(anyhow::Error::msg)?;
    let mut total = 0;
    for s in &steps {
        for (k, t) in &s.events {
            total += 1;
            println!("{}  {:<14} {}", s.time, k.slug(), t.map(|t| format!("jogo {}:{:02}", (t / 60.0) as u32, (t % 60.0) as u32)).unwrap_or_default());
        }
    }
    println!("{total} evento(s) em {} linha(s) com novidade.", steps.len());
    Ok(())
}
