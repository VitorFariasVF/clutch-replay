mod clips_view;
mod native;
mod settings;
mod autostart;
mod frames;
mod guide;
mod look;
mod thumbs;
mod train;
mod train_tab;
mod pick;
mod player;
mod share;
mod pubg_view;
mod update;
mod window;

use clutch_core::{base::config::{self, Config}, Engine};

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
    // Uma cópia só: a trava do Windows existe enquanto o processo viver. A segunda só mostra a tela.
    if !window::single_instance() {
        if args.get(1).map(String::as_str) != Some("--background") {
            window::ask_running_to_open();
        }
        return Ok(());
    }
    // O app vive na bandeja: solta o console para não ficar uma janela preta aberta.
    #[cfg(windows)]
    {
        unsafe {
            use windows::Win32::{Foundation::HANDLE, System::Console::*};
            let _ = FreeConsole();
            // Sem isto sobram identificadores mortos e abrir outro programa falha (os error 6).
            for stream in [STD_INPUT_HANDLE, STD_OUTPUT_HANDLE, STD_ERROR_HANDLE] {
                let _ = SetStdHandle(stream, HANDLE::default());
            }
        }
    }
    let engine = Engine::start(cfg0, path.clone(), None);
    let engine = std::sync::Arc::new(engine);

    clutch_core::clog!("Clutch Replay ativo.");
    // Iniciado junto com o Windows fica só na bandeja; aberto por você, mostra a janela.
    if args.get(1).map(String::as_str) != Some("--background") {
        native::show(&engine);
    }
    update::start(engine.clone());
    window::run(engine);
    update::run_pending();
    if native::RESTART.load(std::sync::atomic::Ordering::SeqCst) {
        // Solta a trava antes, senão a cópia nova acha que já há uma aberta.
        window::release_instance();
        if let Err(e) = std::env::current_exe().and_then(|exe| std::process::Command::new(exe).arg("--background").spawn()) {
            clutch_core::clog!("[janela] não consegui reiniciar na bandeja: {e}");
        }
    }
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
