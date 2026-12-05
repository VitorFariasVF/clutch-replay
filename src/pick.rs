//! Janela do Windows para escolher uma pasta ou um arquivo. Bloqueia: chame fora da thread da tela.
use std::path::PathBuf;

/// `None` = cancelado (ou o Windows não abriu a janela).
#[cfg(windows)]
pub fn pick(folder: bool) -> Option<PathBuf> {
    use windows::Win32::{
        System::Com::{CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED},
        UI::Shell::{FileOpenDialog, IFileOpenDialog, FOS_FORCEFILESYSTEM, FOS_PICKFOLDERS, SIGDN_FILESYSPATH},
    };
    unsafe {
        CoInitializeEx(None, COINIT_APARTMENTTHREADED).ok().ok()?;
        let chosen = (|| {
            let dialog: IFileOpenDialog = CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
            let mut options = dialog.GetOptions().ok()? | FOS_FORCEFILESYSTEM;
            if folder {
                options |= FOS_PICKFOLDERS;
            }
            dialog.SetOptions(options).ok()?;
            dialog.Show(None).ok()?;
            let name = dialog.GetResult().ok()?.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
            let path = name.to_string().ok().map(PathBuf::from);
            CoTaskMemFree(Some(name.0 as *const _));
            path
        })();
        CoUninitialize();
        chosen
    }
}

#[cfg(not(windows))]
pub fn pick(_: bool) -> Option<PathBuf> {
    None
}
