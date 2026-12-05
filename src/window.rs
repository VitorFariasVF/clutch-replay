//! Janela própria (Edge em modo app, sem barra de navegador) e ícone perto do relógio.
//! shortcut: depende do Edge, que vem no Windows 10/11; trocar por WebView2 embutido se precisar
//! de controle da janela (lembrar tamanho, uma janela só).
use clutch_core::Engine;
use std::sync::Arc;
#[cfg(windows)]
use std::{path::PathBuf, process::Command};

/// Abre a tela numa janela própria; sem Edge, cai no navegador padrão.
pub fn open(url: &str) {
    #[cfg(windows)]
    {
        let edge = ["ProgramFiles(x86)", "ProgramFiles", "LOCALAPPDATA"]
            .iter()
            .filter_map(std::env::var_os)
            .map(|base| PathBuf::from(base).join(r"Microsoft\Edge\Application\msedge.exe"))
            .find(|p| p.is_file());
        let ok = edge.is_some_and(|e| Command::new(e).arg(format!("--app={url}")).arg("--window-size=1100,820").spawn().is_ok());
        if !ok {
            let _ = Command::new("cmd").args(["/C", "start", "", url]).spawn();
        }
    }
    #[cfg(not(windows))]
    let _ = url;
}

#[cfg(windows)]
static INSTANCE: std::sync::atomic::AtomicIsize = std::sync::atomic::AtomicIsize::new(0);

/// Solta a trava de cópia única (usado antes de abrir o instalador).
pub fn release_instance() {
    #[cfg(windows)]
    unsafe {
        let h = INSTANCE.swap(0, std::sync::atomic::Ordering::SeqCst);
        if h != 0 {
            let _ = windows::Win32::Foundation::CloseHandle(windows::Win32::Foundation::HANDLE(h as *mut _));
        }
    }
}

/// `false` = já há uma cópia aberta. O nome é o mesmo do `AppMutex` do instalador.
#[cfg(windows)]
pub fn single_instance() -> bool {
    use windows::{core::w, Win32::{Foundation::{GetLastError, ERROR_ALREADY_EXISTS}, System::Threading::CreateMutexW}};
    // O identificador fica aberto de propósito: o Windows solta a trava quando o processo sai.
    unsafe {
        match CreateMutexW(None, false, w!("ClutchReplaySingleInstance")) {
            Ok(h) if GetLastError() != ERROR_ALREADY_EXISTS => {
                INSTANCE.store(h.0 as isize, std::sync::atomic::Ordering::SeqCst);
                true
            }
            _ => false,
        }
    }
}

#[cfg(not(windows))]
pub fn single_instance() -> bool {
    true
}

/// Caixa de aviso do Windows, para erros que impedem o app de abrir.
pub fn alert(text: &str) {
    #[cfg(windows)]
    unsafe {
        use windows::{core::{w, HSTRING}, Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONWARNING}};
        MessageBoxW(None, &HSTRING::from(text), w!("Clutch Replay"), MB_ICONWARNING);
    }
    #[cfg(not(windows))]
    let _ = text;
}

/// Mantém o app vivo até o motor parar, com o ícone na bandeja.
#[cfg(not(windows))]
pub fn run(engine: Arc<Engine>, _url: String) {
    engine.wait();
}

#[cfg(windows)]
pub use tray::run;

#[cfg(windows)]
mod tray {
    use super::*;
    use std::{
        sync::{atomic::{AtomicBool, Ordering::SeqCst}, OnceLock},
        thread,
        time::Duration,
    };
    use windows::{
        core::{w, PCWSTR},
        Win32::{
            Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM},
            System::LibraryLoader::GetModuleHandleW,
            UI::{Shell::*, WindowsAndMessaging::*},
        },
    };

    const ICO: &[u8] = include_bytes!("../assets/clutch-replay.ico");
    const CLICK: u32 = WM_APP + 1;
    const OPEN: usize = 1;
    const QUIT: usize = 2;
    static APP: OnceLock<(Arc<Engine>, String)> = OnceLock::new();
    /// Vira true quando o motor terminou de parar (clip pendente já gravado).
    static STOPPED: AtomicBool = AtomicBool::new(false);
    /// Mensagem que o Explorer manda quando a barra de tarefas (re)nasce.
    static TASKBAR: OnceLock<u32> = OnceLock::new();
    const RETRY: usize = 1;

    /// A imagem de 32 px (segunda entrada) de dentro do .ico.
    fn image() -> &'static [u8] {
        let at = |o: usize| u32::from_le_bytes(ICO[o..o + 4].try_into().unwrap()) as usize;
        let entry = 6 + 16;
        &ICO[at(entry + 12)..][..at(entry + 8)]
    }

    unsafe fn menu(h: HWND) {
        let Ok(m) = CreatePopupMenu() else { return };
        let _ = AppendMenuW(m, MF_STRING, OPEN, w!("Abrir"));
        let _ = AppendMenuW(m, MF_STRING, QUIT, w!("Encerrar"));
        let mut p = POINT::default();
        let _ = GetCursorPos(&mut p);
        // Sem isto o menu não fecha ao clicar fora.
        let _ = SetForegroundWindow(h);
        let _ = TrackPopupMenu(m, TPM_RIGHTBUTTON, p.x, p.y, None, h, None);
        let _ = DestroyMenu(m);
    }

    unsafe extern "system" fn wndproc(h: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
        let Some((engine, url)) = APP.get() else { return DefWindowProcW(h, msg, wp, lp) };
        if TASKBAR.get() == Some(&msg) {
            add_icon(h);
            return LRESULT(0);
        }
        match msg {
            WM_TIMER if wp.0 == RETRY => add_icon(h),
            CLICK => match lp.0 as u32 {
                WM_LBUTTONUP => open(url),
                WM_RBUTTONUP => menu(h),
                _ => {}
            },
            WM_COMMAND if wp.0 == OPEN => open(url),
            WM_COMMAND if wp.0 == QUIT => engine.shutdown(),
            // Desligando o Windows: espera o motor gravar o que falta antes de deixar sair.
            WM_ENDSESSION if wp.0 != 0 => {
                engine.shutdown();
                for _ in 0..50 {
                    if STOPPED.load(SeqCst) {
                        break;
                    }
                    thread::sleep(Duration::from_millis(100));
                }
            }
            WM_DESTROY => PostQuitMessage(0),
            _ => return DefWindowProcW(h, msg, wp, lp),
        }
        LRESULT(0)
    }

    unsafe fn data(hwnd: HWND) -> NOTIFYICONDATAW {
        let mut data = NOTIFYICONDATAW { cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32, hWnd: hwnd, uID: 1, ..Default::default() };
        data.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        data.uCallbackMessage = CLICK;
        data.hIcon = CreateIconFromResourceEx(image(), true, 0x0003_0000, 32, 32, LR_DEFAULTCOLOR).unwrap_or_default();
        for (d, s) in data.szTip.iter_mut().zip("Clutch Replay".encode_utf16()) {
            *d = s;
        }
        data
    }

    /// Põe o ícone na bandeja; se a barra de tarefas ainda não está pronta, tenta de novo.
    unsafe fn add_icon(h: HWND) {
        if Shell_NotifyIconW(NIM_ADD, &data(h)).as_bool() {
            let _ = KillTimer(Some(h), RETRY);
        } else {
            SetTimer(Some(h), RETRY, 2000, None);
        }
    }

    unsafe fn create() -> windows::core::Result<HWND> {
        let inst = GetModuleHandleW(None)?;
        let class = w!("ClutchReplayTray");
        let _ = TASKBAR.set(RegisterWindowMessageW(w!("TaskbarCreated")));
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: inst.into(), lpszClassName: class, ..Default::default() });
        CreateWindowExW(Default::default(), class, PCWSTR::null(), WS_OVERLAPPED, 0, 0, 0, 0, None, None, Some(inst.into()), None)
    }

    pub fn run(engine: Arc<Engine>, url: String) {
        let _ = APP.set((engine.clone(), url));
        let window = match unsafe { create() } {
            Ok(h) => h,
            Err(e) => {
                clutch_core::clog!("[bandeja] não consegui criar a janela do ícone: {e:?}");
                return engine.wait();
            }
        };
        unsafe { add_icon(window) };
        // Quando o motor parar (pela tela ou pelo menu), fecha a janela escondida e o app sai.
        let hwnd = window.0 as isize;
        thread::spawn(move || {
            engine.wait();
            STOPPED.store(true, SeqCst);
            unsafe {
                let _ = PostMessageW(Some(HWND(hwnd as *mut _)), WM_CLOSE, WPARAM(0), LPARAM(0));
            }
        });
        unsafe {
            let mut msg = MSG::default();
            while GetMessageW(&mut msg, None, 0, 0).0 > 0 {
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
            let _ = Shell_NotifyIconW(NIM_DELETE, &data(window));
        }
    }

    #[cfg(test)]
    mod tests {
        #[test]
        fn icon_entry_is_32px() {
            let img = super::image();
            assert_eq!((img[0], img[4]), (40, 32), "cabeçalho BMP de 32 px de largura");
        }
    }
}
