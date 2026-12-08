//! "Iniciar com o Windows": um valor em HKCU\...\Run, o mesmo que o instalador usa.
#[cfg(windows)]
mod imp {
    use std::{os::windows::process::CommandExt, process::{Command, Output}};
    const KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
    const NAME: &str = "ClutchReplay";

    fn reg(args: &[&str]) -> std::io::Result<Output> {
        // 0x0800_0000 = CREATE_NO_WINDOW
        Command::new("reg").args(args).creation_flags(0x0800_0000).output()
    }

    pub fn enabled() -> bool {
        reg(&["query", KEY, "/v", NAME]).is_ok_and(|o| o.status.success())
    }

    pub fn set(on: bool) -> Result<(), String> {
        if on == enabled() {
            return Ok(());
        }
        let out = if on {
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            reg(&["add", KEY, "/v", NAME, "/t", "REG_SZ", "/d", &super::command(&exe.display().to_string()), "/f"])
        } else {
            reg(&["delete", KEY, "/v", NAME, "/f"])
        };
        match out {
            Ok(o) if o.status.success() => Ok(()),
            _ => Err("O Windows não aceitou a mudança.".into()),
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn enabled() -> bool { false }
    pub fn set(_: bool) -> Result<(), String> { Err("Só no Windows.".into()) }
}

pub use imp::{enabled, set};

/// Linha gravada no registro: caminho entre aspas (pode ter espaços) e modo sem janela.
#[cfg_attr(not(windows), allow(dead_code))]
fn command(exe: &str) -> String {
    format!("\"{exe}\" --background")
}

#[cfg(test)]
mod tests {
    #[test]
    fn quotes_paths_with_spaces() {
        assert_eq!(super::command(r"C:\Program Files\a.exe"), r#""C:\Program Files\a.exe" --background"#);
    }
}
