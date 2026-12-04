# Embutir o Clutch Replay no seu aplicativo

O motor (`clutch-core`) faz tudo o que o nosso app faz, menos desenhar telas. O seu app liga o motor, mostra a própria interface e chama a API nos mesmos pontos em que a nossa página chamaria. Para o usuário final parece parte do seu app.

> **Estado:** o motor compila para Windows e a lógica tem testes, mas captura, encoder, áudio e tecla de atalho **ainda não foram validados num Windows real com jogo**. Não há suporte a Linux nem macOS.

## O que o seu app precisa ter

- **Windows 10 versão 2004 ou mais nova** (o áudio por processo do jogo exige).
- **GPU com encoder H.264 por hardware**: NVIDIA, AMD ou Intel. O motor detecta e informa em `engine.state()["gpu"]`.
- **Rust** (edição 2021, toolchain estável recente) para compilar. As dependências nativas (`windows`, `rustpotter`, `ureq`, `mp4`...) vêm junto, pelo Cargo; não há DLL nem ffmpeg para instalar.
- Nada para instalar em LoL e PUBG. No **CS2** é preciso gravar o arquivo de integração (GSI) uma vez: `engine.install_cs2_integration()`. O **PUBG** exige calibração de modelos pelo usuário.

## Adicionar ao projeto

A crate ainda não está no crates.io. Use o repositório:

```toml
[dependencies]
clutch-core = { git = "https://github.com/VitorFariasVF/clutch-replay", package = "clutch-core" }
```

## Ligar o motor

```rust
use clutch_core::{base::config::Config, Engine, Notice};
use std::sync::Arc;

// A pasta do arquivo de configuração também guarda voz, PUBG e dados crus.
let path = std::path::PathBuf::from(r"C:\Users\...\AppData\Roaming\MeuApp\clutch\config.toml");
let cfg = Config::load(&path)?;                       // cria o padrão se não existir
let engine = Engine::start(cfg, path, Some(Arc::new(|n: &Notice| match n {
    Notice::ClipSaved { path, .. } => { /* avise a sua interface */ }
    Notice::MatchStarted { .. } | Notice::MatchEnded { .. } => { /* partida iniciada / encerrada (com os nomes dos clips) */ }
    Notice::Event { .. } | Notice::GameChanged(_) => {}
})));
// ... a vida do seu app ...
engine.shutdown();                                    // para tudo e espera as threads
```

O callback roda em threads do motor: não bloqueie; envie para a sua thread de interface. Soltar o `Engine` também o desliga.

## Mapa: o que a sua interface chama

| Na sua tela | Chame |
|---|---|
| Botão "clipar agora" | `engine.clip_now()` |
| Ler tudo para desenhar a configuração | `engine.state()` (JSON) |
| Salvar a configuração | `engine.set_config(config)` → `Err(Vec<String>)` com os motivos em português |
| Presets leve / equilibrado / qualidade | `engine.apply_preset("leve")` |
| Lista de microfones | `engine.audio_devices()` |
| Relatório de GPU e encoders | `engine.gpu_report()` / `engine.refresh_gpu()` |
| Instalar a integração do CS2 | `engine.install_cs2_integration()` |
| Voz: gravar amostra, treinar, limpar | `voice_record_sample()`, `voice_train()`, `voice_clear()` |
| PUBG: quadro de calibração (BMP) | `engine.pubg_shot_bmp(n)` |
| PUBG: criar e apagar modelo | `pubg_add_template(PubgTemplateReq{..})`, `pubg_delete_template(id)` |
| Saúde das fontes de eventos | `engine.sources()` |
| Aviso de teste na tela | `engine.overlay_test()` |
| Jogo detectado agora | `engine.current_game()` |
| Biblioteca: partidas e clips | `engine.library()` |
| Biblioteca: linha do tempo | `engine.match_timeline(dir)` |
| Biblioteca: apagar clip | `engine.delete_clip(file)` |
| Tocar um clip | abra o `.mp4` direto; é um arquivo H.264 comum |

Os campos de `Config` são os mesmos do `config.toml`. `docs/CEP.md` descreve os arquivos de partida (`timeline.jsonl`, `match.json`, `<clip>.json`) para quem prefere só ler a pasta.

## Onde ficam os arquivos

- **Clips:** `Config.output_dir` (`<base>/<jogo>/<AAAA-MM-DD>/partida-NN_<HH-MM-SS>/`).
- **Dados do motor:** a pasta do `config.toml` que você passou: `config.toml`, `voice/`, `pubg/`, `raw/`.

## Exemplo completo

`cargo run -p clutch-core --example outro_app` mostra o ciclo todo com uma interface de terminal.

## Licença

MIT. Mantenha o aviso de copyright. Overwolf, Outplayed e GEP são marcas de terceiros, citadas só como referência.

## Avisos na tela

O motor mostra a janelinha "Partida iniciada / encerrada" por conta própria (config `overlay`). Se o seu app tem o próprio aviso, desligue o nosso com `overlay.enabled = false` e use `Notice::MatchStarted` e `Notice::MatchEnded`.
