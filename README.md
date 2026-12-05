# Clutch Replay

Clipador automático de jogos, leve, **em Rust** (Windows). Grava um buffer circular
e salva os últimos segundos quando algo acontece, como o Outplayed, sem o Overwolf.

> Versão 0.3.8 (pré-lançamento): testada em um PC com Windows, CS2, LoL e TFT; PUBG e o instalador ainda sem teste.

## Atualização

O app consulta as releases deste repositório ao abrir e a cada 6 h (nunca com jogo aberto), baixa o instalador novo, confere o SHA-256 e mostra o botão "Instalar agora". Com um jogo aberto, o app pergunta antes de parar a gravação, instala sem janela e volta na bandeja. Para uma versão ser oferecida, a release não pode ser pré-lançamento e precisa do arquivo `ClutchReplay-Setup-X.Y.Z.exe`.

## Documentação

- [Arquitetura](docs/ARQUITETURA.md): fluxo, pastas, princípios.
- [CEP](docs/CEP.md): o provedor de eventos, formatos dos arquivos, como escrever uma fonte nova.
- [Crate `clutch-cep`](crates/cep/README.md): o CEP como biblioteca Rust para outros projetos.

## Como funciona

- Detecta o jogo pelo processo (`cs2.exe`, `League of Legends.exe`, `TslGame.exe`).
- Captura a tela com Windows Graphics Capture; converte a cor na GPU; codifica com o
  encoder H.264 de hardware (NVIDIA, AMD ou Intel) via Media Foundation.
- Guarda vídeo e áudio (AAC) já codificados num buffer em RAM.
- Ao disparar um gatilho, grava o trecho em MP4 sem recodificar (crate `mp4`).
- Pastas: `<base>/<jogo>/<AAAA-MM-DD>/<hora>_<evento>.mp4`.

## Jogos reconhecidos só pelo processo

Além de CS2, LoL e PUBG, o app grava (com F8 e voz, sem clip automático) os jogos da lista `OTHER_GAMES` em `crates/core/src/capture/detect.rs`, como TFT, VALORANT, Fortnite e Apex.

## Gatilhos

| Jogo | Gatilho automático | Manual |
|---|---|---|
| CS2 | Game State Integration (servidor local, porta 3000) | F8 |
| LoL | Live Client Data API (`127.0.0.1:2999`) | F8 |
| PUBG | Reconhecimento do aviso na tela (calibrado por você) | F8 |

Para o CS2, instale a integração pelo botão da tela de configuração (ou `clutch-replay --install-cs2-cfg`) e reinicie o CS2. O arquivo leva uma senha (token) criada na instalação: o app só aceita dados que venham com ela, então outro programa ou página não consegue fingir ser o jogo. Se preferir copiar à mão, gere o arquivo e salve em `.../Counter-Strike Global Offensive/game/csgo/cfg/gamestate_integration_clutchreplay.cfg`:

```
clutch-replay --print-cs2-cfg
```

### Filtro de gatilhos por jogo

Na tela de configuração, cada jogo tem sua própria lista (como no Outplayed): kill, multikill, assistência, morte e objetivo. Só o que está marcado gera clip automático. Disponível por jogo: CS2 (kill, multikill, assistência, morte), LoL (kill, multikill, assistência, morte, objetivo, first blood, ace, vitória, derrota), PUBG (kill, derrubou, headshot, morte, foi derrubado, vitória).

### PUBG: calibração

O PUBG não tem API local, então o app compara uma região do quadro com modelos que você cria:
1. Em partida, quando o aviso (kill/morte/vitória) aparecer, aperte a tecla do clip manual: os últimos ~12 s ficam guardados como quadros pequenos.
2. Na tela de configuração, clique no quadro, arraste um retângulo em volta do aviso, escolha o tipo e salve.
3. Ative "PUBG: reconhecimento". Só lê a tela com o PUBG aberto (imagem 640x360, ~4x por segundo, sem injeção no jogo).

A precisão depende da calibração; não foi testada em um PUBG real. Custo medido da comparação (8 modelos, build release, num servidor Linux): cerca de 4 ms por quadro, ou 1,6% de um núcleo a 4 quadros por segundo; a captura e a cópia do quadro pequeno ainda não foram medidas.

### Metadados e linha do tempo

- Cada clip ganha um `.json` com o mesmo nome: jogo, tipo, início, duração e todos os eventos que entraram no clip, com o segundo de cada um.
- Cada pasta de dia tem um `timeline.jsonl` com **todos** os eventos recebidos (hora, jogo, tipo, e se virou clip), inclusive os que o filtro deixou de fora.

### Partidas (CEP, o nosso provedor de eventos)

O CEP (Clutch Event Provider) é a camada que junta as fontes de cada jogo (Live Client API, GSI, tela) e entrega eventos padronizados, incluindo o início e o fim de cada partida. Com "Separar por partida" ligado, cada partida vira uma pasta:

```
<base>/<jogo>/<AAAA-MM-DD>/partida-01_14-32-10/
    14-35-02_kill.mp4 + .json   (o .json diz em que segundo da partida o clip começou)
    timeline.jsonl              (todos os eventos, um por linha)
    match.json                  (resumo da partida)
```

`timeline.jsonl`, por evento: `time` (relógio do PC), `match_t_secs` (segundos desde o início da partida), `game_time_secs` (relógio do próprio jogo, LoL), `round` (CS2), `kind`, `clipped` (virou clip ou o filtro ignorou).
`match.json`: início/fim e motivo do fim, `info` (LoL: campeão, modo, mapa; CS2: mapa e modo), contagem por tipo de evento e `clip_files` (cada clip com o segundo da partida em que começa e os eventos que contém).

Precisão: no LoL, o horário do evento vem do `EventTime` da própria API, então o clip fica centrado no momento real mesmo com a leitura a cada 1 s. No CS2, kills no aquecimento não geram clip. O CS2 reporta o fim da partida depois da última kill, então essa kill entra na partida certa.

Como cada jogo decide "é outra partida":
- **LoL:** a API local abre no começo da partida = começou; `GameEnd` ou o jogo fechando = terminou. Se o app abrir no meio da partida, ou a API cair e voltar, os eventos antigos são ignorados e a partida continua a mesma.
- **CS2:** mapa diferente ou placar zerado = nova (a passagem do aquecimento para a partida não conta); fase `gameover` = terminou. Regenere o arquivo de integração (`--print-cs2-cfg`) para o app receber o mapa.
- **PUBG:** sem API local. Início e fim vêm dos modelos de tela calibrados ("Início da partida", "Fim da partida", "Vitória"); sem eles a partida é inferida no primeiro evento. Também termina com o jogo fechando ou depois de 45 min sem eventos.
- Eventos fora de partida (ex.: clip manual na área de trabalho, ou a tecla no menu do jogo) vão para a pasta do dia e não abrem partida.
- Ao fechar o app, as partidas abertas são encerradas (`ended_by: "app_closed"`); se ele cair, ficam como `interrupted` na próxima abertura.

### Biblioteca (navegar partidas e clips)

Em `http://127.0.0.1:7878/biblioteca` (link "Biblioteca" no topo da tela de configuração): lista os dias, as partidas e os clips fora de partida; ao abrir uma partida, mostra o player, a linha do tempo (eventos como losangos, cheios = viraram clip, vazios = o filtro ignorou; clips como barras) e a tabela de eventos. Clicar num evento ou barra toca o clip. Cada clip tem o botão "Apagar", com confirmação: remove o `.mp4` e o `.json` dele (e tira a entrada do `match.json`); a linha do tempo da partida continua. Não dá para desfazer, e não há como apagar uma partida inteira por ali. Lê os 45 dias mais recentes de cada jogo.

### Temas

A tela de configuração tem 17 temas (seletor na barra lateral; o padrão é "Carta de registro"): Instrumentação, Carta de registro, Aviônica, Rack de áudio, Cartão perfurado, Suíço, Brutalista, Carta náutica, LCD portátil e Prancha de engenharia, mais as versões escuras dos sete temas claros. São só CSS dentro da própria página, sem imagens nem fontes externas. Comparação lado a lado: `docs/visual/opcoes.html`.

### Saúde das fontes e dados crus

Na tela de configuração, "Fontes de eventos" mostra, por jogo, o que a fonte está fazendo, há quanto tempo chegou o último dado e o último evento. Com "Gravar os dados crus" ligado, o que o LoL e o CS2 mandam é salvo em `%APPDATA%\clutch-replay\raw\<fonte>-<data>.jsonl` (até 20 MB por arquivo): é com esses arquivos que dá para criar testes com partidas reais.

Robustez: quando o jogo fecha, a partida dele termina; se o app cair no meio de uma partida, na próxima abertura ela é marcada `interrupted` no `match.json`.

## Segurança com anticheat

Não injeta DLL, não faz hook no DirectX e não lê a memória do jogo. Usa só APIs do
Windows (captura de tela, áudio por processo), as APIs que os próprios jogos expõem
(CS2 GSI, LoL Live Client Data) e:

- lista de processos por snapshot do Toolhelp, sem abrir o processo do jogo;
- atalho do clip manual por `RegisterHotKey` por padrão (sem ler o estado do teclado). Há um
  segundo modo, "leitura de teclado", em que a tecla continua chegando ao jogo, escolhido
  na tela de configuração.

Não há garantia contra nenhum anticheat; confira a política de terceiros de cada jogo.

## Áudio

Três modos: sem áudio, só o áudio do jogo (captura por processo) ou mixer com
jogo, sistema e microfone, com volume e mudo por fonte.

## Gatilho por voz (frase fixa)

Ouve uma frase que você treina (por exemplo "clipa isso") e salva um clip com os tempos do
gatilho manual. Usa `rustpotter` (Rust puro, offline). Na tela de configuração: grave de 3 a
10 amostras da frase, clique em Treinar e ative. Só escuta o microfone com um jogo aberto; o
áudio é processado na memória e nada é enviado. Só as amostras de treino ficam salvas em
`%APPDATA%\clutch-replay\voice`, e dá para apagá-las pela tela.

## Configuração

Abra `http://127.0.0.1:7878` (ou rode `clutch-replay --config`). A config fica em
`%APPDATA%\clutch-replay\config.toml`.

## Compilar (Windows)

```
cargo build --release
```

Requer Windows 10 2004+ para o áudio por processo.

## Testes

```
cargo test
```

## Usar o motor em outro app

A crate `clutch-core` (`crates/core`) tem tudo menos a interface: captura, buffer, áudio, gatilhos, partidas, clips e biblioteca. O passo a passo está em [docs/EMBUTIR.md](docs/EMBUTIR.md). Só o modelo de eventos e as partidas, sem captura, ficam em `clutch-cep`.

## Avisos na tela

**Vêm desligados: a janela do aviso pode causar lag no jogo quando aparece ou some.** Para ligar, use a aba Avisos.

Ao iniciar uma partida aparece um aviso pequeno no canto da tela: "Partida iniciada", o jogo, a tecla do replay manual e que os gatilhos automáticos salvam os replays. No F8 (ou voz) aparece "Salvando replay…". A cada replay gravado (manual ou automático): "Replay salvo", com o nome do arquivo. Ao encerrar: "Partida encerrada" com quantos replays foram salvos e o nome dos arquivos. Você escolhe o canto, o tamanho (pequeno, médio, grande), o tempo na tela, a margem e a opacidade na tela de configuração, com um botão "Testar".

- **Início:** LoL e CS2 avisam o início da partida; o PUBG, pelos modelos de tela (veja abaixo).
- **Fim:** quando o jogo avisa, quando o jogo fecha ou depois de 45 min sem eventos. O aviso espera o último clip ser gravado.
- **É uma janela comum** por cima do jogo (sem foco, o mouse passa por ela). Não entra no jogo nem desenha no quadro dele, então segue a regra de anticheat do app. Aparece em janela, tela cheia sem bordas e, em geral, na "tela cheia" do Windows 10/11 (DX11/DX12 com as otimizações de tela cheia).
- **Tela cheia exclusiva de verdade** (otimizações desligadas, ou CS2 com `-vulkan`): o Windows não deixa janela nenhuma por cima. O app percebe isso (`SHQueryUserNotificationState`), toca um som curto e mostra o aviso assim que a tela voltar. O som pode ser "só nesse caso", "sempre" ou "nunca".
- **PUBG:** o jogo não tem API local. O início e o fim vêm de modelos de tela que você calibra (tipos "Início da partida" e "Fim da partida", além de "Vitória"); sem eles, o início é a primeira ação reconhecida. Com "Gravar os dados crus" ligado o app também guarda as linhas novas do log local do PUBG (`TslGame.log`, só leitura) para descobrirmos se ele marca o início e o fim.
- Quem embute o motor recebe os mesmos acontecimentos (`Notice::MatchStarted`, `Notice::MatchEnded`) e pode desenhar o próprio aviso, desligando o nosso em `overlay.enabled`.

## Licença

MIT ([LICENSE](LICENSE)). Projeto de estudo e uso pessoal, com o código aberto para consulta; sem fins lucrativos.
Overwolf, Outplayed e GEP são marcas de terceiros, citadas só como referência; este projeto não é afiliado a eles.
