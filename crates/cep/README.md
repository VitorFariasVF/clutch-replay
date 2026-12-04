# clutch-cep (CEP, Clutch Event Provider)

Eventos padronizados de jogos (LoL, CS2, PUBG), partidas e linha do tempo, em Rust.
Não captura vídeo, não faz rede e não injeta nada no jogo: **recebe JSON, devolve eventos**.

```toml
[dependencies]
clutch-cep = { git = "https://github.com/VitorFariasVF/clutch-replay", package = "clutch-cep" }
```

| Módulo | Para quê |
|---|---|
| `event` | `Game`, `Kind`, `TriggerEvent` (o modelo) |
| `lol` | `LolTracker::feed_timed(&eventlist_json)` |
| `cs2` | `Cs2Tracker::feed(&gsi_json)`; `install_cfg` grava a integração do GSI |
| `matches` | `Matches::handle(...)`: início/fim/mesma partida, pasta `partida-NN_...` |
| `files` | `sidecar()` e `append_timeline()`: formato dos `.json` |

Exemplo completo: `cargo run -p clutch-cep --example lol_partida`.
Formatos e guia para criar uma fonte nova: [docs/CEP.md](../../docs/CEP.md).

Fontes que fazem rede (HTTP do LoL, servidor do CS2) e a de tela do PUBG ficam no app
(`src/triggers/`), para esta crate continuar leve e independente de plataforma.
Licença MIT.
