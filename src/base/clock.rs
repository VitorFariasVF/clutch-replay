//! Relógio em µs compartilhado entre capturador e gatilhos.
//! No Windows é o QPC, o mesmo da captura (SystemRelativeTime).
#[cfg(windows)]
pub fn now_us() -> u64 {
    use windows::Win32::System::Performance::{QueryPerformanceCounter, QueryPerformanceFrequency};
    let (mut c, mut f) = (0i64, 0i64);
    unsafe {
        let _ = QueryPerformanceCounter(&mut c);
        let _ = QueryPerformanceFrequency(&mut f);
    }
    (c as u128 * 1_000_000 / f.max(1) as u128) as u64
}

#[cfg(not(windows))]
pub fn now_us() -> u64 {
    use std::{sync::OnceLock, time::Instant};
    static T0: OnceLock<Instant> = OnceLock::new();
    T0.get_or_init(Instant::now).elapsed().as_micros() as u64
}
