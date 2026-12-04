# CEP: Clutch Event Provider

O CEP é a camada que transforma o que cada jogo expõe (API local, tela, teclado) em
**eventos padronizados** e organiza esses eventos em **partidas**. Ele é independente de
vídeo: quem consome só precisa do evento e do instante em que aconteceu.

> Estado atual: o CEP vive dentro do app (`src/base/events.rs`, `src/triggers/*`,
> `src/clips/matches.rs`). Ainda **não** é uma biblioteca separada publicada. Veja "Uso em outros projetos".

## Modelo de evento

```rust
pub struct TriggerEvent {
    pub game: Game,              // Cs2 | Lol | Pubg | Manual
    pub kind: Kind,              // ver tabela
    pub at: Instant,             // quando aconteceu (pode ser no passado)
    pub game_time: Option<f32>,  // relógio do jogo, se a fonte tem (LoL)
    pub round: Option<u16>,      // round, se a fonte tem (CS2)
}
```

| `Kind` | slug | Significado |
|---|---|---|
| `Kill` | `kill` | o jogador matou |
| `MultiKill(n)` | `multikill2`..`multikill5` | sequência de kills |
| `Assist` | `assist` | assistência |
| `Death` | `death` | o jogador morreu |
| `Objective` | `objective` | objetivo (LoL: dragão, barão, arauto, torre, inibidor; PUBG: vitória) |
| `Knockout` / `Headshot` / `Knocked` | `knockout` `headshot` `knocked` | PUBG: derrubou / headshot / foi derrubado |
| `FirstBlood` `Ace` `Victory` `Defeat` | `firstblood` `ace` `victory` `defeat` | LoL |
| `Manual` / `Voice` | `manual` / `voz` | pedido do usuário (tecla / voz) |
| `MatchStart` / `MatchEnd` | `match_start` / `match_end` | **fronteira de partida**, nunca vira clip |

Quais tipos cada jogo oferece: `available_triggers()` em `src/base/config.rs`.

## Partidas

Cada jogo tem no máximo uma partida aberta. O módulo `clips/matches.rs`:

- `MatchStart`: fecha a anterior (`ended_by: "new_match"`) e abre uma nova.
- `MatchEnd`: fecha (`"end_event"`).
- Evento qualquer sem partida aberta: abre uma **inferida** (`start_inferred: true`).
- Mais de 45 min sem eventos: fecha por `"gap"`.

Regra para as fontes: envie `MatchEnd` **depois** do último evento da partida (a kill que
decide o jogo pertence a ela).

Dados soltos da partida (campeão, mapa, modo) vão por `events::set_info(game, chave, valor)`,
chamado **antes** de enviar `MatchStart`; entram em `match.json` → `info`.

## Arquivos gerados

```
<base>/<jogo>/<AAAA-MM-DD>/partida-NN_<HH-MM-SS>/
    <HH-MM-SS>_<tipo>.mp4
    <HH-MM-SS>_<tipo>.json      metadados do clip
    timeline.jsonl              um JSON por linha, todos os eventos
    match.json                  resumo da partida
```
Eventos fora de partida (jogo "Manual", ou "Separar por partida" desligado) ficam na pasta do dia.

### `timeline.jsonl` (uma linha por evento)

| Campo | Tipo | Nota |
|---|---|---|
| `time` | string RFC 3339 | relógio do PC |
| `game` | string | `cs2` `lol` `pubg` `manual` |
| `kind` | string | slug da tabela |
| `clipped` | bool | virou clip (false = o filtro ignorou) |
| `match_t_secs` | número ou null | segundos desde o início da partida |
| `game_time_secs` | número ou null | relógio do jogo (LoL) |
| `round` | inteiro ou null | CS2 |

### `match.json`

`game`, `number`, `folder`, `started_at`, `ended_at` (null enquanto aberta), `ended_by`
(`end_event` | `new_match` | `gap`), `start_inferred`, `duration_secs`, `info` (mapa), `clips`,
`events`, `events_by_kind`, `clip_files[]` (`file`, `starts_at_secs`, `duration_secs`, `events[]`).

### `<clip>.json`

`game`, `kind`, `started_at`, `duration_secs`, `events[]` (`kind`, `at_secs` dentro do clip) e,
se houve partida, `match` (`folder`, `clip_starts_at_secs`).

Os formatos ainda não têm campo de versão; mudanças futuras serão avisadas no README.

## Como escrever uma fonte de eventos

Uma fonte é uma função que roda numa thread e envia `TriggerEvent` por um `Sender`.

1. Crie `src/triggers/<jogo>.rs`. Separe o **tracker** (puro: recebe dados, devolve eventos,
   testável sem rede) do **`run`** (I/O: HTTP, tela).
2. No `run`: se o jogo tem início identificável, chame `set_info(...)` e envie `MatchStart`.
   Envie `MatchEnd` quando acabar. Use `.at(instante)` se o jogo informa quando o evento ocorreu
   (o clip fica centrado no momento certo) e `.clock()` / `.round()` quando houver.
3. Registre o jogo: `Game` em `base/events.rs`, `available_triggers()` e `TriggerSet` em
   `base/config.rs`, o processo em `capture/detect.rs`, e a thread em `main.rs`.
4. Teste o tracker com JSON de exemplo (veja os testes em `triggers/lol.rs` e `triggers/cs2.rs`).

Regras de ouro: nunca injete no jogo nem leia memória; ignore dados que não são do jogador local
(espectando); evite emitir o mesmo evento duas vezes; um evento que chega depois do `MatchEnd`
abre outra partida.

## Fontes atuais

| Jogo | Fonte | Partida começa | Partida termina |
|---|---|---|---|
| LoL | Live Client Data API (`https://127.0.0.1:2999`, localhost) | API responde | `GameEnd` ou API cai |
| CS2 | Game State Integration (servidor local, porta 3000) | mapa novo ou placar zerado | fase `gameover` |
| PUBG | reconhecimento de tela com modelos calibrados | inferida no 1º evento | "vitória" ou 45 min sem eventos |

CS2: kills no aquecimento são ignoradas. LoL: `EventTime` da API corrige o instante do evento.

## Uso em outros projetos

Hoje, para reaproveitar: copie `src/base/events.rs`, `src/clips/matches.rs` (depende de
`Config` só para o caminho da pasta) e os trackers puros `LolTracker` / `Cs2Tracker`
(`feed(&json) -> eventos`), que não dependem de captura de vídeo.

Plano: extrair uma crate `cep` (modelo de evento, trackers, partidas, esquema dos arquivos) num
workspace, para outros projetos Rust a usarem por `cargo add`. Isso **ainda não foi feito**.
