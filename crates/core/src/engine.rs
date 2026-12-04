//! `Engine`: liga todas as fontes de eventos, o detector de jogo, a captura e o gravador de clips.
//! A interface (a sua) só usa esta API: configuração, clip manual, avisos e biblioteca.
use crate::{
    base::{config::{Config, SharedCfg}, events::{Game, Kind, SharedGame, TriggerEvent}, health, rawlog},
    capture::detect,
    clips::{ring, saver},
    triggers::{self, hotkey, pubg},
};
use std::{
    path::PathBuf,
    sync::{atomic::{AtomicBool, Ordering::Relaxed}, mpsc, Arc, Mutex, RwLock},
    thread::{self, JoinHandle},
    time::Duration,
};

/// Avisos para a interface do aplicativo que usa o motor.
#[derive(Debug, Clone)]
pub enum Notice {
    /// Evento padronizado do CEP. `clipped`: gerou clip (passou pelos filtros).
    Event { game: Game, kind: Kind, clipped: bool },
    /// Um clip foi gravado em `path` (o `.json` com metadados fica ao lado).
    ClipSaved { game: Game, path: PathBuf, kinds: Vec<Kind> },
    /// O jogo detectado mudou (`None` = nenhum jogo aberto).
    GameChanged(Option<Game>),
}

/// Quem recebe os avisos. Roda em threads do motor: não bloqueie.
#[derive(Clone, Default)]
pub struct Observer(Option<Arc<dyn Fn(&Notice) + Send + Sync>>);

impl Observer {
    /// Entrega um aviso (não faz nada se ninguém está ouvindo).
    pub fn notify(&self, n: &Notice) {
        if let Some(f) = &self.0 {
            f(n);
        }
    }
}

/// Função que recebe os avisos do motor.
pub type NoticeFn = Arc<dyn Fn(&Notice) + Send + Sync>;

/// O motor em execução. Veja a documentação da crate para o uso básico.
pub struct Engine {
    cfg: SharedCfg,
    path: PathBuf,
    ring: ring::SharedRing,
    tx: mpsc::Sender<TriggerEvent>,
    game: SharedGame,
    shutdown: Arc<AtomicBool>,
    supervisor: Mutex<Option<JoinHandle<()>>>,
}

impl Engine {
    /// Liga tudo. `path` é onde a configuração é salva por [`Engine::set_config`].
    /// Marca como interrompidas as partidas que ficaram abertas por queda do app.
    pub fn start(cfg0: Config, path: PathBuf, on_notice: Option<NoticeFn>) -> Engine {
        let obs = Observer(on_notice);
        let fixed = cep::matches::recover_interrupted(&cfg0.output_dir);
        if fixed > 0 {
            println!("[partida] {fixed} partida(s) interrompida(s) marcadas como tal");
        }
        rawlog::set_enabled(cfg0.record_raw);
        let keep = cfg0.buffer_secs;
        let cs2_port = cfg0.cs2_port;
        let cfg: SharedCfg = Arc::new(RwLock::new(cfg0));
        let game: SharedGame = Arc::new(Mutex::new(None));
        let (tx, rx) = mpsc::channel();
        let freeze = Arc::new(AtomicBool::new(false));
        let pubg_active = Arc::new(AtomicBool::new(false));
        let (small_tx, small_rx) = mpsc::sync_channel::<pubg::Gray>(2);
        let sink = pubg::SmallSink { tx: small_tx, active: pubg_active.clone() };
        let ring: ring::SharedRing = Arc::new(Mutex::new(ring::Ring::new(keep)));
        let shutdown = Arc::new(AtomicBool::new(false));

        { let (cfg, ring, obs) = (cfg.clone(), ring.clone(), obs.clone()); thread::spawn(move || saver::run(cfg, ring, rx, obs)); }
        { let (cfg, game, tx, fr) = (cfg.clone(), game.clone(), tx.clone(), freeze.clone()); thread::spawn(move || hotkey::run(cfg, game, tx, fr)); }
        { let (cfg, game, tx, fr) = (cfg.clone(), game.clone(), tx.clone(), freeze.clone()); thread::spawn(move || pubg::run(cfg, game, fr, small_rx, tx)); }
        { let tx = tx.clone(); thread::spawn(move || triggers::cs2::run(cs2_port, tx)); }
        { // LoL: a API só existe durante a partida; relança quando ela cai.
            let tx = tx.clone();
            thread::spawn(move || loop { triggers::lol::run(tx.clone()); thread::sleep(Duration::from_secs(5)); });
        }

        let sup = {
            let (cfg, game, tx, ring, sd) = (cfg.clone(), game.clone(), tx.clone(), ring.clone(), shutdown.clone());
            thread::spawn(move || supervise(cfg, game, tx, ring, sink, pubg_active, sd, obs))
        };
        Engine { cfg, path, ring, tx, game, shutdown, supervisor: Mutex::new(Some(sup)) }
    }

    /// Cópia da configuração atual.
    pub fn config(&self) -> Config {
        self.cfg.read().unwrap().clone()
    }

    /// Configuração compartilhada (para quem precisa do `Arc`, como o servidor da nossa tela).
    pub fn shared_config(&self) -> SharedCfg {
        self.cfg.clone()
    }

    /// Buffer em RAM compartilhado.
    pub fn shared_ring(&self) -> ring::SharedRing {
        self.ring.clone()
    }

    /// Caminho do arquivo de configuração.
    pub fn config_path(&self) -> &std::path::Path {
        &self.path
    }

    /// Valida, aplica e salva a configuração. Devolve os problemas encontrados (nada muda se houver).
    pub fn set_config(&self, new: Config) -> Result<(), Vec<String>> {
        let errs = new.validate();
        if !errs.is_empty() {
            return Err(errs);
        }
        rawlog::set_enabled(new.record_raw);
        new.save(&self.path).map_err(|e| vec![e.to_string()])?;
        *self.cfg.write().unwrap() = new;
        Ok(())
    }

    /// Pede um clip manual agora (usa os tempos "manual" da configuração).
    pub fn clip_now(&self) {
        let g = self.game.lock().unwrap().unwrap_or(Game::Manual);
        let _ = self.tx.send(TriggerEvent::now(g, Kind::Manual));
    }

    /// Jogo detectado no momento.
    pub fn current_game(&self) -> Option<Game> {
        *self.game.lock().unwrap()
    }

    /// Estado de cada fonte de eventos (JSON, o mesmo que a nossa tela mostra).
    pub fn sources(&self) -> Vec<serde_json::Value> {
        health::snapshot()
    }

    /// Para a gravação e o supervisor. Os leitores de eventos terminam junto com o processo.
    pub fn shutdown(&self) {
        self.shutdown.store(true, Relaxed);
    }

    /// Bloqueia até `shutdown()`.
    pub fn wait(&self) {
        if let Some(h) = self.supervisor.lock().unwrap().take() {
            let _ = h.join();
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn supervise(cfg: SharedCfg, game: SharedGame, tx: mpsc::Sender<TriggerEvent>, ring: ring::SharedRing, sink: pubg::SmallSink, pubg_active: Arc<AtomicBool>, shutdown: Arc<AtomicBool>, obs: Observer) {
    let mut detector = detect::Detector::new();
    let mut stop = Arc::new(AtomicBool::new(true));
    let mut recording_pid: Option<u32> = None;
    let mut last: Option<Game> = None;
    while !shutdown.load(Relaxed) {
        let detected = detector.running_game();
        let game_now = detected.map(|d| d.0);
        if game_now != last {
            println!("[detect] jogo: {:?}", game_now);
            // O jogo fechou (ou trocou): a partida dele acabou, mesmo que a API não tenha avisado.
            if let Some(prev) = last {
                let _ = tx.send(TriggerEvent::now(prev, Kind::MatchEnd));
            }
            last = game_now;
            *game.lock().unwrap() = game_now;
            obs.notify(&Notice::GameChanged(game_now));
        }
        // A leitura de tela do PUBG só fica ativa com o PUBG aberto e o recurso ligado.
        let pubg_on = cfg.read().unwrap().pubg.enabled;
        pubg_active.store(game_now == Some(Game::Pubg) && pubg_on, Relaxed);
        health::status("pubg", if !pubg_on { "Desligado (ative na tela de configuração)" } else if game_now == Some(Game::Pubg) { "Lendo a tela" } else { "Aguardando o PUBG abrir" });
        // Liga a gravação quando um jogo abre e desliga quando fecha (ou troca de processo).
        match (detected, recording_pid) {
            (Some((_, pid)), None) => {
                stop = Arc::new(AtomicBool::new(false));
                recording_pid = Some(pid);
                start_recorder(&cfg, ring.clone(), stop.clone(), pid, game.clone(), tx.clone(), sink.clone());
            }
            (Some((g, pid)), Some(rec)) if pid != rec => {
                // Processo novo do mesmo jogo = o anterior fechou: fim de partida.
                let _ = tx.send(TriggerEvent::now(g, Kind::MatchEnd));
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
    stop.store(true, Relaxed);
}

#[cfg(windows)]
fn start_recorder(cfg: &SharedCfg, ring: ring::SharedRing, stop: Arc<AtomicBool>, pid: u32, game: SharedGame, tx: mpsc::Sender<TriggerEvent>, sink: pubg::SmallSink) {
    use crate::{audio::win as win_audio, capture::{gpu, win}};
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
fn start_recorder(_: &SharedCfg, _: ring::SharedRing, _: Arc<AtomicBool>, _: u32, _: SharedGame, _: mpsc::Sender<TriggerEvent>, _: pubg::SmallSink) {
    eprintln!("[rec] captura só existe no Windows");
}
