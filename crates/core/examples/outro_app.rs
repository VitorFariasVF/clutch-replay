//! Um "outro aplicativo" mínimo, só com o motor e uma interface de terminal.
//!
//! Mostra o uso completo: iniciar, receber avisos, pedir um clip, ler a biblioteca e parar.
//! `cargo run -p clutch-core --example outro_app` (a gravação de vídeo só existe no Windows).
use clutch_core::{base::config::{config_path, Config}, library, Engine, Notice};
use std::{io::BufRead, sync::Arc};

fn main() -> anyhow::Result<()> {
    let path = config_path();
    let cfg = Config::load(&path)?;

    // 1. Os avisos chegam em threads do motor: aqui só imprimimos.
    let on_notice = Arc::new(|n: &Notice| match n {
        Notice::Event { game, kind, clipped } => println!("evento {game:?} {} (clip: {clipped})", kind.slug()),
        Notice::ClipSaved { path, .. } => println!("clip salvo: {}", path.display()),
        Notice::MatchStarted { game } => println!("partida iniciada: {game:?}"),
        Notice::MatchEnded { game, clips } => println!("partida encerrada: {game:?}, replays: {clips:?}"),
        Notice::ClipSaving { game } => println!("salvando clip de {game:?}"),
        Notice::GameChanged(g) => println!("jogo: {g:?}"),
    });

    // 2. Liga tudo: detector de jogo, fontes de eventos, buffer e gravador.
    let engine = Engine::start(cfg, path, Some(on_notice));
    println!("Enter = clip agora, 'l' = listar a biblioteca, 'q' = sair");

    // 3. A sua interface chama a API do motor.
    for line in std::io::stdin().lock().lines() {
        match line?.trim() {
            "q" => break,
            "l" => println!("{}", library::scan(&engine.config())),
            _ => engine.clip_now(),
        }
    }
    engine.shutdown();
    engine.wait();
    Ok(())
}
