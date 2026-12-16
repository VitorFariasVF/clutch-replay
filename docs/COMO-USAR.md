# Como usar o Clutch Replay

Manual completo, para quem nunca viu o app. Ele descreve cada tela e cada função: o que é, para que serve, como usar, os valores padrão e os limites. O mesmo conteúdo, em resumo, está no **Guia de uso** dentro do app (barra lateral, botão `?`).

> Este manual descreve a versão 0.6.4 e foi conferido contra o código. O que nunca foi testado de ponta a ponta (com jogo real, instalador aberto, etc.) está marcado como **não verificado** na seção [Limites e avisos honestos](#limites-e-avisos-honestos).

## Sumário

1. [O que é e para que serve](#1-o-que-é-e-para-que-serve)
2. [Instalação e atualização](#2-instalação-e-atualização)
3. [Primeiros passos](#3-primeiros-passos)
4. [A janela, a bandeja e a barra lateral](#4-a-janela-a-bandeja-e-a-barra-lateral)
5. [Início](#5-início)
6. [Biblioteca](#6-biblioteca)
7. [Aba Treino (jogos novos)](#7-aba-treino-jogos-novos)
8. [Guia de uso](#8-guia-de-uso)
9. [Configurações, seção por seção](#9-configurações-seção-por-seção)
10. [Jogos suportados](#10-jogos-suportados)
11. [Atalhos de teclado](#11-atalhos-de-teclado)
12. [Gatilho por voz](#12-gatilho-por-voz)
13. [Áudio](#13-áudio)
14. [Desempenho e FPS](#14-desempenho-e-fps)
15. [Temas e animações](#15-temas-e-animações)
16. [Onde ficam os dados](#16-onde-ficam-os-dados)
17. [Linha de comando](#17-linha-de-comando)
18. [Solução de problemas](#18-solução-de-problemas)
19. [Limites e avisos honestos](#limites-e-avisos-honestos)

---

## 1. O que é e para que serve

O Clutch Replay é um clipador automático de jogos para Windows. Enquanto você joga, ele grava continuamente, **só na memória (RAM)**, os últimos segundos de vídeo e áudio. Quando algo acontece (uma kill, uma morte, uma tecla que você aperta, uma frase que você fala), ele salva no disco os segundos de antes e de depois desse momento, num arquivo MP4. Nada vai para o disco até existir um gatilho.

- **Finalidade:** guardar jogadas sem ter de gravar a partida inteira e sem editar nada depois.
- **Como grava:** captura de tela do Windows (Windows Graphics Capture), codificação H.264 pelo hardware da placa de vídeo (NVIDIA, AMD ou Intel) e áudio AAC. O clip é cortado do buffer **sem recodificar**.
- **O que não faz:** não injeta código no jogo, não lê a memória do jogo e não desenha dentro do jogo. Usa só APIs do Windows e as APIs que os próprios jogos oferecem (CS2 e LoL). Isso **não é garantia contra nenhum anticheat**: confira a política de cada jogo.
- **Tudo é local:** nada é enviado pela internet, a não ser a consulta de atualizações ao GitHub.

## 2. Instalação e atualização

**Requisitos**
- Windows 10 versão 2004 (build 19041) ou mais novo (o áudio por processo do jogo exige).
- Placa de vídeo com encoder H.264 por hardware (NVIDIA, AMD ou Intel).

**Instalar**
1. Abra a página de releases: https://github.com/VitorFariasVF/clutch-replay/releases/latest
2. Em **Assets**, baixe `ClutchReplay-Setup-X.Y.Z.exe` e execute.
3. Na **primeira** instalação aparece a página **Tema inicial**, com uma prévia de cada um dos 8 temas. Em atualizações e na instalação silenciosa ela não aparece, e o seu tema continua o mesmo.
4. Opções do instalador (ambas desmarcadas por padrão): atalho na área de trabalho e "Iniciar com o Windows (em segundo plano)".

Detalhes: instala só para o seu usuário (em `%LOCALAPPDATA%\Programs\Clutch Replay`), sem pedir administrador, e não mexe nos seus clips nem na configuração. O instalador **não é assinado digitalmente**: o Windows pode mostrar "aplicativo não reconhecido". Clique em "Mais informações" e "Executar assim mesmo". O instalador fecha o app antes de instalar (ele usa a mesma trava de instância única do app).

**Atualização automática**
- O app consulta as releases do repositório ao abrir (uns 20 segundos depois) e a cada 6 horas. **Com jogo aberto ele não consulta nem baixa nada** (baixar poderia causar lag); só tenta de novo 10 minutos depois.
- Só oferece releases **que não são pré-lançamento** e que tenham o arquivo `ClutchReplay-Setup-X.Y.Z.exe`. O download vem por HTTPS **só do repositório oficial** e o app confere o **SHA-256** informado pelo GitHub antes de instalar.
- Quando há versão nova, aparece o botão **Instalar agora** em Configurações → Sistema. Com jogo aberto, o app pergunta antes de parar a gravação; a instalação é silenciosa e o app volta na bandeja.
- **Verificar agora** (em Sistema) força a consulta.
- Uma release com o **mesmo número** de uma já instalada não é oferecida. Por isso cada correção publicada ganha um número novo.

**Desinstalar:** pelo painel "Aplicativos" do Windows. Os clips e a configuração (`%APPDATA%\clutch-replay`) **não** são apagados.

## 3. Primeiros passos

1. Instale e abra o app: ele fica no ícone perto do relógio (às vezes atrás da seta ^).
2. Abra o jogo. O app detecta pelo nome do processo e começa a gravar o buffer. O card "Jogo detectado" no Início mostra o jogo.
3. Aperte **F8** para salvar um clip manual. Os segundos de antes e de depois dependem do perfil de vídeo (padrão "Equilibrado": 30 s antes e 6 s depois no manual).
4. Os clips aparecem no **Início** (últimos 8) e na **Biblioteca**, e tocam dentro do app.
5. Nos jogos com eventos (LoL, CS2), os clips automáticos funcionam sozinhos (no CS2, instale antes a integração: Configurações → Jogos).

Padrões de fábrica: perfil Equilibrado (60 FPS, 8 Mbps, buffer de 60 s), áudio só do jogo, clips automáticos ligados, avisos na tela desligados, som de clip salvo "Retrô", tema Rack de áudio.

## 4. A janela, a bandeja e a barra lateral

- **Bandeja:** o app vive no ícone perto do relógio. Clique para abrir a janela; botão direito mostra **Abrir** e **Encerrar**. **Fechar a janela não para a gravação.**
- **Sem jogo aberto**, fechar a janela reinicia o app na bandeja para devolver a memória que o driver de vídeo segura. Com jogo aberto isso não acontece (o buffer seria perdido).
- **Uma cópia só:** abrir o app de novo traz a janela que já está aberta.
- **Barra lateral:** Início, Biblioteca, Treino, Configurações (com o submenu das 11 seções, que se mostra e recolhe pela setinha) e Guia de uso. No rodapé: o botão de **tema** (paleta), o botão de **animações** (brilho, riscado quando desligado) e o estado do jogo ("Aguardando um jogo" ou "CS2 detectado").
- **Recolher:** a seta no topo da barra recolhe a barra para só ícones (e a expande de volta). Com a janela estreita (menos de 820 pontos de largura) a barra vira ícones automaticamente e as telas se empilham.
- Tamanho mínimo da janela: 700 x 480.

## 5. Início

A tela inicial resume o estado e dá atalhos.

- **"Programa em tela cheia: X. É um jogo?"**: aparece quando um programa desconhecido fica em tela cheia. **É um jogo** adiciona o executável à lista de jogos (grava com F8 e voz, numa pasta com o nome do executável). **Não é** o ignora para sempre. Dá para desfazer em Configurações → Jogos.
- **Status:** três cards: *Jogo detectado*, *Áudio dos clips* (estado da fonte de áudio) e *Clip manual* (a tecla, ou "Desligado").
- **Salvar clip agora:** o mesmo que apertar F8, sem teclado.
- **Iniciar partida / Encerrar partida:** só aparece num jogo sem eventos próprios. Marca o início e o fim da partida à mão (igual a F9).
- **Clips automáticos:** interruptor geral e as caixas CS2, LoL e PUBG, para ligar ou desligar os automáticos de cada jogo sem abrir as configurações.
- **Últimos clips:** os 8 mais recentes, em cartões com miniatura. Clicar abre o clip **dentro do app** (na Biblioteca, já tocando).

## 6. Biblioteca

Lista as **partidas** e os **clips soltos** (fora de partida) e toca os clips.

**Painel da esquerda (partidas e clips)**
- **Busca:** por nome, jogo, campeão, mapa ou data.
- **Filtros:** *Todos os jogos*, *Todos os eventos* (kill, morte...), *Todos os dias* e a caixa *Só favoritos*. O contador mostra quantas partidas e clips estão visíveis.
- **Atualizar lista** relê o disco.
- **Dias recolhíveis:** o cabeçalho de cada dia (por exemplo "▼ 2026-12-10 · Counter-Strike 2") recolhe e abre as partidas daquele dia ao clicar (▼ aberto, ► recolhido).
- **Selecionar várias partidas:** cada partida tem uma caixa. **Marcar partidas** marca todas as visíveis; **Limpar** desmarca; **Excluir N** exclui as marcadas (pergunta se mantém os clips, que vão para a pasta do dia, ou apaga também os clips; não dá para desfazer a segunda opção).

**Painel da direita (a partida escolhida)**
- Cabeçalho com nome, data e jogo, e os botões **Renomear** (volta ao nome padrão se vazio), **Juntar clips** (cria um vídeo só com os clips da partida, em ordem, **sem recodificar**; só junta clips com a mesma resolução; os originais ficam) e **Excluir partida** (só quando a partida terminou).
- **Resumo:** duração, quantidade de clips e de eventos por tipo, e a **linha do tempo** da partida, com todos os eventos (os que viraram clip e os que o filtro deixou de fora). Clicar num marcador escolhe o clip.
- **Vídeo:** clicar na prévia, em **Assistir** ou dar duplo clique numa linha abre o clip **dentro do app** (a primeira visualização é sempre no app). O vídeo ocupa no máximo 35% da altura da janela para a lista de clips continuar visível; em janela baixa demais o vídeo sai da página e **Assistir** toca em tela cheia. **Abrir no player do Windows** usa o programa padrão do seu PC. **Abrir a pasta** abre o Explorador.
- **Player do app:** barra de progresso com os eventos marcados; −5 s e +5 s; quadro a quadro (‹ quadro, quadro ›); velocidade 0,1x, 0,25x, 0,5x, 1x, 1,5x e 2x; volume; **Tela cheia** (ou duplo clique no vídeo; **Esc** sai). Teclado: **Espaço** pausa/toca, **←** e **→** voltam e avançam 5 s.
- **Corte:** com o vídeo no ponto certo, **Marcar início** e **Marcar fim**, depois **Salvar corte**. Cria **outro arquivo** com o trecho; o original não muda. O corte começa no quadro-chave anterior ao início (até 2 s antes), porque não há recodificação.
- **Treinar gatilho:** pausa no aviso e abre o treino de reconhecimento por tela (veja [a aba Treino](#7-aba-treino-jogos-novos)).

**Lista de clips da partida**
- Colunas **Tipo**, **Hora**, **Duração** e **Tamanho**; clicar no título ordena (outra vez inverte).
- Em cada linha: caixa de seleção (ação em lote), estrela (favorito), **Assistir** e **Mais**. Em **Mais**: renomear, mover para outra partida (ou para a pasta do dia), copiar para colar no Discord (Ctrl+V na conversa) e apagar.
- **Marcar todos** e, com clips marcados, as ações em lote **Favoritar**, **Mover** e **Apagar marcados**. Apagar remove o `.mp4` e o `.json` do clip e **não dá para desfazer**.

**Partidas:** com "Separar por partida" ligado (padrão), cada partida vira uma pasta com os clips, `timeline.jsonl` e `match.json`. Nos jogos sem reconhecimento, **F9** marca início e fim. Detalhes técnicos no [README](../README.md#partidas-cep-o-nosso-provedor-de-eventos).

## 7. Aba Treino (jogos novos)

**Finalidade:** ensinar o app a reconhecer o **aviso que aparece na tela** de um jogo que não tem API de eventos (a kill, a vitória, a morte...), usando uma gravação sua. Depois disso o jogo gera clips automáticos pelo reconhecimento da tela.

**Treinar um jogo novo (passo a passo, 3 passos)**
1. **Jogo.** Clique em **Treinar um jogo novo**. Escolha o **processo** na lista de programas abertos (só aparecem os que têm janela visível; use **Atualizar** para refazer a lista) ou digite o nome do executável (por exemplo `jogo.exe`). Dê um **nome** para o jogo (até 40 caracteres): é o nome da lista; pode mudar depois, o processo não. **Continuar** adiciona o jogo à lista, com o reconhecimento **desligado**.
2. **Vídeo e quadro.** Escolha um clip da Biblioteca (de qualquer jogo) ou **Escolher arquivo…** (um vídeo seu). Mova o controle até o **segundo** em que o aviso está visível e clique em **Usar este quadro**.
3. **Marcar e validar.** Arraste um retângulo **em volta do aviso** (o texto ou o ícone, não uma área lisa: ela precisa de contraste; mínimo 16x8 pontos, no máximo 40 mil pixels). Dê um **nome ao gatilho** (por exemplo "Ace"), escolha o **tipo** (Kill, Derrubou inimigo, Headshot, Morte, Foi derrubado, Vitória, Início da partida, Fim da partida) e a **exigência** (0,50 a 0,99; maior = mais exigente; padrão 0,80). Clique em **Testar no vídeo**: o app anda pelo vídeo (2 quadros por segundo) e lista onde reconheceria o aviso. **Clique no tempo** de cada ponto para ver o quadro e marque **✔ Certo** ou **✖ Errado**. Com certos e errados marcados, o app sugere a exigência que separa os dois (**Aplicar e testar de novo**) ou avisa que os errados se parecem com os certos (marque outra área). **Salvar modelo** só funciona com o gatilho nomeado e **pelo menos um ponto marcado como certo**; mexer na área ou na exigência zera o teste. **Concluir** volta à lista.

**Lista "Gatilhos automáticos"**
- **Reconhecimento por tela:** chave geral dos jogos treinados. Lê a tela durante o jogo e **pode pesar no FPS**: teste antes de usar numa partida.
- **Um cartão por jogo**, com o nome, o **processo** (por exemplo `jogo.exe`) e os gatilhos treinados. O **interruptor do jogo** liga o reconhecimento daquele jogo (precisa da chave geral ligada também). Cada gatilho tem o **seu interruptor** (desligado, ele sai da leitura sem apagar o modelo).
- **Treinar mais:** abre o passo 2 com o jogo já escolhido, para criar outro gatilho.
- **Renomear:** muda só o nome na lista; o processo e a pasta de clips continuam os mesmos.
- **Remover:** pede confirmação, apaga os modelos treinados e tira o jogo da lista. Os clips já gravados **ficam**.
- Limite: **8 modelos (gatilhos) por jogo**; ao passar, o app pede para apagar algum.

Os jogos conhecidos que já têm processo reconhecido (TFT, VALORANT, Fortnite, Apex e outros, veja a lista em `crates/core/src/capture/detect.rs`) também podem ser treinados: a pasta deles usa o nome do jogo.

## 8. Guia de uso

Fica na barra lateral (`?`). É **interativo**: caixa de busca (por exemplo "voz", "F8", "treino"), seções que abrem e fecham (**Abrir tudo** e **Recolher tudo**) e, em cada seção, um botão que leva direto à tela ou à configuração certa.

## 9. Configurações, seção por seção

As configurações têm uma caixa **Buscar configuração**, e todo ajuste é **salvo na hora** (quando você solta o controle ou sai do campo). **Desfazer** volta a configuração anterior. Em janela estreita, o seletor **Ir para** leva à seção. As 11 seções:

### 9.1 Vídeo
- **Perfil:** *Leve* (30 FPS, 6 Mbps, buffer de 30 s), *Equilibrado* (60 FPS, 8 Mbps, buffer de 60 s; padrão), *Qualidade* (60 FPS, 16 Mbps, buffer de 90 s; usa mais RAM) ou *Personalizado*. Mudar o perfil ajusta FPS, bitrate, buffer e os tempos antes/depois.
- **Resolução de saída:** a do jogo (padrão), 480p, 720p, 900p, 1080p ou 1440p. Nunca amplia além da do jogo. Só editável em *Personalizado*.
- **FPS** (15 a 144) e **Taxa de bits de vídeo** (1 a 100 Mbps): só editáveis em *Personalizado*. Confortável: até 20 Mbps (30 Mbps em 1440p). **Mudar o vídeo esvazia o buffer.**

### 9.2 Memória e tempos
- **Duração do buffer** (10 a 600 s): quanto vídeo fica na RAM, com a estimativa de MB.
- **Automático: segundos antes / depois** (1 a 300) e **Manual: segundos antes / depois**: o recorte em volta do evento.
- **Duração máxima ao fundir eventos** (5 a 600 s): eventos próximos viram um clip só, até esse limite (o valor "efetivo" nunca passa do que cabe no buffer).
- **Separar por partida:** uma subpasta por partida, com clips, linha do tempo e resumo.
- O buffer precisa ser maior que antes + depois + 2 s; senão o app recusa a configuração.

### 9.3 Áudio
- **O que gravar:** *Sem áudio*, *Só o jogo* (padrão), *Jogo, sistema e microfone*, *Jogo e microfone*, *Tudo do PC e microfone* ou *Personalizado*.
- Por fonte (**Jogo**, **Sistema**, **Microfone**): liga/desliga, **volume** de 0 a 200% (padrão 80%) com medidor ao vivo (mostra "no limite" quando alto demais) e, no microfone, a escolha do dispositivo.
- **Mistura:** medidor do que vai para o clip (só mede com jogo aberto).
- **Qualidade do áudio:** 96, 128, 160 (padrão) ou 192 kbps.
- Veja mais em [Áudio](#13-áudio).

### 9.4 Gatilhos e atalho
- **Automáticos:** chave geral e uma **tabela por jogo** (CS2, LoL, PUBG) com os eventos que viram clip. Campos em cinza = o app não detecta esse evento nesse jogo. Padrões: kill, multikill, objetivo, derrubou, first blood, ace e vitória ligados; assistência, morte, headshot, foi derrubado e derrota desligados.
- **Manual (tecla de atalho):** liga/desliga e escolhe a tecla (F1 a F12; padrão **F8**).
- **Início e fim de partida:** tecla (padrão **F9**) para os jogos sem reconhecimento. Um toque abre a partida, outro fecha.
- **Clip longo:** tecla e quantos segundos antes (5 a 3600; padrão 120). Começa **desligado**.
- **Marcador:** tecla que marca o momento na linha do tempo da partida, sem salvar clip. Começa **desligado**.
- **Como captar a tecla:** *Atalho do sistema* (padrão; mais discreto, mas a tecla **não chega ao jogo**) ou *Leitura de teclado* (consulta o teclado a cada 30 ms; a tecla continua no jogo, porém é mais visível para anticheat). Use a leitura se o F8 não responder dentro do jogo.
- O app avisa se duas teclas forem iguais.

### 9.5 Gatilho por voz
Veja [Gatilho por voz](#12-gatilho-por-voz). Campos: **Ativar**, **Frase** (só um lembrete), **Sensibilidade** (0 a 100; padrão 50), **Microfone**, e os botões **Gravar amostra (2,5 s)**, **Treinar**, **Testar frase (3 s)** e **Apagar amostras**.

### 9.6 Jogos
- **Jogos que você adicionou:** lista dos executáveis adicionados, cada um com ✖ para remover. Gravados com F8 e voz, na pasta com o nome do executável.
- **Pastas de clips por jogo:** nomes das subpastas para CS2, LoL, PUBG e "Outros / sem jogo" (nomes simples, sem `/ \ : * ? " < > |`).
- **Counter-Strike 2 → Instalar integração do CS2:** grava o arquivo de integração (GSI) que faz o CS2 enviar kills, mapa e round; **reinicie o CS2**.
- **PUBG: reconhecimento pela tela:** deixe **desativado** a menos que queira testar (veja [Desempenho](#14-desempenho-e-fps)).
- **Reconhecimento por tela: jogos adicionados:** a mesma chave geral da aba Treino.
- **Calibração do reconhecimento por tela:** painel recolhível para criar modelos a partir de um print colorido da tela inteira (16:9) ou, no PUBG, dos quadros guardados ao apertar a tecla do clip (0 = o mais recente). Também dá para treinar por um clip (Biblioteca ou aba Treino).

### 9.7 Armazenamento
- **Limite de espaço dos clips (GB):** 0 = sem limite. Ao passar, o app **só avisa**: **nada é apagado sozinho**.
- **Uso atual:** quanto os clips ocupam (medido a cada 30 s).
- **Limpeza assistida:** **Listar clips** mostra todos (ordem: maiores primeiro, ou mais antigos primeiro) e você marca os que quer apagar. Favoritos aparecem com aviso e nunca vêm marcados. **Apagar marcados** pede confirmação.
- **Pasta base:** onde ficam os clips (padrão: `Vídeos\Clutch Replay` do seu usuário). **Selecionar pasta…**, **Abrir pasta** e **Pasta padrão**.

### 9.8 Placa de vídeo
- **Preferência:** Automático, NVIDIA, AMD ou Intel. **Detectar de novo** refaz a detecção.
- **Encoder:** Automático usa o da placa escolhida; dá para escolher outro encoder H.264 listado. **Trocar esvazia o buffer.**
- Mostra o relatório da detecção por placa.

### 9.9 Avisos visuais e sonoros
- **Som ao salvar um clip:** *Nenhum*, *Bipe do Windows*, *Retrô (8 bits)* (padrão) ou *Voz: "Clipe salvo"*. **Testar som** toca o escolhido. Não abre janela, então não pesa no jogo e funciona com os avisos na tela desligados. A voz depende de haver uma voz instalada no Windows.
- **Volume dos sons** (0 a 100%; padrão 100%): vale para o som de clip salvo e para os bipes dos avisos. No retrô o volume é aplicado na própria melodia e na voz usa o volume da voz do Windows; o bipe do Windows segue o volume do app (**não verificado** que o bipe do sistema obedece em todas as versões do Windows). O bipe da tecla de atalho não entra nesse volume.
- **Avisos na tela:** liga/desliga (padrão **desligado**; a janela do aviso pode causar lag no jogo quando aparece ou some).
- **Estilo do aviso:** *Padrão* ou *Pixelado* (moldura em blocos e letras de jogo antigo; texto "CLIPE SALVO!").
- **Canto e tamanho:** topo/baixo e esquerda/direita; pequeno, médio ou grande.
- **Tempo na tela** (2 a 30 s; padrão 6), **Margem da borda** (0 a 400 px; padrão 24) e **Opacidade** (30 a 100%; padrão 92).
- **Som dos avisos na tela:** *Só se o aviso não puder aparecer* (padrão), *Sempre* ou *Nunca*. **Testar aviso** mostra um exemplo.
- O que aparece: "Partida iniciada", "Salvando replay…", "Replay salvo" (com o nome do arquivo) e "Partida encerrada" (com a contagem). Em **tela cheia exclusiva** de verdade o Windows não deixa janela nenhuma por cima: o app percebe, toca o som e mostra o aviso quando a tela voltar.

### 9.10 Diagnóstico
Painel recolhível **Fontes, dados crus e registro**: estado de cada fonte de eventos (LoL, CS2, PUBG, tecla, voz...), há quanto tempo veio o último dado e o último evento; a caixa **Gravar os dados crus do LoL e do CS2 (depuração)** (salva em `%APPDATA%\clutch-replay\raw`, até 20 MB por arquivo; também guarda as linhas novas do log do PUBG, só leitura) e o caminho do registro do app.

### 9.11 Sistema
- **Atualização:** **Verificar agora** e **Instalar agora** (veja [Instalação e atualização](#2-instalação-e-atualização)).
- **Tema:** os 8 temas (também no botão de paleta da barra lateral).
- **Animações:** liga/desliga as transições (também no botão de brilho da barra lateral).
- **Iniciar com o Windows:** abre em segundo plano, sem janela.
- **Encerrar o app:** para a gravação. Para voltar, abra o app de novo.

## 10. Jogos suportados

| Jogo | Como o app detecta o jogo | Clips automáticos | Manual |
|---|---|---|---|
| **Counter-Strike 2** (`cs2.exe`) | processo | **Game State Integration** (servidor local, porta 3000). Instale a integração em Configurações → Jogos e reinicie o CS2. O arquivo leva uma senha (token) criada na instalação: só dados com ela são aceitos | F8 |
| **League of Legends** (`League of Legends.exe`) | processo | **Live Client Data API** (`127.0.0.1:2999`), funciona sozinha durante a partida | F8 |
| **PUBG** (`TslGame.exe`) | processo | **Leitura da tela** com modelos calibrados por você (não há API local). Mais lento e mais pesado: deixe desligado se não for usar | F8 |
| **Outros** (TFT, VALORANT, Fortnite, Apex, Overwatch 2, Dota 2, Rocket League e dezenas de outros da lista em `capture/detect.rs`, mais qualquer programa que você adicionar) | processo | nenhum por padrão; dá para **treinar** o reconhecimento por tela | F8, voz, F9 |

Jogos fora da lista: deixe o jogo em tela cheia e, no Início, responda "É um jogo?". Ele grava com F8 e voz numa pasta com o nome do executável. Para separar por partida, F9 no começo e no fim.

**Como cada jogo decide "é outra partida"**
- LoL: a API local abre no começo da partida; `GameEnd` ou o jogo fechando termina. Se o app abrir no meio, os eventos antigos são ignorados.
- CS2: mapa diferente ou placar zerado = nova partida (aquecimento não conta); fase `gameover` termina. Regenere o arquivo de integração para o app receber o mapa.
- PUBG e outros: sem API; início e fim vêm dos modelos de tela ("Início da partida", "Fim da partida", "Vitória") ou de F9. A partida também termina com o jogo fechando ou depois de **45 minutos** sem eventos.
- Ao fechar o app, as partidas abertas são encerradas; se o app cair, ficam marcadas como `interrupted` na próxima abertura.

## 11. Atalhos de teclado

| Tecla (padrão) | O que faz | Onde muda |
|---|---|---|
| **F8** | salva um clip manual (segundos antes e depois do perfil) | Gatilhos e atalho |
| **F9** | marca início e fim de partida nos jogos sem reconhecimento | Gatilhos e atalho |
| *(desligada)* | **clip longo**: mais segundos antes, como um clip manual | Gatilhos e atalho |
| *(desligada)* | **marcador**: marca o momento na linha do tempo, sem clip | Gatilhos e atalho |
| Espaço, ← →, Esc | player do app: pausa, ±5 s, sai da tela cheia | fixas |

## 12. Gatilho por voz

Ouve uma **frase fixa** que você treina (por exemplo "clipa isso") e salva um clip com os tempos do manual.
1. Em Configurações → Gatilho por voz, escolha o microfone e escreva a frase (só um lembrete).
2. **Gravar amostra (2,5 s)**: grave de 3 a 10 amostras. Use uma frase de pelo menos 1 segundo, como "clipa isso agora".
3. **Treinar** e marque **Ativar**.
4. **Testar frase (3 s)**: fale a frase e veja se foi reconhecida. Fale também outras coisas: se ele reconhecer sem querer, diminua a **sensibilidade**; se não reconhecer a frase, aumente ou grave mais amostras e treine de novo.

Offline (biblioteca `rustpotter`, Rust puro). **Só escuta o microfone com um jogo aberto**; o áudio é processado na memória e nada é enviado. Só as amostras de treino ficam salvas (`%APPDATA%\clutch-replay\voice`); **Apagar amostras** remove tudo e desliga o gatilho.

## 13. Áudio

- Três modos: sem áudio, só o áudio do jogo (captura **por processo**) ou mixer com jogo, sistema e microfone, com volume e mudo por fonte.
- Para jogo, Discord e navegador juntos, use "Jogo, sistema e microfone": o sistema grava o resto do PC e o jogo não entra em dobro.
- Se o som estourar, baixe os volumes (80% é o padrão). O medidor mostra "no limite" quando está alto demais.
- Qualidade AAC: 96 a 192 kbps (padrão 160).

## 14. Desempenho e FPS

- Vídeo codificado pelo hardware da placa e guardado comprimido na RAM; o clip é cortado sem recodificar. Eventos custam bytes.
- Num PC bom: 1080p, 60 FPS, até 20 Mbps. Mais que isso pesa no jogo, no disco e na RAM. O perfil *Leve* poupa RAM e GPU.
- **Estimativa de RAM** do buffer = bitrate x duração (o app mostra em Memória e tempos).
- **O que pode pesar:** (1) a **leitura de tela** (PUBG e jogos treinados): lê a imagem (640x360, ~4 vezes por segundo) e compara com os modelos. O custo de comparação medido (8 modelos, num servidor Linux) foi de ~4 ms por quadro, mas **o impacto real de FPS num jogo não foi medido**: teste o FPS no seu jogo; (2) os **avisos na tela**, por abrirem uma janela (o som não pesa).
- **Animações:** desligá-las deixa o app mais leve: ele só redesenha quando algo muda.
- Mudar vídeo, encoder ou placa **esvazia o buffer** (a gravação recomeça do zero).
- Abrir a Biblioteca lê as pastas e gera miniaturas; com milhares de clips pode levar um instante.

## 15. Temas e animações

- **8 temas:** Rack de áudio (padrão e referência de desenho), Rack claro, Grafite azul, Neve azul, Floresta, Âmbar, Alto contraste escuro e Alto contraste claro. Quem usava um dos 17 temas antigos passa sozinho para o parecido. Troque pelo botão de paleta, que abre a lista com as cores de cada tema, ou em Configurações → Sistema. Botões e campos não têm contorno, exceto nos dois temas de alto contraste.
- **Animações:** fade entre telas, a barra lateral que desliza ao recolher, o painel da partida e os passos do Treino que surgem ao trocar, e realces que aparecem aos poucos (navegação, cartões, linhas). O **botão de brilho** da barra lateral (ou Sistema → Animações) desliga tudo.

## 16. Onde ficam os dados

| O quê | Onde |
|---|---|
| Programa instalado | `%LOCALAPPDATA%\Programs\Clutch Replay\clutch-replay.exe` |
| Configuração | `%APPDATA%\clutch-replay\config.toml` |
| Registro do app | `%APPDATA%\clutch-replay\logs\clutch-AAAA-MM-DD.log` |
| Amostras de voz | `%APPDATA%\clutch-replay\voice` |
| Modelos de tela do PUBG e quadros guardados | `%APPDATA%\clutch-replay\pubg` |
| Modelos de tela dos jogos treinados | `%APPDATA%\clutch-replay\tela\<jogo>` |
| Miniaturas | `%APPDATA%\clutch-replay\miniaturas` |
| Atualizações baixadas | `%APPDATA%\clutch-replay\updates` |
| Dados crus (depuração) | `%APPDATA%\clutch-replay\raw` |
| Clips | `<pasta base>\<jogo>\<AAAA-MM-DD>\<hora>_<evento>.mp4` (+ `.json`); partidas: `...\partida-NN_<hora>\` com `timeline.jsonl` e `match.json`. Pasta base padrão: `Vídeos\Clutch Replay` |

Cada clip ganha um `.json` com o mesmo nome (jogo, tipo, início, duração e eventos). Cada pasta de dia tem um `timeline.jsonl` com **todos** os eventos recebidos. Para **fazer backup**, copie a pasta de clips e `%APPDATA%\clutch-replay`.

## 17. Linha de comando

O `clutch-replay.exe` aceita:
- (sem argumentos) abre a janela;
- `--background`: inicia só na bandeja (usado pelo "Iniciar com o Windows");
- `--install-cs2-cfg [pasta do Steam]`: grava a integração do CS2;
- `--print-cs2-cfg`: mostra o conteúdo do arquivo de integração, para copiar à mão em `.../Counter-Strike Global Offensive/game/csgo/cfg/gamestate_integration_clutchreplay.cfg`;
- `--replay <arquivo.jsonl> [--me Nome#TAG]`: reprocessa um arquivo de dados crus (o nome começa com `lol` ou `cs2`) e imprime os eventos. Ferramenta de desenvolvimento.

## 18. Solução de problemas

- **O clip não saiu:** confira se o jogo aparece como detectado no Início; se o gatilho está ligado em Gatilhos e atalho; e, em Diagnóstico, o estado de cada fonte.
- **F8 não responde dentro do jogo:** em Gatilhos e atalho mude "Como captar a tecla" para *Leitura de teclado* (mais visível para anticheat; confira a política do jogo).
- **Sem som no clip:** confira "O que gravar" e o microfone em Áudio; o medidor deve mexer com o jogo aberto.
- **CS2 não gera clips:** instale a integração em Jogos e reinicie o CS2.
- **Um programa qualquer aparece como "É um jogo?":** responda "Não é"; dá para desfazer em Jogos.
- **O vídeo sai pequeno num quadro preto:** a captura reabre quando o jogo muda de resolução (0.5.1), mas isso **não foi confirmado com o CS2 real**. Se acontecer, guarde o registro do app (`%APPDATA%\clutch-replay\logs`) e procure as linhas `[rec] a imagem do monitor agora tem` ou `[rec] o jogo mudou de tela`.
- **O app não instala a atualização:** baixe o instalador da página de releases e execute (com o jogo fechado).
- **Memória alta:** o buffer fica na RAM (veja a estimativa em Memória e tempos); fechar a janela sem jogo aberto reinicia o app e devolve memória.
- **Lag com avisos na tela:** deixe-os desligados e use só o som.

## Limites e avisos honestos

- **Anticheat:** o app não injeta nada nem lê a memória do jogo, mas **não há garantia contra nenhum anticheat**.
- **Não verificado de ponta a ponta:** a página de tema do instalador; a aba Treino com um jogo novo e um clip real (a lógica tem testes automáticos, a interface não foi usada à mão); o fade, as animações e o player em janelas pequenas; o som de clip salvo em volumes diferentes e o aviso pixelado **com jogo aberto**; a reabertura da captura quando o CS2 muda de resolução; a atualização automática a partir de versões antigas; o PUBG (a precisão depende da sua calibração e não foi testada num PUBG real); o ganho de FPS da leitura de tela mais leve.
- **Reconhecimento por tela:** compara imagem em cinza; muda de resolução, de interface do jogo ou de idioma e o modelo pode deixar de reconhecer. Valide sempre no vídeo.
- **Corte e junção sem recodificação:** o corte começa no quadro-chave anterior (até 2 s antes) e só se juntam clips com a mesma resolução.
- **Ainda não existe:** versão menor do clip para o limite do Discord, corte e junção com recodificação, áudio em faixas separadas, formato vertical para Shorts e Reels.
- **Só Windows**, com GPU de encoder H.264 por hardware. O instalador não é assinado.
- **Marcas de terceiros** (Overwolf, Outplayed, GEP e os nomes dos jogos) são citadas só como referência; o projeto não é afiliado a elas. Licença MIT.
