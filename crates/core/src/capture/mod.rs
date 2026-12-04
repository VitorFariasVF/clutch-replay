//! Captura de vídeo (Windows Graphics Capture + encoder por hardware), GPU e detecção do jogo.
pub mod detect;
pub mod gpu;
#[cfg(windows)]
pub mod win;

/// Tamanho do vídeo gravado: reduz para `target_h` linhas mantendo a proporção (0 = não reduz;
/// nunca amplia). Largura e altura pares, como o NV12 exige.
pub fn output_size(w: u32, h: u32, target_h: u32) -> (u32, u32) {
    if target_h == 0 || target_h >= h {
        return (w, h);
    }
    (((w as u64 * target_h as u64 / h as u64) as u32) & !1, target_h & !1)
}

/// Limita a taxa: diz se o quadro do instante `t` entra, e atualiza o próximo horário.
/// Unidades de 100 ns. A folga de 1/4 de intervalo absorve a variação do monitor.
pub fn take_frame(t: i64, next: &mut i64, fps: u32) -> bool {
    let step = 10_000_000 / fps as i64;
    if t < *next - step / 4 {
        return false;
    }
    *next = (*next + step).max(t);
    true
}

#[cfg(test)]
mod size_tests {
    use super::*;

    #[test]
    fn scales_down_only() {
        assert_eq!(output_size(2560, 1440, 1080), (1920, 1080));
        assert_eq!(output_size(2560, 1440, 0), (2560, 1440));
        assert_eq!(output_size(1280, 720, 1080), (1280, 720));
    }

    #[test]
    fn limits_frame_rate() {
        for (monitor, fps) in [(144, 60), (144, 30), (60, 60), (240, 120)] {
            let mut next = 0;
            let n = (0..monitor * 10).filter(|i| take_frame(*i as i64 * 10_000_000 / monitor as i64, &mut next, fps)).count();
            assert!((n as i64 - fps as i64 * 10).abs() <= fps as i64 / 2, "{monitor} Hz, {fps} fps: {n} quadros em 10 s");
        }
    }
}
