//! Janela do night light (puro Rust, testável no host).
//!
//! O filtro em si é CSS no shell (no modo aninhado não há gamma no
//! compositor); este módulo só decide se a janela horária está ativa.

/// `HH:MM` (00:00–23:59) em minutos desde meia-noite.
pub fn parse_hhmm(value: &str) -> Option<u32> {
    let mut parts = value.split(':');
    let hours = parts.next()?.trim();
    let minutes = parts.next()?.trim();
    // `HH:MM` sempre com dois dígitos (é o que o <input type="time"> emite).
    if hours.len() != 2 || minutes.len() != 2 {
        return None;
    }
    let hours: u32 = hours.parse().ok()?;
    let minutes: u32 = minutes.parse().ok()?;
    (hours < 24 && minutes < 60).then_some(hours * 60 + minutes)
}

/// Janela ligada agora. Uma janela que atravessa a meia-noite (19:00→07:00)
/// fica ligada fora do intervalo normal; horários iguais nunca ligam.
pub fn night_window_active(now: u32, from: u32, to: u32) -> bool {
    if from == to {
        false
    } else if from < to {
        now >= from && now < to
    } else {
        now >= from || now < to
    }
}

#[cfg(test)]
mod tests {
    use super::{night_window_active, parse_hhmm};

    #[test]
    fn parses_hhmm() {
        assert_eq!(parse_hhmm("19:00"), Some(19 * 60));
        assert_eq!(parse_hhmm("07:30"), Some(7 * 60 + 30));
        assert_eq!(parse_hhmm("23:59"), Some(23 * 60 + 59));
        assert_eq!(parse_hhmm("24:00"), None);
        assert_eq!(parse_hhmm("12:60"), None);
        assert_eq!(parse_hhmm("9:5"), None);
        assert_eq!(parse_hhmm(""), None);
        assert_eq!(parse_hhmm("agora"), None);
    }

    #[test]
    fn window_within_the_day() {
        // 19:00 -> 21:00
        assert!(!night_window_active(18 * 60 + 59, 19 * 60, 21 * 60));
        assert!(night_window_active(19 * 60, 19 * 60, 21 * 60));
        assert!(night_window_active(20 * 60, 19 * 60, 21 * 60));
        assert!(!night_window_active(21 * 60, 19 * 60, 21 * 60));
    }

    #[test]
    fn window_crossing_midnight() {
        // 19:00 -> 07:00: ligada à noite e de madrugada
        assert!(night_window_active(23 * 60, 19 * 60, 7 * 60));
        assert!(night_window_active(3 * 60, 19 * 60, 7 * 60));
        assert!(!night_window_active(7 * 60, 19 * 60, 7 * 60));
        assert!(!night_window_active(12 * 60, 19 * 60, 7 * 60));
        assert!(!night_window_active(18 * 60 + 59, 19 * 60, 7 * 60));
        assert!(night_window_active(19 * 60, 19 * 60, 7 * 60));
    }

    #[test]
    fn empty_window_never_lights() {
        assert!(!night_window_active(12 * 60, 19 * 60, 19 * 60));
    }
}
