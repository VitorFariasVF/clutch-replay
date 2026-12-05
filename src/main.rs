mod ui;
mod update;
mod window;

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
    // Uma cópia só: a trava do Windows existe enquanto o processo viver. A segunda só mostra a tela.
    if !window::single_instance() {
        if args.get(1).map(String::as_str) != Some("--background") {
            window::open(&url);
        }
        return Ok(());
    }
    // Sem a porta não há tela nem como encerrar: avisa em vez de gravar escondido.
    if std::net::TcpListener::bind(("127.0.0.1", ui_port)).is_err() {
        let msg = format!("A porta {ui_port} está sendo usada por outro programa. Feche-o ou mude ui_port em {}.", path.display());
        clutch_core::clog!("{msg}");
        window::alert(&msg);
        return Ok(());
    }
    // O app vive na bandeja: solta o console para não ficar uma janela preta aberta.
    #[cfg(windows)]
    {
        unsafe {
            let _ = windows::Win32::System::Console::FreeConsole();
        }
    }
    let engine = Engine::start(cfg0, path.clone(), None);
    let engine = std::sync::Arc::new(engine);
    { let engine = engine.clone(); thread::spawn(move || ui::run(engine)); }

    clutch_core::clog!("Clutch Replay ativo. Configuração: {url}");
    // Iniciado junto com o Windows fica só na bandeja; aberto por você, mostra a janela.
    if args.get(1).map(String::as_str) != Some("--background") {
        window::open(&url);
    }
    update::start(engine.clone());
    window::run(engine, url);
    update::run_pending();
    Ok(())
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
