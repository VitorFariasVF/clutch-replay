# Arquitetura do Clutch Replay

Visão geral do código (Rust, Windows). Para escrever uma fonte de eventos nova, veja [CEP.md](CEP.md).

## Fluxo

```
 fontes de eventos (uma thread cada)          vídeo / áudio
 ┌───────────────────────────────┐        ┌──────────────────────────┐
 │ triggers/lol    Live Client   │        │ capture/win  captura+H.264│
 │ triggers/cs2    GSI (HTTP)    │        │ audio/win    WASAPI → AAC │
 │ triggers/pubg   tela (NCC)    │        └────────────┬─────────────┘
 │ triggers/hotkey tecla manual  │                     ▼
 │ triggers/voice  frase fixa    │              clips/ring (RAM)
 └───────────────┬───────────────┘                     │
                 ▼  TriggerEvent                       │
          clips/saver ── cep::matches (partidas)       │
                 │ janela [evento−antes, +depois] ◄────┘
                 ▼
          clips/mux → <pasta da partida>/<hora>_<tipo>.mp4 + .json
```

Os eventos viajam por um `mpsc::channel<TriggerEvent>` até o `saver`, que é a única
thread que decide o que vira clip e onde o arquivo é gravado.

## Pastas

| Pasta | O que tem |
|---|---|
| `crates/cep/` | **crate `clutch-cep`**: modelo de evento, trackers de LoL e CS2, partidas, formato dos arquivos. Sem rede, sem vídeo, sem Windows |
| `crates/core/` | **crate `clutch-core`**: o motor inteiro, sem interface de usuário (`Engine`, `Notice`, `library`). Tudo abaixo (`base`, `triggers`, `clips`, `capture`, `audio`) mora em `crates/core/src/` |
| `crates/core/src/base/` | `events` (reexporta a `cep`), `config` (configuração, presets, filtros por jogo), `clock` |
| `crates/core/src/triggers/` | fontes de eventos com I/O: `lol` e `cs2` (rede, usam os trackers da `cep`), `pubg` (tela), `hotkey`, `voice` |
| `crates/core/src/clips/` | `saver` (funde eventos, janelas, usa `cep::matches`), `ring` (buffer em RAM), `mux` (MP4) |
| `crates/core/src/capture/` | `win` (captura + encoder), `gpu` (detecção AMD/NVIDIA/Intel), `detect` (qual jogo está aberto) |
| `crates/core/src/audio/` | `win` (WASAPI), `mixer` (mistura com volume por fonte), `mod` (lista de dispositivos) |
| `crates/core/src/library.rs` | ler, abrir e apagar partidas e clips (usado pela biblioteca, com validação de caminhos) |
| `src/` (app) | a interface nativa: `main.rs` liga o `Engine`; `native.rs` (janela, Início), `look.rs` (componentes e temas), `settings.rs`, `clips_view.rs` (Biblioteca), `player.rs`, `train_tab.rs` e `train.rs` (aba Treino), `pubg_view.rs`, `guide.rs`, `update.rs`, `themes.css` (cores), `window.rs` (bandeja) |
| `docs/` | esta documentação; o manual do usuário é `COMO-USAR.md` e o guia de quem desenvolve é `DESENVOLVIMENTO.md` |

Código que só existe no Windows fica sob `#[cfg(windows)]` (`capture/win`, `audio/win`).
Em Linux o projeto compila e roda os testes; capturar e codificar não.

## Princípios

1. **Sem injeção.** Nada de hook em DirectX, nem leitura de memória do jogo. Só API
   oficial do jogo (LoL, CS2), tela e teclado. É isso que mantém o app seguro com anticheat.
2. **Leve.** Vídeo já sai codificado pelo hardware e fica comprimido na RAM; o clip é
   cortado sem recodificar. Eventos custam bytes.
3. **Uma thread por fonte.** Uma fonte que cai não derruba as outras.
4. **Configuração só pelo arquivo/janela.** `%APPDATA%\clutch-replay\config.toml`.

## Testes

`cargo test --workspace` (Linux ou Windows). Cobrem os trackers (LoL, CS2), partidas, o saver, o buffer,
o PUBG por tela, a configuração. Não cobrem captura, encoder, áudio nem teclado: isso exige Windows com jogo.

## Usar o motor com outra interface

O app `clutch-replay` é só uma casca sobre `clutch-core`. Outro aplicativo depende de `clutch-core`, chama `Engine::start(config, caminho_da_config, Some(callback))` e desenha a própria interface:

- `engine.clip_now()`: clip manual.
- `engine.config()` / `engine.set_config(nova)`: ler e aplicar a configuração (valida e salva).
- `engine.sources()`: estado de cada fonte de eventos; `engine.current_game()`.
- `Notice` no callback: `Event`, `ClipSaved`, `GameChanged`.
- `clutch_core::library`: listar partidas e clips, ler a timeline, apagar um clip.
- `engine.shutdown()` e `engine.wait()`.

`shutdown()` para tudo (leitores de eventos, tecla, voz, captura, áudio e gravador), grava o clip que estiver pendente e espera as threads terminarem; depois disso crie outro `Engine` para religar. O motor é só para Windows: em outros sistemas a lógica de eventos compila e roda, mas não há captura de vídeo.
