//! Copiar um clip para a área de transferência, como o Explorador faz (colar no Discord, no
//! WhatsApp ou numa pasta).
use std::path::Path;

#[cfg(windows)]
pub fn copy_file(path: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows::Win32::{
        Foundation::{GlobalFree, HANDLE, HWND},
        System::{
            DataExchange::{CloseClipboard, EmptyClipboard, OpenClipboard, SetClipboardData},
            Memory::{GlobalAlloc, GlobalLock, GlobalUnlock, GMEM_MOVEABLE, GMEM_ZEROINIT},
            Ole::CF_HDROP,
        },
        UI::Shell::DROPFILES,
    };
    if !path.is_file() {
        return Err("Clip não encontrado.".into());
    }
    // Lista de arquivos em UTF-16, terminada por dois zeros.
    let list: Vec<u16> = path.as_os_str().encode_wide().chain([0, 0]).collect();
    let header = std::mem::size_of::<DROPFILES>();
    unsafe {
        let mem = GlobalAlloc(GMEM_MOVEABLE | GMEM_ZEROINIT, header + list.len() * 2).map_err(|e| e.message())?;
        let ptr = GlobalLock(mem) as *mut u8;
        if ptr.is_null() {
            let _ = GlobalFree(Some(mem));
            return Err("Sem memória para copiar.".into());
        }
        (ptr as *mut DROPFILES).write(DROPFILES { pFiles: header as u32, fWide: true.into(), ..Default::default() });
        std::ptr::copy_nonoverlapping(list.as_ptr(), ptr.add(header) as *mut u16, list.len());
        let _ = GlobalUnlock(mem);
        if OpenClipboard(Some(HWND::default())).is_err() {
            let _ = GlobalFree(Some(mem));
            return Err("A área de transferência está em uso por outro programa.".into());
        }
        let _ = EmptyClipboard();
        // Depois que o Windows aceita, a memória passa a ser dele.
        let result = SetClipboardData(u32::from(CF_HDROP.0), Some(HANDLE(mem.0)));
        let _ = CloseClipboard();
        if let Err(e) = result {
            let _ = GlobalFree(Some(mem));
            return Err(e.message());
        }
    }
    Ok(())
}

#[cfg(not(windows))]
pub fn copy_file(_: &Path) -> Result<(), String> {
    Err("Só existe no Windows.".into())
}
