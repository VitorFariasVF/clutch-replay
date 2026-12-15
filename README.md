# Clutch Replay

Clipador automático de jogos, leve, **em Rust** (Windows). Grava um buffer circular
e salva os últimos segundos quando algo acontece, como o Outplayed, sem o Overwolf.

> Versão 0.6.4. Testada em um PC com Windows, CS2, LoL e TFT; o PUBG, a aba Treino com um jogo novo, as animações e a página de tema do instalador ainda não têm teste de ponta a ponta (veja o fim de [COMO-USAR.md](docs/COMO-USAR.md)).

**Primeira vez aqui?** Leia o **[manual completo, COMO-USAR.md](docs/COMO-USAR.md)** (cada tela e função, para que serve e como usar). Quer mexer no código? Leia **[DESENVOLVIMENTO.md](docs/DESENVOLVIMENTO.md)**.

## Instalar

1. Abra a página de downloads e clique em **[Instalar a última versão](https://github.com/VitorFariasVF/clutch-replay/releases/latest)**.
2. Em **Assets**, clique em `ClutchReplay-Setup-X.Y.Z.exe` para baixar e execute o arquivo.
3. Quer outra versão? Clique em **[Ver todas as versões](https://github.com/VitorFariasVF/clutch-replay/releases)**, escolha a que quiser e baixe o instalador dela, na mesma lista de Assets.

Detalhes:
- Precisa do Windows 10 versão 2004 ou mais novo (por causa do áudio por processo).
- Instala só para o seu usuário, sem pedir administrador. Não mexe nos seus clips nem na configuração.
- Na primeira instalação há uma página para **escolher o tema inicial**, com uma prévia de cada um. Em atualizações ela não aparece, e o seu tema continua o mesmo.
- O instalador não é assinado digitalmente, então o Windows pode mostrar um aviso de aplicativo não reconhecido. Se aparecer, clique em "Mais informações" e depois em "Executar assim mesmo".
- Depois de instalado, o app abre pelo ícone perto do relógio.

## O que o Clutch Replay tem

- **Gravação leve e contínua:** guarda os últimos segundos do jogo em memória, com o encoder de vídeo da sua placa (NVIDIA, AMD ou Intel), e só grava no disco quando há um gatilho.
- **Gatilhos:** clips automáticos (kill, multikill, assistência, morte, objetivo e outros, por jogo), tecla de clip manual (F8), clip longo e marcador de momento (opcionais) e gatilho por voz.
- **Jogos:** CS2, LoL e PUBG, mais qualquer jogo que você adicionar (e dezenas reconhecidos pelo processo). Nos jogos sem eventos, F9 marca o início e o fim da partida, e dá para treinar o reconhecimento por tela.
- **Início:** estado do jogo e do áudio, botão para salvar um clip na hora, interruptores dos clips automáticos e os últimos clips (abrem dentro do app).
- **Biblioteca:** partidas e clips organizados por dia e jogo, com busca, filtros (jogo, evento, dia, favoritos), dias recolhíveis, seleção de várias partidas, favoritos, renomear, mover, resumo e linha do tempo da partida, juntar os clips de uma partida e apagar partida (com ou sem os clips).
- **Treino de jogos novos:** a aba Treino ensina o app a reconhecer o aviso de um jogo (kill, vitória...) numa gravação sua: você escolhe o processo e o nome do jogo, um vídeo e um quadro, marca a área, dá nome ao gatilho e valida no vídeo. Os jogos treinados aparecem numa lista com interruptor por jogo e por gatilho.
- **Animações:** transições suaves entre telas e no realce da navegação, com botão para desligar (deixa o app mais leve).
- **Player:** assistir dentro do app (ou no player do Windows), com velocidade, quadro a quadro, tela cheia, corte sem recodificar e treino de gatilhos.
- **Áudio:** jogo, sistema e microfone com volume e medidor por fonte.
- **Guia de uso interativo** dentro do app (busca, seções e atalhos para as telas) e **configurações** em 11 seções, salvas na hora, com busca e botão Desfazer.
- **Avisos de clip salvo:** som (bipe, retrô de 8 bits ou voz) com volume ajustável e aviso na tela, em estilo padrão ou pixelado.
- **Aparência:** 8 temas, o Rack de áudio como padrão, e layout que se adapta ao tamanho da janela.
- **Cuidados:** limpeza assistida de espaço (o app nunca apaga clips sozinho), aviso quando o limite de espaço é passado e nenhum código injetado no jogo.

## Atualização

O app consulta as releases deste repositório ao abrir e a cada 6 h (nunca com jogo aberto), baixa o instalador novo, confere o SHA-256 e mostra o botão "Instalar agora". Com um jogo aberto, o app pergunta antes de parar a gravação, instala sem janela e volta na bandeja. Para uma versão ser oferecida, a release não pode ser pré-lançamento e precisa do arquivo `ClutchReplay-Setup-X.Y.Z.exe`.

## Documentação

- **[Como usar (manual completo)](docs/COMO-USAR.md):** instalação, cada tela e função, configurações, jogos, atalhos, solução de problemas e limites.
- **[Desenvolvimento](docs/DESENVOLVIMENTO.md):** ambiente, compilar e testar, lançar uma versão, mapa do código, armadilhas, pendências e histórico.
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

Na janela do app, cada jogo tem sua própria lista (como no Outplayed): kill, multikill, assistência, morte e objetivo. Só o que está marcado gera clip automático. Disponível por jogo: CS2 (kill, multikill, assistência, morte), LoL (kill, multikill, assistência, morte, objetivo, first blood, ace, vitória, derrota), PUBG (kill, derrubou, headshot, morte, foi derrubado, vitória).

### PUBG: calibração

O PUBG não tem API local, então o app compara uma região do quadro com modelos que você cria:
1. Em partida, quando o aviso (kill/morte/vitória) aparecer, aperte a tecla do clip manual: os últimos ~12 s ficam guardados como quadros pequenos.
2. Na janela do app, clique no quadro, arraste um retângulo em volta do aviso, escolha o tipo e salve.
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

Na janela do app, "Biblioteca" lista as partidas e os clips fora de partida, com filtros por jogo e evento e ordenação por tipo, hora, duração ou tamanho. "Assistir" abre o clip no player do próprio app, com a linha do tempo dos eventos, velocidade, quadro a quadro, corte e treino de gatilhos; "Abrir no player do Windows" usa o programa padrão. Nos jogos sem reconhecimento, F9 (configurável) ou o botão no Início marca o início e o fim da partida. "Excluir partida" remove a separação e move os clips para a pasta do dia, sem apagá-los. "Apagar" pede confirmação e remove o `.mp4` e o `.json` dele; não dá para desfazer.

### Temas

São 8 temas: Rack de áudio (o padrão), Rack claro, Grafite azul, Neve azul, Floresta, Âmbar e dois de alto contraste (escuro e claro). Troque pelo botão de paleta na barra lateral ou em Configurações → Sistema; o tema inicial também se escolhe na instalação. Quem usava um dos 17 temas antigos passa sozinho para o parecido. Botões e campos não têm contorno, menos nos temas de alto contraste. As cores ficam em `src/themes.css`.

### Saúde das fontes e dados crus

Na janela do app, "Fontes de eventos" mostra, por jogo, o que a fonte está fazendo, há quanto tempo chegou o último dado e o último evento. Com "Gravar os dados crus" ligado, o que o LoL e o CS2 mandam é salvo em `%APPDATA%\clutch-replay\raw\<fonte>-<data>.jsonl` (até 20 MB por arquivo): é com esses arquivos que dá para criar testes com partidas reais.

Robustez: quando o jogo fecha, a partida dele termina; se o app cair no meio de uma partida, na próxima abertura ela é marcada `interrupted` no `match.json`.

## Segurança com anticheat

Não injeta DLL, não faz hook no DirectX e não lê a memória do jogo. Usa só APIs do
Windows (captura de tela, áudio por processo), as APIs que os próprios jogos expõem
(CS2 GSI, LoL Live Client Data) e:

- lista de processos por snapshot do Toolhelp, sem abrir o processo do jogo;
- atalho do clip manual por `RegisterHotKey` por padrão (sem ler o estado do teclado). Há um
  segundo modo, "leitura de teclado", em que a tecla continua chegando ao jogo, escolhido
  na janela do app.

Não há garantia contra nenhum anticheat; confira a política de terceiros de cada jogo.

## Áudio

Três modos: sem áudio, só o áudio do jogo (captura por processo) ou mixer com
jogo, sistema e microfone, com volume e mudo por fonte.

## Gatilho por voz (frase fixa)

Ouve uma frase que você treina (por exemplo "clipa isso") e salva um clip com os tempos do
gatilho manual. Usa `rustpotter` (Rust puro, offline). Na janela do app: grave de 3 a
10 amostras da frase, clique em Treinar e ative. Só escuta o microfone com um jogo aberto; o
áudio é processado na memória e nada é enviado. Só as amostras de treino ficam salvas em
`%APPDATA%\clutch-replay\voice`, e dá para apagá-las pela tela.

## Configuração

Abra a janela pelo ícone perto do relógio. A configuração fica em
`%APPDATA%\clutch-replay\config.toml`. A interface é nativa (egui): não há navegador nem servidor local de tela.

## Compilar (Windows)

```
cargo build --release
```

Requer Windows 10 2004+ para o áudio por processo. O passo a passo completo (ambiente, testes, instalador, como lançar uma versão) está em [docs/DESENVOLVIMENTO.md](docs/DESENVOLVIMENTO.md).

## Testes

```
cargo test
```

## Usar o motor em outro app

A crate `clutch-core` (`crates/core`) tem tudo menos a interface: captura, buffer, áudio, gatilhos, partidas, clips e biblioteca. O passo a passo está em [docs/EMBUTIR.md](docs/EMBUTIR.md). Só o modelo de eventos e as partidas, sem captura, ficam em `clutch-cep`.

## Avisos visuais e sonoros

**Vêm desligados: a janela do aviso pode causar lag no jogo quando aparece ou some.** Para ligar, use Configurações → Avisos visuais e sonoros. O **som de clip salvo** (bipe do Windows, melodia retrô de 8 bits ou voz dizendo "Clipe salvo") não abre janela, não pesa no jogo e funciona mesmo com os avisos desligados. O aviso na tela pode ter o estilo padrão ou o pixelado.

Ao iniciar uma partida aparece um aviso pequeno no canto da tela: "Partida iniciada", o jogo, a tecla do replay manual e que os gatilhos automáticos salvam os replays. No F8 (ou voz) aparece "Salvando replay…". A cada replay gravado (manual ou automático): "Replay salvo", com o nome do arquivo. Ao encerrar: "Partida encerrada" com quantos replays foram salvos e o nome dos arquivos. Você escolhe o canto, o tamanho (pequeno, médio, grande), o tempo na tela, a margem e a opacidade na janela do app, com um botão "Testar".

- **Início:** LoL e CS2 avisam o início da partida; o PUBG, pelos modelos de tela (veja abaixo).
- **Fim:** quando o jogo avisa, quando o jogo fecha ou depois de 45 min sem eventos. O aviso espera o último clip ser gravado.
- **É uma janela comum** por cima do jogo (sem foco, o mouse passa por ela). Não entra no jogo nem desenha no quadro dele, então segue a regra de anticheat do app. Aparece em janela, tela cheia sem bordas e, em geral, na "tela cheia" do Windows 10/11 (DX11/DX12 com as otimizações de tela cheia).
- **Tela cheia exclusiva de verdade** (otimizações desligadas, ou CS2 com `-vulkan`): o Windows não deixa janela nenhuma por cima. O app percebe isso (`SHQueryUserNotificationState`), toca um som curto e mostra o aviso assim que a tela voltar. O som pode ser "só nesse caso", "sempre" ou "nunca".
- **PUBG:** o jogo não tem API local. O início e o fim vêm de modelos de tela que você calibra (tipos "Início da partida" e "Fim da partida", além de "Vitória"); sem eles, o início é a primeira ação reconhecida. Com "Gravar os dados crus" ligado o app também guarda as linhas novas do log local do PUBG (`TslGame.log`, só leitura) para descobrirmos se ele marca o início e o fim.
- Quem embute o motor recebe os mesmos acontecimentos (`Notice::MatchStarted`, `Notice::MatchEnded`) e pode desenhar o próprio aviso, desligando o nosso em `overlay.enabled`.

## Licença

MIT ([LICENSE](LICENSE)). Projeto de estudo e uso pessoal, com o código aberto para consulta; sem fins lucrativos.
Overwolf, Outplayed e GEP são marcas de terceiros, citadas só como referência; este projeto não é afiliado a eles.
