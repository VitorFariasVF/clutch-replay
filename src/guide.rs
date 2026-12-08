//! Guia de uso interativo: busca, seções que abrem e fecham e botões que levam à tela certa.
use crate::look::Palette;
use eframe::egui;

const GUIDE: [(&str, &[&str]); 12] = [
    ("Primeiros passos", &[
        "O app fica no ícone perto do relógio (às vezes atrás da seta ^). Clique para abrir a janela; botão direito para encerrar. Fechar a janela não para a gravação.",
        "Com um jogo aberto, ele grava os últimos segundos na memória. Nada vai para o disco até um gatilho.",
        "Aperte F8 para salvar um clip. Os tempos de antes e depois ficam em Memória e tempos.",
        "Os clips aparecem no Início e na Biblioteca e tocam dentro do app, com um marcador na linha do tempo para cada evento.",
        "Toda mudança nas configurações é salva na hora; o botão Desfazer volta a anterior.",
    ]),
    ("Clips automáticos", &[
        "League of Legends: funciona sozinho durante a partida.",
        "Counter-Strike 2: em Jogos, instale a integração e reinicie o CS2.",
        "PUBG: a leitura de quadros pode causar perda massiva de desempenho; deixe desativada. Se for usar, calibre em Jogos com um quadro guardado ou um print colorido da tela inteira.",
        "Em Gatilhos e atalho você escolhe quais eventos viram clip.",
        "F8 não responde no jogo? Mude \"Como captar a tecla\" para Leitura de teclado. É mais visível para anticheat; confira a política do jogo.",
    ]),
    ("Gatilho por voz", &[
        "Escolha uma frase de pelo menos 1 segundo, como \"clipa isso agora\".",
        "Grave de 3 a 10 amostras, clique em Treinar e marque Ativar.",
        "Use Testar frase. Fale também outras coisas: se ele reconhecer, diminua a sensibilidade.",
        "O microfone só é escutado com um jogo aberto. Apagar as amostras desliga o gatilho.",
    ]),
    ("Áudio", &[
        "Para jogo, Discord e navegador, use \"Jogo, sistema e microfone\": o jogo não entra em dobro.",
        "Se o som estourar, baixe os volumes (80% é o padrão). O medidor mostra \"no limite\" quando está alto demais.",
    ]),
    ("Qualidade e desempenho", &[
        "Num PC bom: 1080p, 60 FPS, até 20 Mb/s. Mais que isso pesa no jogo, no disco e na RAM.",
        "Mudar o vídeo esvazia o que estava no buffer.",
        "Os avisos na tela podem causar lag, por isso vêm desligados. O som de clip salvo (bipe, retrô de 8 bits ou voz) não pesa e funciona sem eles; escolha em Avisos visuais e sonoros.",
        "Em Armazenamento, defina um limite de espaço para ser avisado. O app não apaga clips sozinho.",
    ]),
    ("Jogos fora da lista", &[
        "Deixe o jogo em tela cheia. Depois, no Início, responda à pergunta \"É um jogo?\".",
        "Aceito, ele grava com F8 e voz, numa pasta com o nome do executável. Não há clip automático.",
        "Para separar por partida, aperte F9 no começo e no fim (ou use o botão no Início). A tecla muda em Gatilhos e atalho.",
        "Na Biblioteca, \"Excluir partida\" pode manter os clips (eles voltam para a pasta do dia) ou apagar tudo.",
    ]),
    ("Biblioteca e player", &[
        "Assistir abre o clip no player padrão do Windows, que tem todos os controles. O botão \"Player do app\" abre o player interno, com a linha do tempo dos eventos, velocidade, quadro a quadro e tela cheia (duplo clique no vídeo; Esc sai).",
        "Marcar início e Marcar fim, depois Salvar corte: cria outro arquivo com o trecho; o original não muda. O corte começa no quadro-chave anterior (até 2 s antes).",
        "Marque vários clips (caixa à esquerda) para apagar, mover ou favoritar em lote. Em Mais: renomear, mover para outra partida, copiar para colar no Discord e apagar. A estrela marca favoritos; a busca acha por nome, jogo, mapa, campeão ou data.",
        "Na partida: Renomear, Juntar clips (um vídeo só, sem recodificar; só junta clips com a mesma resolução) e Excluir partida.",
    ]),
    ("Atalhos extras e reconhecimento por tela", &[
        "Em Gatilhos e atalho: Clip longo (mais segundos antes) e Marcador (marca o momento na linha do tempo da partida, sem salvar clip). Ambos começam desligados.",
        "Treinar gatilho: no player, pause no aviso (kill, morte, vitória...), clique em Treinar gatilho, marque o aviso e teste no vídeo inteiro antes de salvar.",
        "Para os jogos adicionados, ligue Reconhecimento por tela em Jogos. Ele lê a tela e pode pesar: confira o FPS. Em Armazenamento há a limpeza assistida.",
    ]),
    ("Treinar um jogo novo", &[
        "Na aba Treino, clique em Treinar um jogo novo. Escolha o processo do jogo (com ele aberto, ele aparece na lista) e dê um nome; o nome pode mudar depois, o processo não.",
        "Escolha um clip em que o aviso aparece (kill, vitória...) e o segundo do quadro. Arraste um retângulo em volta do aviso, dê um nome ao gatilho e teste no vídeo.",
        "Clique em cada ponto reconhecido para ver o quadro e marque Certo ou Errado. O modelo só salva com pelo menos um ponto certo; o app sugere a exigência que separa os certos dos errados.",
        "Depois ative o jogo na lista de Gatilhos automáticos: a chave geral, o interruptor do jogo e, se quiser, o de cada gatilho. A leitura de tela pode pesar no FPS: teste antes de usar numa partida.",
    ]),
    ("Animações", &[
        "O botão de brilho, ao lado do botão de tema, liga e desliga as animações (também em Sistema). Desligadas, o app fica mais leve.",
    ]),
    ("Atualização", &[
        "O app procura e baixa versões novas com o jogo fechado; instale em Sistema.",
        "Com um jogo aberto, ele pergunta antes de parar a gravação.",
    ]),
    ("Se algo der errado", &[
        "Em Diagnóstico, veja o estado de cada fonte e onde fica o registro do app.",
        "Clip não saiu: confira se o jogo aparece como detectado no Início.",
        "Sem som: confira \"O que gravar\" e o microfone escolhido.",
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
const GOTO: [(&str, Goto); 12] = [
    ("Ir para o Início", Goto::Home),
    ("Abrir Gatilhos e atalho", Goto::Settings(3)),
    ("Abrir Gatilho por voz", Goto::Settings(4)),
    ("Abrir Áudio", Goto::Settings(2)),
    ("Abrir Vídeo", Goto::Settings(0)),
    ("Ir para o Início", Goto::Home),
    ("Ir para a Biblioteca", Goto::Library),
    ("Abrir Gatilhos e atalho", Goto::Settings(3)),
    ("Abrir a aba Treino", Goto::Train),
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
