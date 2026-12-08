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
    /// Começou uma partida (o jogo avisou, ou a primeira ação foi vista, como no PUBG).
    MatchStarted { game: Game },
    /// Um clip pedido por você (tecla ou voz) foi aceito e está sendo gravado.
    ClipSaving { game: Game },
    /// A partida acabou. `clips` são os nomes dos arquivos gravados nela, na ordem.
    MatchEnded { game: Game, clips: Vec<String> },
    /// O jogo detectado mudou (`None` = nenhum jogo aberto).
    GameChanged(Option<Game>),
}

/// Quem recebe os avisos. Roda em threads do motor: não bloqueie.
#[derive(Clone, Default)]
pub struct Observer(Option<Arc<dyn Fn(&Notice) + Send + Sync>>);

impl Observer {
    /// Observador que chama `f` (útil em testes).
    pub fn from_fn(f: NoticeFn) -> Self {
        Observer(Some(f))
    }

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
    pub(crate) cfg: SharedCfg,
    pub(crate) path: PathBuf,
    pub(crate) ring: ring::SharedRing,
    tx: mpsc::Sender<TriggerEvent>,
    game: SharedGame,
    /// Há uma partida marcada à mão aberta (jogo sem reconhecimento).
    match_open: Arc<AtomicBool>,
    shutdown: Arc<AtomicBool>,
    threads: Mutex<Vec<JoinHandle<()>>>,
    pub(crate) gpu: Mutex<Option<crate::capture::gpu::Report>>,
    toast_tx: Mutex<mpsc::Sender<crate::overlay::Toast>>,
}

impl Engine {
    /// Liga tudo. `path` é o arquivo de configuração; a pasta dele passa a guardar também os dados
    /// de voz, PUBG e dados crus (veja [`crate::base::config::set_data_dir`]).
    /// Marca como interrompidas as partidas que ficaram abertas por queda do app.
    pub fn start(cfg0: Config, path: PathBuf, on_notice: Option<NoticeFn>) -> Engine {
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            crate::base::config::set_data_dir(dir);
        }
        let fixed = cep::matches::recover_interrupted(&cfg0.output_dir);
        if fixed > 0 {
            crate::clog!("[partida] {fixed} partida(s) interrompida(s) marcadas como tal");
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
        let match_open = Arc::new(AtomicBool::new(false));

        // Avisos na tela: a janela fica numa thread; os avisos do motor viram textos e entram no canal.
        let (toast_tx, overlay_thread) = crate::overlay::spawn(cfg.clone(), shutdown.clone());
        crate::clog!("[motor] Clutch Replay {} iniciado; dados em {}", env!("CARGO_PKG_VERSION"), path.parent().map(|p| p.display().to_string()).unwrap_or_default());
        let obs = {
            let (cfg, toast_tx) = (cfg.clone(), Mutex::new(toast_tx.clone()));
            Observer(Some(Arc::new(move |n: &Notice| {
                if matches!(n, Notice::ClipSaved { .. }) {
                    {
                        let o = cfg.read().unwrap().overlay.clone();
                        crate::overlay::play_saved(&o.clip_sound, o.volume);
                    }
                }
                if let Some(t) = crate::overlay::toast_for(n, &cfg.read().unwrap()) {
                    let _ = toast_tx.lock().unwrap().send(t);
                }
                if let Some(f) = &on_notice {
                    f(n);
                }
            })))
        };

        let sd = || shutdown.clone();
        let mut threads: Vec<JoinHandle<()>> = vec![overlay_thread];
        { let (cfg, ring, obs, sd, mo) = (cfg.clone(), ring.clone(), obs.clone(), sd(), match_open.clone()); threads.push(thread::spawn(move || saver::run(cfg, ring, rx, obs, sd, mo))); }
        { let (cfg, game, tx, fr, sd, mo) = (cfg.clone(), game.clone(), tx.clone(), freeze.clone(), sd(), match_open.clone()); threads.push(thread::spawn(move || hotkey::run(cfg, game, tx, fr, sd, mo))); }
        { let (cfg, game, tx, fr, sd) = (cfg.clone(), game.clone(), tx.clone(), freeze.clone(), sd()); threads.push(thread::spawn(move || pubg::run(cfg, game, fr, small_rx, tx, sd))); }
        { let (tx, sd, cfg_cs2) = (tx.clone(), sd(), cfg.clone()); threads.push(thread::spawn(move || triggers::cs2::run(cs2_port, tx, sd, cfg_cs2))); }
        { let sd = sd(); threads.push(thread::spawn(move || triggers::pubg_log::run(sd))); }
        { // LoL: a API só existe durante a partida; relança quando ela cai.
            let (tx, sd) = (tx.clone(), sd());
            threads.push(thread::spawn(move || {
                while !sd.load(Relaxed) {
                    triggers::lol::run(tx.clone(), sd.clone());
                    triggers::lol::nap(&sd, Duration::from_secs(5));
                }
            }));
        }
        {
            let (cfg, game, tx, ring, sd) = (cfg.clone(), game.clone(), tx.clone(), ring.clone(), sd());
            threads.push(thread::spawn(move || supervise(cfg, game, tx, ring, sink, pubg_active, sd, obs)));
        }
        Engine { cfg, path, ring, tx, game, match_open, shutdown, threads: Mutex::new(threads), gpu: Mutex::new(None), toast_tx: Mutex::new(toast_tx) }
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

    /// Pede um clip manual agora (usa os tempos "manual" da configuração).
    pub fn clip_now(&self) {
        let g = self.game.lock().unwrap().unwrap_or(Game::Manual);
        let _ = self.tx.send(TriggerEvent::now(g, Kind::Manual));
    }

    /// `Some(aberta)` quando o jogo atual não tem reconhecimento (partida marcada à mão).
    pub fn manual_match(&self) -> Option<bool> {
        matches!(self.current_game(), Some(Game::Other(_))).then(|| self.match_open.load(Relaxed))
    }

    /// Marca o início ou o fim da partida num jogo sem reconhecimento.
    pub fn toggle_match(&self) {
        hotkey::toggle_match(&self.game, &self.tx, &self.match_open);
    }

    /// Toca o som de "clip salvo" escolhido na configuração (botão de teste).
    pub fn test_clip_sound(&self) {
        let o = self.config().overlay;
        crate::overlay::play_saved(&o.clip_sound, o.volume);
    }

    /// Mostra um aviso de teste com a configuração atual (posição, tamanho, tempo).
    pub fn overlay_test(&self) {
        let _ = self.toast_tx.lock().unwrap().send(crate::overlay::sample());
    }

    /// Jogo detectado no momento.
    pub fn current_game(&self) -> Option<Game> {
        *self.game.lock().unwrap()
    }

    /// Estado de cada fonte de eventos (JSON, o mesmo que a nossa tela mostra).
    pub fn sources(&self) -> Vec<serde_json::Value> {
        health::snapshot()
    }

    /// Para tudo (leitores de eventos, tecla, voz, captura, áudio e gravador de clips) e espera
    /// cada thread terminar, o que leva no máximo alguns segundos. Um clip pendente é gravado antes.
    /// Depois disso o motor não faz mais nada; para religar, crie outro com [`Engine::start`].
    /// Pode ser chamado mais de uma vez.
    pub fn shutdown(&self) {
        self.shutdown.store(true, Relaxed);
        self.wait();
    }

    /// Bloqueia até todas as threads terminarem (ou seja, até alguém chamar `shutdown()`).
    pub fn wait(&self) {
        let hs: Vec<_> = self.threads.lock().unwrap().drain(..).collect();
        for h in hs {
            let _ = h.join();
        }
    }
}

impl Drop for Engine {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[allow(clippy::too_many_arguments)]
fn supervise(cfg: SharedCfg, game: SharedGame, tx: mpsc::Sender<TriggerEvent>, ring: ring::SharedRing, sink: pubg::SmallSink, pubg_active: Arc<AtomicBool>, shutdown: Arc<AtomicBool>, obs: Observer) {
    let mut detector = detect::Detector::new();
    let mut stop = Arc::new(AtomicBool::new(true));
    let mut recorders: Vec<JoinHandle<()>> = Vec::new();
    let mut recording_pid: Option<u32> = None;
    let mut last: Option<Game> = None;
    while !shutdown.load(Relaxed) {
        let (added, ignored) = {
            let c = cfg.read().unwrap();
            (c.custom_games.clone(), c.ignored_programs.clone())
        };
        let detected = detector.running_game(&added);
        // Sem jogo conhecido: um programa em tela cheia vira pergunta na tela do app.
        if detected.is_none() {
            if let Some(exe) = detector.fullscreen_exe().filter(|e| detect::worth_asking(e, &added, &ignored)) {
                detect::set_candidate(Some(exe));
            }
        }
        let game_now = detected.map(|d| d.0);
        if game_now != last {
            crate::clog!("[detect] jogo: {:?}", game_now);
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
        // Só lê a tela com o recurso ligado e algo para reconhecer: nos jogos adicionados, só com modelos treinados.
        let has_models = matches!(game_now, Some(g @ Game::Other(n)) if cfg.read().unwrap().screen_on(n) && pubg::game_dir(g).is_some_and(|d| !pubg::active_templates(&d).is_empty()));
        pubg_active.store((game_now == Some(Game::Pubg) && pubg_on) || has_models, Relaxed);
        health::status("pubg", if !pubg_on { "Desligado (ative na tela de configuração)" } else if game_now == Some(Game::Pubg) { "Lendo a tela" } else { "Aguardando o PUBG abrir" });
        // Liga a gravação quando um jogo abre e desliga quando fecha (ou troca de processo).
        match (detected, recording_pid) {
            // Só liga o gravador novo quando o anterior terminou de parar (dois encoders no mesmo
            // buffer misturariam os vídeos).
            (Some((_, pid)), None) if recorders.iter().all(|h| h.is_finished()) => {
                stop = Arc::new(AtomicBool::new(false));
                recording_pid = Some(pid);
                recorders.retain(|h| !h.is_finished());
                recorders.extend(start_recorder(&cfg, ring.clone(), stop.clone(), pid, game.clone(), tx.clone(), sink.clone()));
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
    for h in recorders {
        let _ = h.join();
    }
}

#[cfg(windows)]
fn start_recorder(cfg: &SharedCfg, ring: ring::SharedRing, stop: Arc<AtomicBool>, pid: u32, game: SharedGame, tx: mpsc::Sender<TriggerEvent>, sink: pubg::SmallSink) -> Vec<JoinHandle<()>> {
    use crate::{audio::win as win_audio, capture::{gpu, win}};
    let mut hs = Vec::new();
    { let (cfg, stop) = (cfg.clone(), stop.clone()); hs.push(thread::spawn(move || win_audio::run_voice(cfg, game, tx, stop))); }
    { let (cfg, ring, stop) = (cfg.clone(), ring.clone(), stop.clone()); hs.push(thread::spawn(move || win_audio::run(cfg, pid, ring, stop))); }
    let cfg = cfg.clone();
    hs.push(thread::spawn(move || {
        while !stop.load(Relaxed) {
            // Lê a config e a GPU a cada tentativa: mudanças valem na próxima abertura do jogo.
            let c = cfg.read().unwrap().clone();
            let report = gpu::detect();
            let Some(idx) = gpu::pick(&report, &c.gpu) else {
                crate::clog!("[rec] sem GPU compatível ({}). Veja a tela de configuração.", report.summary);
                triggers::lol::nap(&stop, Duration::from_secs(10));
                continue;
            };
            let vendor = report.adapters.iter().find(|v| v.adapter.index == idx).map(|v| v.adapter.vendor).unwrap_or(gpu::Vendor::Other);
            let s = win::Settings { fps: c.fps, bitrate_bps: c.bitrate_kbps * 1000, resolution: c.resolution, encoder: c.encoder.clone(), adapter: Some(idx), vendor_kw: vendor.keyword(), pid };
            let video = |c: &Config| (c.fps, c.bitrate_kbps, c.resolution, c.gpu.clone(), c.encoder.clone());
            let used = video(&c);
            let changed = || video(&cfg.read().unwrap()) != used;
            let result = win::run(s, ring.clone(), &stop, sink.clone(), &changed);
            if changed() {
                crate::clog!("[rec] vídeo reconfigurado; reabrindo a captura");
                ring.lock().unwrap().clear_video();
            }
            if let Err(e) = result {
                crate::clog!("[rec] erro na captura: {e}; tentando de novo em 5 s");
                triggers::lol::nap(&stop, Duration::from_secs(5));
            }
        }
    }));
    hs
}

#[cfg(not(windows))]
fn start_recorder(_: &SharedCfg, _: ring::SharedRing, _: Arc<AtomicBool>, _: u32, _: SharedGame, _: mpsc::Sender<TriggerEvent>, _: pubg::SmallSink) -> Vec<JoinHandle<()>> {
    crate::clog!("[rec] captura só existe no Windows");
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    fn free_port() -> u16 {
        std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap().local_addr().unwrap().port()
    }

    #[test]
    fn shutdown_para_todas_as_threads_rapido() {
        let dir = std::env::temp_dir().join(format!("clutch-engine-test-{}", std::process::id()));
        let mut cfg = Config::default();
        cfg.output_dir = dir.clone();
        cfg.cs2_port = free_port();
        let engine = Engine::start(cfg, dir.join("config.toml"), None);
        std::thread::sleep(Duration::from_millis(700)); // deixa o servidor do CS2 subir
        let t = Instant::now();
        engine.shutdown();
        assert!(t.elapsed() < Duration::from_secs(5), "shutdown demorou {:?}", t.elapsed());
        engine.shutdown(); // pode repetir
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn porta_do_cs2_e_liberada_apos_shutdown() {
        let port = free_port();
        let dir = std::env::temp_dir().join(format!("clutch-engine-test2-{}", std::process::id()));
        let mut cfg = Config::default();
        cfg.output_dir = dir.clone();
        cfg.cs2_port = port;
        let engine = Engine::start(cfg, dir.join("config.toml"), None);
        std::thread::sleep(Duration::from_millis(700));
        assert!(std::net::TcpListener::bind(("127.0.0.1", port)).is_err(), "o motor deveria estar ouvindo");
        engine.shutdown();
        assert!(std::net::TcpListener::bind(("127.0.0.1", port)).is_ok(), "a porta deveria ter sido liberada");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn jogo_treinado_entra_liga_renomeia_e_sai() {
        use crate::setup::PubgTemplateReq;
        let dir = std::env::temp_dir().join(format!("clutch-engine-test3-{}", std::process::id()));
        let mut cfg = Config::default();
        cfg.output_dir = dir.clone();
        cfg.cs2_port = free_port();
        let engine = Engine::start(cfg, dir.join("config.toml"), None);
        assert!(engine.add_trained_game("jogo.txt", "X").is_err(), "sem .exe");
        assert!(engine.add_trained_game("cs2.exe", "X").is_err(), "CS2 já tem eventos");
        assert_eq!(engine.add_trained_game("valorant-win64-shipping.exe", "Valo").unwrap(), "VALORANT", "jogo conhecido usa a pasta dele");
        let folder = engine.add_trained_game("MeuJogo.exe", "Meu Jogo").unwrap();
        assert_eq!(folder, "MeuJogo");
        let game = |e: &Engine| e.trained_games().into_iter().find(|g| g.0 == "MeuJogo").unwrap();
        assert_eq!(game(&engine), ("MeuJogo".into(), "Meu Jogo".into(), "MeuJogo.exe".into(), false), "começa desligado");
        // Modelo com nome: quadro com um bloco listrado.
        let mut px = vec![0u8; pubg::W * pubg::H];
        for y in 100..130 {
            for x in 100..180 {
                px[y * pubg::W + x] = if (x / 4) % 2 == 0 { 250 } else { 20 };
            }
        }
        let req = PubgTemplateReq { shot: 0, x: 100, y: 100, w: 80, h: 30, kind: "kill".into(), threshold: 0.8, gray: Some(px), name: "Ace".into() };
        engine.screen_add_template(&folder, req).unwrap();
        assert_eq!(engine.screen_templates(&folder)[0].name, "Ace");
        let id = engine.screen_templates(&folder)[0].id.clone();
        engine.screen_set_template_enabled(&folder, &id, false).unwrap();
        let dir = pubg::game_dir(Game::Other("MeuJogo")).unwrap();
        assert!(pubg::active_templates(&dir).is_empty() && !engine.screen_templates(&folder)[0].enabled, "desligado sai da leitura, mas o modelo fica");
        engine.screen_set_template_enabled(&folder, &id, true).unwrap();
        assert_eq!(pubg::active_templates(&dir).len(), 1);
        engine.set_game_screen(&folder, true).unwrap();
        engine.rename_game(&folder, "Renomeado").unwrap();
        assert_eq!(game(&engine).1, "Renomeado");
        assert!(game(&engine).3 && game(&engine).2 == "MeuJogo.exe", "renomear não muda o processo nem o interruptor");
        engine.remove_trained_game(&folder).unwrap();
        assert!(engine.trained_games().iter().all(|g| g.0 != "MeuJogo") && engine.screen_templates(&folder).is_empty());
        engine.shutdown();
        let _ = std::fs::remove_dir_all(&dir);
    }
}
