mod ui;

use clutch_core::{base::config::{self, Config}, Engine};
use std::thread;

fn main() -> anyhow::Result<()> {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("--replay") {
        return replay_cli(&args[2..]);
    }
    let path = config::config_path();
    let mut cfg0 = Config::load(&path)?;
    if args.get(1).map(String::as_str) == Some("--install-cs2-cfg") {
        // Opcional: pasta do Steam como 2º argumento.
        let roots = args.get(2).map(|p| vec![std::path::PathBuf::from(p)]).unwrap_or_else(cep::cs2::default_steam_roots);
        if config::ensure_cs2_token(&mut cfg0) {
            cfg0.save(&path)?;
        }
        match cep::cs2::install_cfg(&roots, cfg0.cs2_port, &cfg0.cs2_token) {
            Ok(p) => println!("Integração do CS2 gravada em {}. Reinicie o CS2.", p.display()),
            Err(e) => eprintln!("{e}"),
        }
        return Ok(());
    }
    if args.get(1).map(String::as_str) == Some("--print-cs2-cfg") {
        if config::ensure_cs2_token(&mut cfg0) {
            cfg0.save(&path)?;
        }
        print!("{}", cep::cs2::gsi_cfg(cfg0.cs2_port, &cfg0.cs2_token));
        return Ok(());
    }
    if let Some(e) = cfg0.validate().first() {
        clutch_core::clog!("[config] {e} Corrija na tela de configuração.");
    }
    let ui_port = cfg0.ui_port;
    let url = format!("http://127.0.0.1:{ui_port}");
    // Já há uma cópia aberta (a porta da tela está em uso): não grava em dobro, só mostra a tela.
    if std::net::TcpListener::bind(("127.0.0.1", ui_port)).is_err() {
        clutch_core::clog!("A porta {ui_port} já está em uso: o Clutch Replay parece estar aberto. {url}");
        if args.get(1).map(String::as_str) != Some("--background") {
            open_browser(&url);
        }
        return Ok(());
    }
    // Iniciado pelo Windows: solta o console para não ficar uma janela preta aberta.
    #[cfg(windows)]
    if args.get(1).map(String::as_str) == Some("--background") {
        unsafe {
            let _ = windows::Win32::System::Console::FreeConsole();
        }
    }
    let engine = Engine::start(cfg0, path.clone(), None);
    let engine = std::sync::Arc::new(engine);
    on_close(engine.clone());
    { let engine = engine.clone(); thread::spawn(move || ui::run(engine)); }

    clutch_core::clog!("Clutch Replay ativo. Configuração: {url}");
    if args.get(1).map(String::as_str) == Some("--config") {
        open_browser(&url);
    }
    engine.wait();
    Ok(())
}

/// Fechar a janela do console, Ctrl+C ou desligar o Windows: para o motor com calma (grava o clip
/// pendente e encerra as partidas abertas) antes de o processo sair.
#[cfg(windows)]
fn on_close(engine: std::sync::Arc<Engine>) {
    use windows::{core::BOOL, Win32::System::Console::SetConsoleCtrlHandler};
    static ENGINE: std::sync::OnceLock<std::sync::Arc<Engine>> = std::sync::OnceLock::new();
    unsafe extern "system" fn handler(_: u32) -> BOOL {
        if let Some(e) = ENGINE.get() {
            e.shutdown();
        }
        std::process::exit(0)
    }
    let _ = ENGINE.set(engine);
    unsafe {
        let _ = SetConsoleCtrlHandler(Some(handler), true);
    }
}

#[cfg(not(windows))]
fn on_close(_: std::sync::Arc<Engine>) {}

fn open_browser(url: &str) {
    #[cfg(windows)]
    let _ = std::process::Command::new("cmd").args(["/C", "start", "", url]).spawn();
    #[cfg(not(windows))]
    let _ = url;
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
