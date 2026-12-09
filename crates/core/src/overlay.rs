//! Avisos na tela: uma janelinha simples no canto ("Partida iniciada", "Partida encerrada").
//!
//! É uma janela comum do Windows (sempre por cima, sem foco, o mouse passa por ela). Não entra no
//! processo do jogo, não desenha no quadro dele e não usa gancho nenhum, igual ao resto do app.
//! Em tela cheia exclusiva de verdade o Windows não deixa janela nenhuma de outro programa por cima.
//! Contorno sem tocar no jogo: o motor pergunta ao Windows se há um jogo em tela cheia exclusiva
//! (`SHQueryUserNotificationState`); se houver, toca um som curto e guarda o aviso, que aparece
//! assim que a tela voltar (fim da partida, alt-tab). Em "tela cheia" com as otimizações do
//! Windows 10/11 (o comum em DX11/DX12) a janela costuma aparecer normalmente.
//!
//! A lógica (quando avisar, o texto, onde fica) é código puro e tem testes; só desenhar é do Windows.
use crate::{
    base::config::{Config, OverlayCfg},
    base::events::Game,
    engine::Notice,
};

/// Um aviso: título e linhas de texto.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Toast {
    /// Primeira linha, em destaque.
    pub title: String,
    /// Linhas seguintes.
    pub lines: Vec<String>,
}

/// Nome do jogo para mostrar.
pub fn game_label(g: Game) -> &'static str {
    match g {
        Game::Cs2 => "Counter-Strike 2",
        Game::Lol => "League of Legends",
        Game::Pubg => "PUBG",
        Game::Manual => "Jogo",
        Game::Other(name) => name,
    }
}

/// Nome da tecla de atalho (F1 a F12; as outras aparecem como "tecla N").
pub fn key_name(vk: i32) -> String {
    if (0x70..=0x7B).contains(&vk) {
        format!("F{}", vk - 0x6F)
    } else {
        format!("tecla {vk}")
    }
}

/// Encurta um nome de arquivo no meio, mantendo o fim (a extensão e o tipo do evento).
pub fn shorten(name: &str, max: usize) -> String {
    let n: Vec<char> = name.chars().collect();
    if n.len() <= max || max < 8 {
        return name.to_string();
    }
    let tail = max / 2;
    let head = max - tail - 1;
    format!("{}…{}", n[..head].iter().collect::<String>(), n[n.len() - tail..].iter().collect::<String>())
}

const SAVING: &str = "Salvando replay…";

/// O aviso que corresponde a um acontecimento do motor (`None` = nada a mostrar).
pub fn toast_for(n: &Notice, cfg: &Config) -> Option<Toast> {
    if !cfg.overlay.enabled {
        return None;
    }
    match n {
        Notice::MatchStarted { game } => {
            let mut lines = vec![game_label(*game).to_string()];
            if cfg.manual_enabled {
                lines.push(format!("Replay manual: {}", key_name(cfg.hotkey_vk)));
            }
            if cfg.auto_enabled && cfg.triggers.for_game(*game).is_some_and(|t| t.enabled) {
                lines.push("Gatilhos automáticos salvam os replays".into());
            }
            Some(Toast { title: "Partida iniciada".into(), lines })
        }
        Notice::MatchEnded { game, clips } => {
            let mut lines = vec![game_label(*game).to_string()];
            if clips.is_empty() {
                lines.push("Nenhum replay nesta partida".into());
            } else {
                lines.push(if clips.len() == 1 { "1 replay salvo:".into() } else { format!("{} replays salvos:", clips.len()) });
                lines.extend(clips.iter().take(4).map(|c| shorten(c, 40)));
                if clips.len() > 4 {
                    lines.push(format!("+{} outros", clips.len() - 4));
                }
            }
            Some(Toast { title: "Partida encerrada".into(), lines })
        }
        Notice::ClipSaving { game } => Some(Toast { title: SAVING.into(), lines: vec![game_label(*game).to_string()] }),
        Notice::ClipSaved { game, path, .. } => {
            let file = path.file_name().map(|f| f.to_string_lossy().into_owned()).unwrap_or_default();
            Some(Toast { title: "Replay salvo".into(), lines: vec![game_label(*game).to_string(), shorten(&file, 40)] })
        }
        _ => None,
    }
}

/// O que fazer com um aviso agora: (mostrar a janela, tocar o som).
/// `exclusive` = o Windows diz que há um jogo em tela cheia exclusiva (a janela não apareceria).
pub fn plan(exclusive: bool, sound: &str) -> (bool, bool) {
    let beep = match sound {
        "sempre" => true,
        "nunca" => false,
        _ => exclusive,
    };
    (!exclusive, beep)
}

/// Melodia curta de ondas quadradas (dó, mi, sol, dó agudo), em WAV de 8 bits: o som "retrô" do clip salvo.
/// `volume` de 0 a 100 (%) encolhe a onda em volta do silêncio.
pub fn chiptune_wav(volume: u32) -> Vec<u8> {
    const RATE: u32 = 22_050;
    let mut samples: Vec<u8> = Vec::new();
    for (i, hz) in [523.25f32, 659.25, 783.99, 1046.5].into_iter().enumerate() {
        // A última nota dura mais e todas decaem, como num chip de 8 bits.
        let len = if i == 3 { RATE * 160 / 1000 } else { RATE * 70 / 1000 } as usize;
        for n in 0..len {
            let phase = (n as f32 * hz / RATE as f32).fract();
            let level = 0.45 * (1.0 - n as f32 / len as f32 * 0.6) * volume.min(100) as f32 / 100.0;
            samples.push((128.0 + if phase < 0.5 { level } else { -level } * 127.0) as u8);
        }
    }
    let mut wav = Vec::with_capacity(44 + samples.len());
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + samples.len() as u32).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes()); // PCM
    wav.extend_from_slice(&1u16.to_le_bytes()); // mono
    wav.extend_from_slice(&RATE.to_le_bytes());
    wav.extend_from_slice(&RATE.to_le_bytes()); // bytes por segundo
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&8u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&(samples.len() as u32).to_le_bytes());
    wav.extend_from_slice(&samples);
    wav
}

/// Bipe do Windows no volume escolhido. O volume vale para os sons do próprio app (o Windows o
/// mostra no misturador); não foi conferido se o bipe do sistema obedece em todas as versões.
#[cfg(windows)]
pub fn beep(volume: u32) {
    use windows::Win32::{Media::Audio::waveOutSetVolume, System::Diagnostics::Debug::MessageBeep, UI::WindowsAndMessaging::MB_ICONASTERISK};
    let v = volume.min(100) * 0xFFFF / 100;
    unsafe {
        let _ = waveOutSetVolume(None, v | v << 16);
        let _ = MessageBeep(MB_ICONASTERISK);
    }
}

/// Toca o som escolhido para "clip salvo" no volume dado (0 a 100). Não espera terminar e nunca trava quem chamou.
#[cfg(windows)]
pub fn play_saved(kind: &str, volume: u32) {
    use std::sync::Mutex;
    use windows::{
        core::{BSTR, PCWSTR},
        Win32::{
            Media::{Audio::{PlaySoundW, SND_ASYNC, SND_MEMORY, SND_NODEFAULT}, Speech::{ISpeechVoice, SpVoice, SpeechVoiceSpeakFlags}},
            System::Com::{CoCreateInstance, CoInitializeEx, CLSCTX_ALL, COINIT_MULTITHREADED},
        },
    };
    // Um WAV por volume já usado (no máximo 101). shortcut: ficam na memória até o app fechar, uns 30 KB cada.
    static WAVS: Mutex<Vec<(u32, &'static [u8])>> = Mutex::new(Vec::new());
    match kind {
        "bipe" => beep(volume),
        "retro" => unsafe {
            // A memória do WAV precisa continuar válida enquanto toca: por isso nunca é liberada.
            let mut wavs = WAVS.lock().unwrap();
            let wav = match wavs.iter().find(|w| w.0 == volume) {
                Some(w) => w.1,
                None => {
                    let leaked: &'static [u8] = Box::leak(chiptune_wav(volume).into_boxed_slice());
                    wavs.push((volume, leaked));
                    leaked
                }
            };
            let _ = PlaySoundW(PCWSTR(wav.as_ptr().cast()), None, SND_MEMORY | SND_ASYNC | SND_NODEFAULT);
        },
        "voz" => {
            // A voz do Windows fala numa thread própria: criar e falar demora uns instantes.
            std::thread::spawn(move || unsafe {
                let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                if let Ok(voice) = CoCreateInstance::<_, ISpeechVoice>(&SpVoice, None, CLSCTX_ALL) {
                    let _ = voice.SetVolume(volume.min(100) as i32);
                    let _ = voice.Speak(&BSTR::from("Clipe salvo"), SpeechVoiceSpeakFlags(0));
                }
            });
        }
        _ => {}
    }
}

#[cfg(not(windows))]
pub fn play_saved(_: &str, _: u32) {}

#[cfg(not(windows))]
pub fn beep(_: u32) {}

/// Aviso de teste (botão "Testar" da configuração).
pub fn sample() -> Toast {
    Toast { title: "Partida iniciada".into(), lines: vec!["Aviso de teste".into(), "É assim que os avisos aparecem".into()] }
}

/// Medidas em pixels conforme o tamanho escolhido: (largura, altura do título, altura de linha, margem interna).
pub fn metrics(size: &str) -> (i32, i32, i32, i32) {
    match size {
        "pequeno" => (280, 22, 17, 10),
        "grande" => (440, 34, 25, 16),
        _ => (350, 28, 21, 13),
    }
}

/// Largura e altura da janela para o aviso.
pub fn size_of(t: &Toast, o: &OverlayCfg) -> (i32, i32) {
    let (w, th, lh, pad) = metrics(&o.size);
    (w, pad * 2 + th + lh * t.lines.len() as i32)
}

/// Canto superior esquerdo da janela. `screen` = (esquerda, topo, direita, base) do monitor.
pub fn place(screen: (i32, i32, i32, i32), w: i32, h: i32, corner: &str, margin: i32) -> (i32, i32) {
    let (l, t, r, b) = screen;
    let x = if corner.ends_with("esquerda") { l + margin } else { r - margin - w };
    let y = if corner.starts_with("baixo") { b - margin - h } else { t + margin };
    (x.max(l), y.max(t))
}

#[cfg(windows)]
pub use win::spawn;

/// Sem Windows não há janela: o aviso é só ignorado.
#[cfg(not(windows))]
pub fn spawn(_: crate::base::config::SharedCfg, _: std::sync::Arc<std::sync::atomic::AtomicBool>) -> (std::sync::mpsc::Sender<Toast>, std::thread::JoinHandle<()>) {
    let (tx, rx) = std::sync::mpsc::channel::<Toast>();
    (tx, std::thread::spawn(move || drop(rx)))
}

#[cfg(windows)]
mod win {
    use super::*;
    use crate::base::config::SharedCfg;
    use std::{
        collections::VecDeque,
        sync::{atomic::{AtomicBool, Ordering::Relaxed}, mpsc, Arc, Mutex},
        thread::{self, JoinHandle},
        time::{Duration, Instant},
    };
    use windows::{
        core::{w, PCWSTR},
        Win32::{
            Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM},
            Graphics::Gdi::*,
            System::LibraryLoader::GetModuleHandleW,
            UI::WindowsAndMessaging::*,
        },
    };

    /// O que a janela desenha agora (lido pelo WM_PAINT).
    static CURRENT: Mutex<Option<(Toast, String, bool)>> = Mutex::new(None);

    unsafe extern "system" fn wndproc(h: HWND, m: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        if m == WM_PAINT {
            let mut ps = PAINTSTRUCT::default();
            let dc = BeginPaint(h, &mut ps);
            let mut rc = RECT::default();
            let _ = GetClientRect(h, &mut rc);
            if let Some((t, size, pixel)) = CURRENT.lock().unwrap().clone() {
                let (_, th, lh, pad) = metrics(&size);
                // Pixelado: fundo escuro, moldura em blocos amarelos com os cantos recortados e texto sem
                // suavização, em caixa alta. Padrão: barra laranja do lado.
                let bg = CreateSolidBrush(COLORREF(if pixel { 0x0018_1010 } else { 0x001a1614 })); // BGR
                FillRect(dc, &rc, bg);
                let accent = CreateSolidBrush(COLORREF(if pixel { 0x003f_d2ff } else { 0x0000b0ff }));
                if pixel {
                    let b = 4;
                    for r in [
                        RECT { left: 0, top: 0, right: rc.right, bottom: b },
                        RECT { left: 0, top: rc.bottom - b, right: rc.right, bottom: rc.bottom },
                        RECT { left: 0, top: 0, right: b, bottom: rc.bottom },
                        RECT { left: rc.right - b, top: 0, right: rc.right, bottom: rc.bottom },
                    ] {
                        FillRect(dc, &r, accent);
                    }
                    for (x, y) in [(0, 0), (rc.right - b, 0), (0, rc.bottom - b), (rc.right - b, rc.bottom - b)] {
                        FillRect(dc, &RECT { left: x, top: y, right: x + b, bottom: y + b }, bg);
                    }
                } else {
                    FillRect(dc, &RECT { left: 0, top: 0, right: 5, bottom: rc.bottom }, accent);
                }
                let _ = DeleteObject(bg.into());
                let _ = DeleteObject(accent.into());
                SetBkMode(dc, TRANSPARENT);
                let (face, quality) = if pixel { (w!("Consolas"), NONANTIALIASED_QUALITY) } else { (w!("Segoe UI"), CLEARTYPE_QUALITY) };
                let title = if pixel && t.title == "Replay salvo" { "CLIPE SALVO!".to_string() } else if pixel { t.title.to_uppercase() } else { t.title.clone() };
                let font = |px: i32, bold: bool| CreateFontW(-px, 0, 0, 0, if bold { 700 } else { 400 }, 0, 0, 0, DEFAULT_CHARSET, OUT_DEFAULT_PRECIS, CLIP_DEFAULT_PRECIS, quality, 0, face);
                let mut y = pad;
                let ft = font(th - 6, true);
                let old = SelectObject(dc, ft.into());
                SetTextColor(dc, COLORREF(0x00ffffff));
                let line = |text: &str, y: i32, hh: i32, dc: HDC| {
                    let mut wide: Vec<u16> = text.encode_utf16().collect();
                    let mut r = RECT { left: pad + 6, top: y, right: rc.right - pad, bottom: y + hh };
                    DrawTextW(dc, &mut wide, &mut r, DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
                };
                line(&title, y, th, dc);
                y += th;
                SelectObject(dc, old);
                let _ = DeleteObject(ft.into());
                let fb = font(lh - 6, false);
                let old = SelectObject(dc, fb.into());
                SetTextColor(dc, COLORREF(0x00d8d8d8));
                for l in &t.lines {
                    line(l, y, lh, dc);
                    y += lh;
                }
                SelectObject(dc, old);
                let _ = DeleteObject(fb.into());
            }
            let _ = EndPaint(h, &ps);
            return LRESULT(0);
        }
        DefWindowProcW(h, m, wp, lp)
    }

    /// O Windows diz que há um programa Direct3D em tela cheia exclusiva?
    unsafe fn exclusive_fullscreen() -> bool {
        use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_RUNNING_D3D_FULL_SCREEN};
        SHQueryUserNotificationState().is_ok_and(|s| s == QUNS_RUNNING_D3D_FULL_SCREEN)
    }

    /// Há um programa em tela cheia (exclusiva ou não)? Nesses casos a janela pode não aparecer,
    /// então o som (modo "tela-cheia") também toca.
    unsafe fn any_fullscreen() -> bool {
        use windows::Win32::UI::Shell::{SHQueryUserNotificationState, QUNS_BUSY, QUNS_RUNNING_D3D_FULL_SCREEN};
        SHQueryUserNotificationState().is_ok_and(|s| s == QUNS_RUNNING_D3D_FULL_SCREEN || s == QUNS_BUSY)
    }

    /// Retângulo do monitor onde está a janela em foco (o jogo); se não houver, o principal.
    unsafe fn screen_rect() -> (i32, i32, i32, i32) {
        let fg = GetForegroundWindow();
        let mon = MonitorFromWindow(fg, MONITOR_DEFAULTTOPRIMARY);
        let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..Default::default() };
        if GetMonitorInfoW(mon, &mut mi).as_bool() {
            let r = mi.rcMonitor;
            (r.left, r.top, r.right, r.bottom)
        } else {
            (0, 0, GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN))
        }
    }

    /// Cria a janela numa thread própria. Os avisos entram pelo canal; o texto é desenhado na hora.
    pub fn spawn(cfg: SharedCfg, stop: Arc<AtomicBool>) -> (mpsc::Sender<Toast>, JoinHandle<()>) {
        let (tx, rx) = mpsc::channel::<Toast>();
        let h = thread::spawn(move || unsafe {
            let Ok(hinst) = GetModuleHandleW(None) else { return };
            let class = w!("ClutchReplayToast");
            let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hinst.into(), lpszClassName: class, ..Default::default() };
            RegisterClassW(&wc);
            let ex = WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE | WS_EX_LAYERED | WS_EX_TRANSPARENT;
            let hwnd = match CreateWindowExW(ex, class, PCWSTR::null(), WS_POPUP, 0, 0, 10, 10, None, None, Some(hinst.into()), None) {
                Ok(h) => h,
                Err(e) => {
                    crate::base::health::status("overlay", "Erro: não consegui criar a janela de avisos (veja o log)");
                    return crate::clog!("[overlay] não consegui criar a janela de avisos: {e:?}");
                }
            };
            crate::base::health::status("overlay", "Pronto");
            let mut queue: VecDeque<(Toast, bool)> = VecDeque::new(); // (aviso, som já tocado)
            let mut shown_until: Option<Instant> = None;
            let mut msg = MSG::default();
            while !stop.load(Relaxed) {
                while PeekMessageW(&mut msg, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
                while let Ok(t) = rx.try_recv() {
                    crate::clog!("[overlay] aviso recebido: {} ({})", t.title, t.lines.join(" | "));
                    // O som sai na hora em que o aviso chega (cada aviso o seu), mesmo se ele
                    // tiver de esperar a tela voltar para aparecer.
                    let (sound, volume) = {
                        let c = cfg.read().unwrap();
                        (c.overlay.sound.clone(), c.overlay.volume)
                    };
                    let (_, beeps) = plan(any_fullscreen(), &sound);
                    if beeps {
                        beep(volume);
                    }
                    // "Replay salvo" substitui o "Salvando…" na hora, sem esperar o tempo dele.
                    if t.title == "Replay salvo" {
                        queue.retain(|(q, _)| q.title != SAVING);
                        if CURRENT.lock().unwrap().as_ref().is_some_and(|(c, _, _)| c.title == SAVING) && shown_until.is_some() {
                            shown_until = Some(Instant::now());
                        }
                    }
                    queue.push_back((t, true));
                    while queue.len() > 3 {
                        queue.pop_front();
                    }
                }
                if shown_until.is_some_and(|u| Instant::now() >= u) {
                    let _ = ShowWindow(hwnd, SW_HIDE);
                    shown_until = None;
                }
                if shown_until.is_none() && !queue.is_empty() {
                    let o = cfg.read().unwrap().overlay.clone();
                    let excl = exclusive_fullscreen();
                    let (show, beeps) = plan(excl, &o.sound);
                    if excl {
                        crate::base::health::status("overlay", "Jogo em tela cheia exclusiva: aviso guardado até a tela voltar");
                    }
                    if let Some((_, played)) = queue.front_mut() {
                        if beeps && !*played {
                            beep(o.volume);
                            *played = true;
                        }
                    }
                    // Em tela cheia exclusiva o aviso espera na fila até a tela voltar.
                    if let Some((t, _)) = if show { queue.pop_front() } else { None } {
                        let (wd, ht) = size_of(&t, &o);
                        let (x, y) = place(screen_rect(), wd, ht, &o.corner, o.margin as i32);
                        *CURRENT.lock().unwrap() = Some((t, o.size.clone(), o.style == "pixel"));
                        let _ = SetLayeredWindowAttributes(hwnd, COLORREF(0), (o.opacity * 255 / 100) as u8, LWA_ALPHA);
                        let round = if o.style == "pixel" { 0 } else { 10 };
                        let rgn = CreateRoundRectRgn(0, 0, wd + 1, ht + 1, round, round);
                        let _ = SetWindowRgn(hwnd, Some(rgn), true);
                        let _ = SetWindowPos(hwnd, Some(HWND_TOPMOST), x, y, wd, ht, SWP_NOACTIVATE | SWP_SHOWWINDOW);
                        let _ = InvalidateRect(Some(hwnd), None, true);
                        shown_until = Some(Instant::now() + Duration::from_secs(o.secs as u64));
                        crate::clog!("[overlay] aviso mostrado em ({x},{y}) {wd}x{ht}");
                        crate::base::health::status("overlay", "Pronto (último aviso mostrado)");
                    }
                }
                thread::sleep(Duration::from_millis(40));
            }
            let _ = DestroyWindow(hwnd);
        });
        (tx, h)
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn melodia_retro_e_um_wav_valido() {
        let wav = super::chiptune_wav(100);
        let peak = |w: &[u8]| w[44..].iter().map(|&b| b.abs_diff(128)).max().unwrap();
        assert!(peak(&super::chiptune_wav(50)) < peak(&wav) && peak(&super::chiptune_wav(0)) == 0, "volume encolhe a onda até o silêncio");
        assert_eq!(&wav[..4], b"RIFF");
        assert_eq!(&wav[8..16], b"WAVEfmt ");
        let data_len = u32::from_le_bytes(wav[40..44].try_into().unwrap()) as usize;
        assert_eq!(wav.len(), 44 + data_len, "o cabeçalho confere com os dados");
        let secs = data_len as f32 / 22_050.0;
        assert!((0.3..0.5).contains(&secs), "melodia curta: {secs}");
        assert!(wav[44..].iter().any(|&b| b > 160) && wav[44..].iter().any(|&b| b < 96), "tem onda, não silêncio");
    }

    use super::*;

    fn cfg() -> Config {
        let mut c = Config::default();
        c.overlay.enabled = true; // vem desligado por padrão
        c
    }

    #[test]
    fn aviso_de_replay_salvo_mostra_o_arquivo() {
        let n = Notice::ClipSaved { game: Game::Cs2, path: "x/18-00-00_kill.mp4".into(), kinds: vec![] };
        let t = toast_for(&n, &cfg()).unwrap();
        assert_eq!((t.title.as_str(), t.lines[1].as_str()), ("Replay salvo", "18-00-00_kill.mp4"));
    }

    #[test]
    fn inicio_mostra_jogo_tecla_e_gatilhos() {
        let t = toast_for(&Notice::MatchStarted { game: Game::Lol }, &cfg()).unwrap();
        assert_eq!(t.title, "Partida iniciada");
        assert_eq!(t.lines[0], "League of Legends");
        assert!(t.lines.iter().any(|l| l == "Replay manual: F8"));
        assert!(t.lines.iter().any(|l| l.contains("Gatilhos automáticos")));
    }

    #[test]
    fn inicio_omite_o_que_esta_desligado() {
        let mut c = cfg();
        c.manual_enabled = false;
        c.auto_enabled = false;
        let t = toast_for(&Notice::MatchStarted { game: Game::Cs2 }, &c).unwrap();
        assert_eq!(t.lines.len(), 1);
    }

    #[test]
    fn fim_lista_os_arquivos() {
        let clips = vec!["14-02-10_kill.mp4".to_string(), "14-05-00_multikill3.mp4".to_string()];
        let t = toast_for(&Notice::MatchEnded { game: Game::Cs2, clips }, &cfg()).unwrap();
        assert_eq!(t.title, "Partida encerrada");
        assert!(t.lines.contains(&"2 replays salvos:".to_string()));
        assert!(t.lines.contains(&"14-02-10_kill.mp4".to_string()));
    }

    #[test]
    fn fim_sem_clips_e_com_muitos() {
        let t = toast_for(&Notice::MatchEnded { game: Game::Pubg, clips: vec![] }, &cfg()).unwrap();
        assert!(t.lines.iter().any(|l| l.contains("Nenhum replay")));
        let many: Vec<String> = (0..7).map(|i| format!("c{i}.mp4")).collect();
        let t = toast_for(&Notice::MatchEnded { game: Game::Pubg, clips: many }, &cfg()).unwrap();
        assert!(t.lines.contains(&"+3 outros".to_string()));
        assert_eq!(t.lines.len(), 1 + 1 + 4 + 1);
    }

    #[test]
    fn desligado_ou_outros_avisos_nao_mostram_nada() {
        let mut c = cfg();
        c.overlay.enabled = false;
        assert!(toast_for(&Notice::MatchStarted { game: Game::Lol }, &c).is_none());
        assert!(toast_for(&Notice::GameChanged(None), &cfg()).is_none());
    }

    #[test]
    fn nomes_longos_sao_encurtados_no_meio() {
        let s = shorten("2026-12-04_14-02-10_multikill3_muito_longo.mp4", 20);
        assert_eq!(s.chars().count(), 20);
        assert!(s.contains('…') && s.ends_with(".mp4"));
        assert_eq!(shorten("curto.mp4", 20), "curto.mp4");
    }

    #[test]
    fn tela_cheia_exclusiva_guarda_o_aviso_e_toca_som() {
        assert_eq!(plan(false, "tela-cheia"), (true, false));
        assert_eq!(plan(true, "tela-cheia"), (false, true));
        assert_eq!(plan(false, "sempre"), (true, true));
        assert_eq!(plan(true, "nunca"), (false, false));
    }

    #[test]
    fn posicao_nos_quatro_cantos() {
        let s = (0, 0, 1920, 1080);
        assert_eq!(place(s, 350, 100, "topo-direita", 24), (1546, 24));
        assert_eq!(place(s, 350, 100, "topo-esquerda", 24), (24, 24));
        assert_eq!(place(s, 350, 100, "baixo-direita", 24), (1546, 956));
        assert_eq!(place(s, 350, 100, "baixo-esquerda", 24), (24, 956));
        // segundo monitor à direita
        assert_eq!(place((1920, 0, 3840, 1080), 350, 100, "topo-esquerda", 24), (1944, 24));
        // janela maior que a tela não sai pela esquerda
        assert_eq!(place((0, 0, 300, 200), 350, 100, "topo-direita", 24).0, 0);
    }

    #[test]
    fn tamanho_cresce_com_as_linhas_e_a_escolha() {
        let t = Toast { title: "a".into(), lines: vec!["b".into(); 3] };
        let mut o = OverlayCfg::default();
        let med = size_of(&t, &o);
        o.size = "grande".into();
        let gr = size_of(&t, &o);
        assert!(gr.0 > med.0 && gr.1 > med.1);
    }

    #[test]
    fn config_do_aviso_e_validada() {
        let mut c = cfg();
        assert!(c.validate().is_empty());
        c.overlay.corner = "meio".into();
        c.overlay.secs = 1;
        c.overlay.opacity = 5;
        c.overlay.sound = "alto".into();
        assert_eq!(c.validate().len(), 4);
    }
}
