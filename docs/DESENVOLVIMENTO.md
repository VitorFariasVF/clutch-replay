# Desenvolvimento do Clutch Replay

Tudo o que quem for continuar o projeto precisa saber: ambiente, como compilar e testar, como conferir a interface sem tirar print por fora, como lançar uma versão, o mapa do código, as armadilhas conhecidas e o que **ainda não foi verificado**. Para usar o app, veja [COMO-USAR.md](COMO-USAR.md); para a visão do código, [ARQUITETURA.md](ARQUITETURA.md).

Estado quando este arquivo foi escrito: **versão 0.6.4** (release publicada no GitHub, repositório `VitorFariasVF/clutch-replay`).

## 1. O que é

Clipador automático de jogos para Windows, em Rust. Grava um buffer circular em RAM e salva os últimos segundos num MP4 quando um gatilho dispara (kill do CS2/LoL/PUBG, tecla F8, voz, marcador). Interface **nativa (egui 0.38, sem navegador nem servidor local de tela)**. Só Windows (a lógica de eventos compila e testa em Linux; captura e codificação não).

## 2. Montar o ambiente do zero

1. **Windows 10 versão 2004 ou mais novo** (o áudio por processo exige; o instalador exige `MinVersion=10.0.19041`).
2. **Rust estável** (o projeto foi desenvolvido com `rustc` 1.100, edição 2021) com o alvo `x86_64-pc-windows-msvc`: instale o `rustup` e as "Ferramentas de Build do Visual Studio" (componente C++/MSVC), que o `rustup` pede. O ícone vai dentro do `.exe` por `assets/clutch-replay.res`, que já está no repositório (`build.rs` só o liga no alvo MSVC); não precisa de `rc.exe`.
3. **Inno Setup 6** (instalado para o usuário em `%LOCALAPPDATA%\Programs\Inno Setup 6\ISCC.exe`) para gerar o instalador.
4. **Git** e a **CLI do GitHub (`gh`)**, autenticada (`gh auth login`), para publicar releases.
5. Nenhuma DLL nem ffmpeg: as dependências nativas (`windows`, `rustpotter`, `ureq`, `mp4`, `egui`...) vêm pelo Cargo.

Clonar: `git clone https://github.com/VitorFariasVF/clutch-replay` (a branch de trabalho foi a `nativo`; as versões fechadas são mescladas na `main` por PR).

## 3. Compilar e testar

A máquina de desenvolvimento era lenta: um `cargo build --release` leva uns 2 minutos, e os testes na primeira vez até 10.

```powershell
cargo test --workspace -j 4
cargo build --release -j 4
```

- **Feche o app antes de compilar**, senão o build falha com "Acesso negado (os error 5)" no `.exe`. Só há uma cópia do app por vez (trava de instância única).
- **Instalador:**
  ```powershell
  & "$env:LOCALAPPDATA\Programs\Inno Setup 6\ISCC.exe" /Q installer\clutch-replay.iss
  ```
  Gera `target\installer\ClutchReplay-Setup-X.Y.Z.exe`. Rode pelo PowerShell (em Git Bash as aspas do caminho com espaço dão "You may not specify more than one script filename").
- Testes que dependem de Windows ou de arquivos reais ficam como `#[ignore]` e rodam com `-- --ignored`.

## 4. Conferir a interface sem captura de tela externa

Capturar a tela por fora pode ser bloqueado; o app tem ferramentas próprias:

- `CLUTCH_PRINTS=<pasta>`: abre o app, tira prints de todas as telas (largo 1280x800 e estreito 760x640) e dos 8 temas, e fecha. Os PNG saem na pasta. Demora uns 4 minutos (cada tela espera 120 quadros). **Desliga as animações** durante os prints. Os passos estão em `Prints::new` em `src/native.rs`. No fim o app reinicia na bandeja (é o comportamento normal de fechar a janela sem jogo aberto), então o processo continua existindo.
- `CLUTCH_JANELA=LARGURAxALTURA`: abre a janela num tamanho dado.
- Testes ignorados que usam esses prints: `gif_dos_temas` (monta o GIF dos temas) e `bmps_do_instalador` (gera `assets/temas/*.bmp`, as prévias do instalador). Rode com `CLUTCH_PRINTS=<pasta> cargo test -p clutch-replay <nome> -- --ignored`.
- Testes ignorados com clips reais: `plays_a_real_clip`, `le_quadros_de_um_clip_real`, `corta_e_junta_clips_reais` (variável `CLUTCH_CLIP` com o caminho de um clip).
- `clutch-replay --replay <arquivo.jsonl> [--me Nome#TAG]` reprocessa dados crus do LoL/CS2 (gravados em Diagnóstico → "Gravar os dados crus").

As prévias mostram o layout parado; animações só se veem usando o app.

## 5. Como lançar uma versão (só quando o dono do projeto pedir)

1. Subir a versão em `Cargo.toml` e `crates/core/Cargo.toml` (o `Cargo.lock` se atualiza no build), `#define Ver` em `installer/clutch-replay.iss`, a linha "Versão X" do `README.md`; escrever `docs/releases/vX.Y.Z.md` (com a seção "Ainda sem teste de ponta a ponta"). Atualizar o Guia (`src/guide.rs`) e o manual se houver função nova.
2. `cargo test --workspace`, `cargo build --release`, gerar o instalador.
3. Commit, `git tag vX.Y.Z`, `git push origin <branch> vX.Y.Z` e
   ```powershell
   gh release create vX.Y.Z target\installer\ClutchReplay-Setup-X.Y.Z.exe --verify-tag --title "Clutch Replay X.Y.Z" --notes-file docs\releases\vX.Y.Z.md --latest
   ```
   (sem `--prerelease` numa versão fechada; **o auto-atualizador ignora pré-lançamentos**). Confira o `digest` do asset com o SHA-256 do arquivo local.
4. Levar para a `main` por PR (`gh pr create --base main --head <branch>`). **Não mesclar sem autorização explícita do dono**: o classificador de permissões bloqueia mesclar PR sem isso.
5. O auto-atualizador do app baixa pelo `/releases/latest`, confere o SHA-256 e instala com `/SILENT`. **Cada correção publicada precisa de número novo**: uma release com o mesmo número de uma já instalada não é oferecida (aprendido na 0.6.1, que teve de virar 0.6.2).

Commits: terminam com `Co-Authored-By: ...` do assistente quando feitos por ele. Se o Git não tiver identidade configurada, use `git -c user.name=... -c user.email=... commit`. Em descrições de PR criadas pelo assistente vai a linha de geração do Claude Code.

## 6. Layout do código

- `crates/cep`: eventos, partidas, arquivos (`matches.rs` é o coração), trackers de LoL e CS2, integração do CS2 (`cs2::install_cfg`, `gsi_cfg`), `replay`. Sem rede, sem vídeo, sem Windows. Veja [CEP.md](CEP.md).
- `crates/core` (`clutch-core`, o motor sem interface):
  - `capture/` (captura e encoder; `detect.rs` tem a lista `OTHER_GAMES`, `match_game`, `open_programs`, `worth_asking`, o candidato "é um jogo?"; `gpu`),
  - `audio/` (WASAPI, mixer),
  - `triggers/` (`lol`, `cs2`, `pubg` com o reconhecimento por tela e os modelos `Template`, `hotkey`, `voice`),
  - `clips/` (`saver`, `ring`, `edit.rs` para cortar e juntar MP4 sem recodificar, `mux`),
  - `library.rs` (listar/apagar partidas e clips, com validação de caminhos),
  - `setup.rs` (API do `Engine`: jogos treinados, modelos de tela, config, estado),
  - `overlay.rs` (avisos na tela e sons: `play_saved`, `beep`, `chiptune_wav`),
  - `base/config.rs` (configuração, presets, temas, validação), `engine.rs`.
- `src/` (o app): `native.rs` (janela, barra lateral, Início, modo de prints), `look.rs` (temas, componentes padronizados, `fade_in`, botões de tema e de animações, ícones desenhados), `settings.rs` (as 11 seções), `clips_view.rs` (Biblioteca), `player.rs` (Media Engine do Windows), `frames.rs` (leitor de quadros), `thumbs.rs`, `train.rs` (treino por quadro e validação), `train_tab.rs` (aba Treino), `pubg_view.rs` (calibração por print), `guide.rs` (Guia interativo), `share.rs` (copiar clip para a área de transferência), `pick.rs` (janela de arquivo/pasta do Windows), `update.rs`, `window.rs` (bandeja e trava de instância única), `autostart.rs`, `themes.css` (cores dos 8 temas).
- `installer/clutch-replay.iss` (Inno Setup com a página de **tema inicial** em Pascal), `assets/temas/*.bmp` (prévias do instalador), `assets/clutch-replay.ico/.res`.
- `docs/`: este arquivo, `COMO-USAR.md`, `ARQUITETURA.md`, `CEP.md`, `EMBUTIR.md`, `IDEIAS.md`, `releases/vX.Y.Z.md` (notas de cada versão), `visual/` (protótipos HTML antigos).

**Configuração em um lugar:** `Config` (serde, `#[serde(default)]` em tudo, então campos novos não quebram arquivos antigos). Campos recentes: `animations`, `game_names`, `screen_games_on`, `overlay.volume`. Validação em `Config::validate`.

**Reconhecimento por tela:** `Template` (`id`, `kind`, `x/y/w/h`, `threshold`, `px`, `name`, `enabled`) guardado como JSON em `%APPDATA%\clutch-replay\tela\<jogo>\refs` (PUBG em `pubg\refs`). Só vale com `Config::screen_on(jogo)` (chave geral + jogo); a leitura usa `active_templates` (só os ligados). Limite de 8 modelos por jogo (`MAX_TEMPLATES`).

## 7. Armadilhas conhecidas

- **Heredoc do Bash perde barras invertidas**: scripts com `\` falham. Escreva o arquivo com a ferramenta de arquivos e rode, ou edite por script (Python/Node) exigindo que o trecho trocado seja **único**.
- O Git avisa de LF/CRLF; as edições preservam o fim de linha existente.
- `panic = "abort"` no release: um panic derruba o processo. O app chama `FreeConsole` e zera os handles padrão (senão abrir outro programa falha com "os error 6", que já quebrou a atualização na 0.3.x).
- Fechar a janela sem jogo aberto **reinicia o app na bandeja** (devolve memória); com jogo aberto não reinicia. Por isso um processo de teste não "termina" ao fechar a janela: espere os arquivos, não o processo.
- O instalador usa `AppMutex`, então fecha/pede para fechar o app; `[Run]` reabre o app depois da instalação silenciosa.
- **API do egui 0.38 (mudou):** `Panel::left`, `Popup::menu`, `request_screenshot`, `content_rect`, `TextureHandle::resolution` (não `size`), `ui.scope_id`, `Id::unique`. O crate `windows` é o 0.61 (features por módulo; às vezes é preciso achar onde a função mora, por exemplo `MessageBeep` em `System::Diagnostics::Debug`, `waveOutSetVolume` em `Media::Audio`).
- **Não feche o app nem instale com jogo aberto:** a gravação (buffer) se perde. Verifique processos (`cs2`, `TslGame`, `League of Legends`...) antes de instalar ou de rodar o modo de prints.
- `pick::pick` (janela de arquivo do Windows) **bloqueia**: chame numa thread à parte.
- Fonte única (Arial do Windows) em todos os temas; o negrito é a família `negrito`. Texto desenhado com `painter.text` e `bold(13.0)` saiu com serifa no Alto contraste claro (cabeçalho "Tipo/Hora" da lista); a 0.6.0 trocou para 14,0, **mas a causa não foi reproduzida e a correção não foi conferida na tela**.
- Texturas: `ctx.load_texture` com nome repetido substitui a anterior (usado no quadro do ponto clicado do treino).
- O classificador de permissões do ambiente do assistente bloqueou: captura de tela por PowerShell, encerrar o app do usuário sem autorização e mesclar PR sem autorização. Quando bloquear, pare e peça ao dono; não contorne.

## 8. Regras de trabalho

- Responder em **português do Brasil, com todos os acentos**; mesmo vale para textos do app e da documentação.
- **Não commitar, enviar nem publicar sem pedido explícito** (o dono costuma dizer "pode publicar", "pode mesclar").
- **Seja honesto sobre o que não foi verificado:** nas notas de versão, sempre uma seção "Ainda sem teste de ponta a ponta"; ao relatar, diga o que não foi testado.
- Menor mudança que resolve (estilo "Ponytail"): sem abstração nem opção que ninguém pediu; teste automático para lógica nova.
- Não acessar a tela do dono sem necessidade; para conferir a interface, use o modo de prints e os logs.
- Padrão visual: **tudo no padrão do app** (cores e componentes de `look.rs`, botões sem contorno e de altura única de 32 px, linhas `look::row`, cartões `look::card`). O tema **Rack de áudio é a referência e o padrão**: não mexer no desenho dele (a borda dele é isenta do reforço de contraste). Há um botão de ícone de tema, e o instalador escolhe o tema inicial.

## 9. O que NÃO está verificado (pendências)

- **Página de tema do instalador** (só se sabe que o script compila; a janela do instalador nunca foi aberta).
- **Captura que reabre** quando o jogo muda de resolução (0.5.1): é uma **hipótese**. Os clips de CS2 de 2026-12-07 tinham a imagem em 640x640 no canto de um quadro 1280x960 preto (CS2 em tela cheia 1280x960, monitor 2560x1440). Falta jogar CS2 e ver no log a linha `[rec] a imagem do monitor agora tem` ou `[rec] o jogo mudou de tela`. Se o clip sair pequeno de novo, pedir o log.
- Som de clip salvo (bipe, retrô, voz) em **volumes diferentes**, e o aviso pixelado, **com jogo aberto**; a voz depende de haver voz do Windows instalada. O bipe do sistema pode não obedecer ao volume do app em todas as versões do Windows.
- **Leitura de tela ao vivo:** a versão mais leve e a cópia do quadro sem esperar foram feitas, mas o ganho de FPS **não foi medido**.
- **Aba Treino** com um jogo novo e clip real, o quadro do ponto clicado, certo/errado e a sugestão de exigência: a lógica tem testes, a interface não foi usada à mão. Também: se a leitura de tela ignora de fato um gatilho desligado, com jogo aberto.
- **Animações** (fade, barra lateral, hover) e a **Biblioteca em janela pequena** (vídeo que encolhe e some, filtros em linhas), usados à mão: não verificado. As prévias parciais mostraram o layout parado.
- **Dias recolhíveis, filtro por dia e exclusão de várias partidas** na Biblioteca: sem teste automático nem uso à mão.
- **Atualização automática** de versões antigas (0.5.2) para as novas não foi vista funcionando.
- Os temas além do Rack de áudio e do Alto contraste foram medidos (contraste), mas não revistos um a um depois da padronização.
- O app instalado chegou a usar cerca de 1 GB de memória depois de uma sessão de jogo: **não foi investigado** (o buffer e as miniaturas contam, mas não se sabe se há acúmulo).
- Lista de programas abertos (aba Treino) só foi testada fora de jogo.

## 10. Ideias futuras

Ver [IDEIAS.md](IDEIAS.md), seção "Ainda não": versão menor do clip para o Discord (recodificar), corte e junção com recodificação, áudio em faixas separadas, formato vertical. Sugestões da revisão de UX (nota 70/100) **não implementadas**: ordenar clips do mais novo para o mais antigo, lembrar a última partida/clip, mais atalhos de teclado, avisos de "Salvo", estados vazios melhores, alvos de clique de 32 px, foco por teclado nas linhas, ícones de seção com sentido, Início com o estado da gravação em destaque. Itens que ficaram de fora das animações: transições em botões comuns do egui (o hover deles não anima).

## 11. Histórico das versões

| Versão | O que entrou |
|---|---|
| 0.2.0 a 0.3.x | motor, gatilhos do LoL e CS2, áudio, gatilho por voz, atualização automática (0.3.5), jogos fora da lista, limite de espaço, guia e janelas no tema (ver `docs/releases/`) |
| 0.4.0 | interface nativa, sem navegador; player com linha do tempo; app volta para a bandeja ao fechar a janela |
| 0.5.0 | biblioteca completa (busca, favoritos, renomear, mover, lote, juntar, excluir partida), player com corte, treino de gatilhos por vídeo, clip longo e marcador, limpeza assistida, miniaturas |
| 0.5.1 | visual responsivo, barra recolhível, player do Windows para assistir, captura que reabre |
| 0.5.2 | som e aviso pixelado ao salvar clip |
| 0.5.5 (pulou 0.5.3 e 0.5.4) | 8 temas, botões sem contorno e com altura única, botão de tema com ícone, tema inicial no instalador, README de instalação |
| 0.6.0 | aba Treino (jogo novo, gatilho com nome, validação certo/errado, lista com interruptores), animações com botão para desligar, Guia interativo, Biblioteca (dias recolhíveis, filtro por dia, seleção de várias partidas), "Avisos visuais e sonoros" |
| 0.6.1 | volume dos sons; assistir dentro do app como primeira opção (a release foi substituída; veja a armadilha de números repetidos) |
| 0.6.2 | o mesmo da 0.6.1, com número novo para o atualizador oferecer |
| 0.6.3 | vídeo da Biblioteca limitado à altura da janela (some em janela baixa), filtros em linhas na janela estreita, cartões do Início que usam a largura, transições |
| 0.6.4 | documentação completa: manual (`COMO-USAR.md`), este arquivo, Guia do app completo |

Notas detalhadas de cada versão: `docs/releases/`.
