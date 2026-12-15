//! Guia de uso interativo: busca, seções que abrem e fecham e botões que levam à tela certa.
use crate::look::Palette;
use eframe::egui;

const GUIDE: [(&str, &[&str]); 19] = [
    ("Primeiros passos", &[
        "O Clutch Replay grava, só na memória, os últimos segundos do jogo e salva um clip (MP4) quando algo acontece: uma kill, uma tecla, uma frase. Nada vai para o disco até um gatilho.",
        "O app fica no ícone perto do relógio (às vezes atrás da seta ^). Clique para abrir a janela; botão direito mostra Abrir e Encerrar. Fechar a janela não para a gravação.",
        "Abra o jogo: ele é detectado pelo nome do processo e o card Jogo detectado, no Início, mostra qual é. Aperte F8 para salvar um clip na hora.",
        "Os clips aparecem no Início e na Biblioteca e tocam dentro do app, com um marcador na linha do tempo para cada evento.",
        "Padrões: perfil Equilibrado (60 FPS, 8 Mbps, buffer de 60 s), áudio só do jogo, clips automáticos ligados, avisos na tela desligados, tema Rack de áudio. Toda mudança nas configurações é salva na hora; o botão Desfazer volta a anterior.",
    ]),
    ("Janela, bandeja e barra lateral", &[
        "Sem jogo aberto, fechar a janela reinicia o app na bandeja para devolver memória. Com jogo aberto não reinicia, para não perder o buffer. Abrir o app de novo traz a janela que já está aberta.",
        "A barra lateral tem Início, Biblioteca, Treino, Configurações (com as 11 seções, que se mostram e recolhem pela setinha) e este Guia. No rodapé ficam o botão de tema, o botão de animações e o estado do jogo.",
        "A seta no topo recolhe a barra para só ícones. Com a janela estreita (menos de 820 pontos) a barra vira ícones sozinha e as telas se empilham.",
    ]),
    ("Início", &[
        "Programa em tela cheia desconhecido? O Início pergunta \"É um jogo?\". É um jogo adiciona o executável (grava com F8 e voz numa pasta com o nome dele); Não é o ignora. Dá para desfazer em Configurações → Jogos.",
        "Os cards mostram o jogo detectado, o áudio dos clips e a tecla do clip manual. Salvar clip agora faz o mesmo que F8. Iniciar partida e Encerrar partida aparecem nos jogos sem eventos próprios.",
        "Clips automáticos: o interruptor geral e as caixas CS2, LoL e PUBG ligam e desligam os automáticos sem abrir as configurações. Últimos clips mostra os 8 mais recentes; clicar abre o clip dentro do app.",
    ]),
    ("Clips automáticos", &[
        "League of Legends: funciona sozinho durante a partida.",
        "Counter-Strike 2: em Jogos, instale a integração e reinicie o CS2.",
        "PUBG: a leitura de quadros pode causar perda massiva de desempenho; deixe desativada. Se for usar, calibre em Jogos com um quadro guardado ou um print colorido da tela inteira.",
        "Em Gatilhos e atalho você escolhe quais eventos viram clip, jogo por jogo (kill, multikill, assistência, morte, objetivo e outros). Campos cinza = o app não detecta esse evento nesse jogo.",
        "Eventos próximos viram um clip só, até a duração máxima ao fundir eventos (Memória e tempos).",
    ]),
    ("Jogos suportados e jogos fora da lista", &[
        "CS2, LoL e PUBG têm tratamento próprio. Dezenas de outros (TFT, VALORANT, Fortnite, Apex...) são reconhecidos pelo processo e gravam com F8 e voz, sem clip automático, a não ser que você treine o reconhecimento por tela.",
        "Jogo fora da lista: deixe o jogo em tela cheia e responda \"É um jogo?\" no Início. Ele grava numa pasta com o nome do executável.",
        "Para separar por partida nesses jogos, aperte F9 no começo e no fim (ou use o botão no Início). A tecla muda em Gatilhos e atalho.",
        "Em Jogos você também define o nome das pastas de cada jogo e remove jogos adicionados.",
    ]),
    ("Biblioteca", &[
        "Lista as partidas e os clips soltos. Busque por nome, jogo, campeão, mapa ou data; filtre por jogo, evento, dia e favoritos. O cabeçalho de cada dia recolhe e abre as partidas dele.",
        "Marque várias partidas (caixa à esquerda, ou Marcar partidas) e use Excluir N: manter os clips (voltam para a pasta do dia) ou apagar tudo. Apagar tudo não dá para desfazer.",
        "Na partida: Renomear, Juntar clips (um vídeo só, sem recodificar; só junta clips com a mesma resolução) e Excluir partida. O resumo mostra a duração, os eventos e a linha do tempo.",
        "Na lista de clips: ordene pelos títulos (Tipo, Hora, Duração, Tamanho); a estrela favorita; marque vários para Favoritar, Mover ou Apagar marcados. Em Mais: renomear, mover para outra partida, copiar para colar no Discord e apagar (apagar remove o arquivo e não dá para desfazer).",
    ]),
    ("Player, corte e treino de gatilho", &[
        "Assistir (ou clicar na prévia) abre o clip dentro do app, com a linha do tempo dos eventos, velocidade (0,1x a 2x), quadro a quadro, volume e tela cheia (duplo clique no vídeo; Esc sai). Teclado: Espaço pausa, ← e → voltam e avançam 5 s.",
        "Abrir no player do Windows usa o programa padrão do PC. Em janela baixa, o vídeo sai da página e Assistir toca em tela cheia, para a lista de clips continuar visível.",
        "Corte: Marcar início, Marcar fim, Salvar corte. Cria outro arquivo; o original não muda. O corte começa no quadro-chave anterior (até 2 s antes), porque não há recodificação.",
        "Treinar gatilho: pause no aviso (kill, morte, vitória...) e clique em Treinar gatilho para ensinar o app a reconhecê-lo.",
    ]),
    ("Treinar um jogo novo", &[
        "Na aba Treino, clique em Treinar um jogo novo. Escolha o processo do jogo (com ele aberto, aparece na lista) e dê um nome; o nome pode mudar depois, o processo não.",
        "Escolha um clip em que o aviso aparece (kill, vitória...) e o segundo do quadro. Arraste um retângulo em volta do aviso, dê um nome ao gatilho, escolha o tipo e a exigência, e teste no vídeo.",
        "Clique em cada ponto reconhecido para ver o quadro e marque Certo ou Errado. O modelo só salva com pelo menos um ponto certo; o app sugere a exigência que separa os certos dos errados.",
        "Depois ative o jogo na lista de Gatilhos automáticos: a chave geral, o interruptor do jogo e, se quiser, o de cada gatilho. Treinar mais, Renomear (só o nome na lista) e Remover (apaga os modelos; os clips ficam). Máximo de 8 gatilhos por jogo.",
        "A leitura de tela pode pesar no FPS: teste antes de usar numa partida.",
    ]),
    ("Atalhos de teclado", &[
        "F8: clip manual (a tecla e o liga/desliga ficam em Gatilhos e atalho). F9: início e fim de partida nos jogos sem reconhecimento.",
        "Em Gatilhos e atalho há também o Clip longo (mais segundos antes, até 3600) e o Marcador (marca o momento na linha do tempo, sem salvar clip). Ambos começam desligados.",
        "F8 não responde no jogo? Mude \"Como captar a tecla\" para Leitura de teclado. É mais visível para anticheat; confira a política do jogo.",
    ]),
    ("Gatilho por voz", &[
        "Escolha uma frase de pelo menos 1 segundo, como \"clipa isso agora\".",
        "Grave de 3 a 10 amostras, clique em Treinar e marque Ativar.",
        "Use Testar frase. Fale também outras coisas: se ele reconhecer, diminua a sensibilidade; se não reconhecer a frase, aumente ou grave mais amostras e treine de novo.",
        "O microfone só é escutado com um jogo aberto, o áudio é processado só no seu PC e Apagar amostras desliga o gatilho.",
    ]),
    ("Áudio", &[
        "Em O que gravar: sem áudio, só o jogo, jogo + sistema + microfone, jogo + microfone, tudo do PC + microfone ou personalizado.",
        "Para jogo, Discord e navegador, use \"Jogo, sistema e microfone\": o sistema grava o resto do PC e o jogo não entra em dobro.",
        "Cada fonte tem volume (0 a 200%, padrão 80%) e medidor. Se o som estourar, baixe os volumes; o medidor mostra \"no limite\" quando está alto demais. A qualidade do áudio vai de 96 a 192 kbps.",
    ]),
    ("Qualidade e desempenho", &[
        "Perfis em Vídeo: Leve (30 FPS, 6 Mbps), Equilibrado (60 FPS, 8 Mbps) e Qualidade (60 FPS, 16 Mbps). Num PC bom: 1080p, 60 FPS, até 20 Mb/s. Mais que isso pesa no jogo, no disco e na RAM.",
        "Mudar o vídeo, o encoder ou a placa esvazia o buffer.",
        "O que pode pesar: a leitura de tela (PUBG e jogos treinados) e os avisos na tela. O ganho de FPS da leitura de tela ainda não foi medido num jogo real: confira o FPS do seu jogo. Desligar as animações deixa o app mais leve.",
    ]),
    ("Memória e tempos", &[
        "Duração do buffer: quanto vídeo fica na RAM (10 a 600 s), com a estimativa de MB. Os segundos antes e depois, automáticos e manuais, definem o recorte em volta do evento.",
        "O buffer precisa ser maior que antes + depois + 2 s. Separar por partida cria uma subpasta por partida, com os clips, a linha do tempo e um resumo.",
    ]),
    ("Avisos visuais e sonoros", &[
        "Som ao salvar um clip: nenhum, bipe do Windows, retrô de 8 bits (padrão) ou voz dizendo \"Clipe salvo\" (precisa de voz instalada no Windows). Testar som toca o escolhido. Não abre janela, então não pesa no jogo.",
        "Volume dos sons (0 a 100%): vale para o som de clip salvo e para os bipes dos avisos. O bipe do Windows segue o volume do app; isso não foi conferido em todas as versões do Windows.",
        "Os avisos na tela (Partida iniciada, Salvando replay, Replay salvo, Partida encerrada) podem causar lag, por isso vêm desligados. Dá para escolher estilo (padrão ou pixelado), canto, tamanho, tempo, margem e opacidade. Em tela cheia exclusiva o Windows não deixa janela por cima: o app toca um som e mostra o aviso quando a tela voltar.",
    ]),
    ("Armazenamento e limpeza", &[
        "Em Armazenamento, defina um limite de espaço para ser avisado. O app não apaga clips sozinho.",
        "A limpeza assistida lista os clips (maiores ou mais antigos primeiro) e você marca o que apagar; favoritos nunca vêm marcados e apagar pede confirmação.",
        "A pasta base dos clips (padrão: Vídeos\\Clutch Replay) pode ser trocada, aberta no Explorador ou voltar ao padrão.",
    ]),
    ("Placa de vídeo", &[
        "O app usa o encoder H.264 de hardware da placa (NVIDIA, AMD ou Intel). Em Placa de vídeo você vê o relatório da detecção, escolhe a preferência e o encoder. Trocar esvazia o buffer.",
    ]),
    ("Temas e animações", &[
        "São 8 temas: Rack de áudio (padrão), Rack claro, Grafite azul, Neve azul, Floresta, Âmbar e dois de alto contraste. O botão de paleta, na barra lateral, mostra a prévia de cada um.",
        "O botão de brilho, ao lado do botão de tema, liga e desliga as animações (também em Sistema). Desligadas, o app fica mais leve e só redesenha quando algo muda.",
    ]),
    ("Atualização", &[
        "O app procura e baixa versões novas ao abrir e a cada 6 h, com o jogo fechado; confere o SHA-256 e mostra Instalar agora em Sistema. Verificar agora força a consulta.",
        "Com um jogo aberto, ele pergunta antes de parar a gravação. Só são oferecidas versões que não são pré-lançamento. Quem iniciar com o Windows (em Sistema) já abre na bandeja.",
    ]),
    ("Se algo der errado", &[
        "Em Diagnóstico, veja o estado de cada fonte, o registro do app e, se precisar, grave os dados crus do LoL e do CS2.",
        "Clip não saiu: confira se o jogo aparece como detectado no Início e se o gatilho está ligado. Sem som: confira \"O que gravar\" e o microfone escolhido.",
        "Os dados ficam em %APPDATA%\\clutch-replay (configuração, registro, voz, modelos de tela) e na pasta base dos clips. Para backup, copie as duas.",
        "Limites: não há garantia contra anticheat; a aba Treino, as animações e o PUBG ainda não foram testados de ponta a ponta; o corte começa no quadro-chave anterior. O manual completo está no repositório, em docs/COMO-USAR.md.",
    ]),
];

/// Para onde um botão do guia leva.
#[derive(Clone, Copy)]
pub enum Goto {
    Home,
    Library,
    Train,
    /// Seção das configurações (índice em `settings::SECTIONS`).
    Settings(usize),
}

/// Botão de cada seção do guia, na mesma ordem de `GUIDE`.
const GOTO: [(&str, Goto); 19] = [
    ("Ir para o Início", Goto::Home),
    ("Ir para o Início", Goto::Home),
    ("Ir para o Início", Goto::Home),
    ("Abrir Gatilhos e atalho", Goto::Settings(3)),
    ("Abrir Jogos", Goto::Settings(5)),
    ("Ir para a Biblioteca", Goto::Library),
    ("Ir para a Biblioteca", Goto::Library),
    ("Abrir a aba Treino", Goto::Train),
    ("Abrir Gatilhos e atalho", Goto::Settings(3)),
    ("Abrir Gatilho por voz", Goto::Settings(4)),
    ("Abrir Áudio", Goto::Settings(2)),
    ("Abrir Vídeo", Goto::Settings(0)),
    ("Abrir Memória e tempos", Goto::Settings(1)),
    ("Abrir Avisos visuais e sonoros", Goto::Settings(8)),
    ("Abrir Armazenamento", Goto::Settings(6)),
    ("Abrir Placa de vídeo", Goto::Settings(7)),
    ("Abrir Sistema", Goto::Settings(10)),
    ("Abrir Sistema", Goto::Settings(10)),
    ("Abrir Diagnóstico", Goto::Settings(9)),
];

#[derive(Default)]
pub struct GuideState {
    query: String,
    /// Abre (`true`) ou recolhe (`false`) todas as seções no próximo quadro.
    force: Option<bool>,
}

/// Desenha o guia. Devolve o destino se um botão de atalho foi clicado.
pub fn show(ui: &mut egui::Ui, p: Palette, state: &mut GuideState) -> Option<Goto> {
    ui.set_max_width(760.0);
    let mut goto = None;
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.add(egui::TextEdit::singleline(&mut state.query).hint_text("Buscar no guia (ex.: voz, F8, treino)").desired_width(300.0).margin(8));
        if ui.button("Abrir tudo").clicked() {
            state.force = Some(true);
        }
        if ui.button("Recolher tudo").clicked() {
            state.force = Some(false);
        }
    });
    let query = state.query.trim().to_lowercase();
    // Com busca, só as seções que casam, já abertas e com os itens que casam.
    let mut shown = 0;
    for (i, (title, items)) in GUIDE.iter().enumerate() {
        let title_hit = query.is_empty() || title.to_lowercase().contains(&query);
        let hits: Vec<&&str> = items.iter().filter(|t| title_hit || t.to_lowercase().contains(&query)).collect();
        if hits.is_empty() {
            continue;
        }
        shown += 1;
        ui.add_space(8.0);
        let open = if !query.is_empty() { Some(true) } else { state.force };
        egui::CollapsingHeader::new(crate::look::strong(*title)).id_salt(("guia", i)).default_open(i == 0).open(open).show(ui, |ui| {
            crate::look::card(ui, p, 14, |ui| {
                ui.set_width(ui.available_width());
                for item in hits {
                    ui.label(format!("•  {item}"));
                }
                let (label, target) = GOTO[i];
                if ui.add(crate::look::primary(p, label)).clicked() {
                    goto = Some(target);
                }
            });
        });
    }
    if shown == 0 {
        ui.add_space(14.0);
        ui.label(egui::RichText::new("Nada encontrado. Tente outra palavra.").color(p.muted));
    }
    state.force = None;
    goto
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atalhos_do_guia_apontam_para_secoes_que_existem() {
        for (_, goto) in GOTO {
            if let Goto::Settings(i) = goto {
                assert!(i < crate::settings::SECTIONS.len());
            }
        }
    }
}
