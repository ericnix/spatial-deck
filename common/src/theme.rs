//! Temas visuais compartilhados pelo compositor e pelo frontend.
//!
//! O nome serializado é o mesmo usado no atributo `data-canvas-theme` do
//! frontend e no campo `theme` das mensagens IPC:
//!
//! - `default`
//! - `minimalist`
//! - `minimalist-dark`
//! - `oxidized-iron`
//! - `nord`
//! - `mondrian`

use serde::{Deserialize, Serialize};

/// Tema aplicado ao canvas, aos cartões e às bordas das janelas nativas.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum CanvasTheme {
    /// Tema escuro original do Spatial Deck.
    #[default]
    Default,
    /// Modo claro monocromático com grid de papel milimetrado.
    Minimalist,
    /// Modo escuro monocromático: fundo negro, letras e contornos brancos.
    MinimalistDark,
    /// Tema escuro com tons de ferro oxidado.
    OxidizedIron,
    /// Paleta Nord: azul-acinzentado escuro com acentos frost.
    Nord,
    /// Composição geométrica inspirada em Mondrian, com primárias e linhas pretas.
    Mondrian,
}

impl CanvasTheme {
    /// Todos os temas na ordem exibida pelo seletor do HUD.
    pub const ALL: [Self; 6] = [
        Self::Default,
        Self::Minimalist,
        Self::MinimalistDark,
        Self::OxidizedIron,
        Self::Nord,
        Self::Mondrian,
    ];

    /// Nome canônico usado no CSS e no protocolo IPC.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Default => "default",
            Self::Minimalist => "minimalist",
            Self::MinimalistDark => "minimalist-dark",
            Self::OxidizedIron => "oxidized-iron",
            Self::Nord => "nord",
            Self::Mondrian => "mondrian",
        }
    }

    /// Converte um nome vindo da URL, do `localStorage` ou do IPC.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "default" => Some(Self::Default),
            "minimalist" => Some(Self::Minimalist),
            "minimalist-dark" | "minimalist_dark" => Some(Self::MinimalistDark),
            "oxidized-iron" | "oxidized_iron" => Some(Self::OxidizedIron),
            "nord" => Some(Self::Nord),
            "mondrian" => Some(Self::Mondrian),
            _ => None,
        }
    }
}

impl std::fmt::Display for CanvasTheme {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl std::str::FromStr for CanvasTheme {
    type Err = ();

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::from_name(value).ok_or(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn serialized_names_match_css_and_ipc() {
        assert_eq!(CanvasTheme::ALL.len(), 6);
        assert_eq!(
            serde_json::to_string(&CanvasTheme::Minimalist).unwrap(),
            "\"minimalist\""
        );
        assert_eq!(
            serde_json::to_string(&CanvasTheme::MinimalistDark).unwrap(),
            "\"minimalist-dark\""
        );
        assert_eq!(
            serde_json::to_string(&CanvasTheme::OxidizedIron).unwrap(),
            "\"oxidized-iron\""
        );
        assert_eq!(
            serde_json::to_string(&CanvasTheme::Nord).unwrap(),
            "\"nord\""
        );
        assert_eq!(
            serde_json::to_string(&CanvasTheme::Mondrian).unwrap(),
            "\"mondrian\""
        );
        assert_eq!(
            CanvasTheme::from_name("minimalist_dark"),
            Some(CanvasTheme::MinimalistDark)
        );
        assert_eq!(CanvasTheme::from_name("oxidized_iron"), Some(CanvasTheme::OxidizedIron));
        assert_eq!(CanvasTheme::from_name("nord"), Some(CanvasTheme::Nord));
        assert_eq!(CanvasTheme::from_name("mondrian"), Some(CanvasTheme::Mondrian));
        assert_eq!(CanvasTheme::from_name("unknown"), None);
    }
}

/// Cores base do tema Mondrian, na ordem vermelho, amarelo, azul.
pub const MONDRIAN_PRIMARY_RGB: [[u8; 3]; 3] = [
    [0xd6, 0x28, 0x28],
    [0xf2, 0xc1, 0x4e],
    [0x21, 0x5f, 0xa7],
];

/// Número de slots na paleta tonal Mondrian (três primárias × tons claros/escuros).
pub const MONDRIAN_WINDOW_SLOT_CAPACITY: usize = 3 * (1 + 2 * 255);

/// Procura o próximo slot cujo RGB ainda não esteja em uso.
pub fn mondrian_next_window_slot(used_colors: &[[u8; 3]]) -> Option<usize> {
    (0..MONDRIAN_WINDOW_SLOT_CAPACITY).find(|slot| {
        let candidate = mondrian_window_rgb(*slot);
        !used_colors.contains(&candidate)
    })
}

/// Cor RGB única por slot enquanto houver janelas abertas.
///
/// Os slots alternam entre as três primárias; slots posteriores variam o tom
/// da família sem introduzir novas famílias cromáticas.
pub fn mondrian_window_rgb(slot: usize) -> [u8; 3] {
    let base = MONDRIAN_PRIMARY_RGB[slot % MONDRIAN_PRIMARY_RGB.len()];
    let shade = slot / MONDRIAN_PRIMARY_RGB.len();
    if shade == 0 {
        return base;
    }

    // Primeiro oferece tons em passos visíveis (~12.5%); depois preenche os
    // intervalos com passos finos, mantendo as famílias primárias. O alocador
    // pula RGBs que colidem após arredondamento.
    const COARSE: [u16; 8] = [32, 64, 96, 128, 160, 192, 224, 255];
    let family = slot % MONDRIAN_PRIMARY_RGB.len();
    let (amount, toward_white) = if slot < 51 {
        let shade = slot / MONDRIAN_PRIMARY_RGB.len();
        (COARSE[shade.div_ceil(2) - 1], shade % 2 == 1)
    } else {
        let fine = slot - 51;
        let tone = fine / MONDRIAN_PRIMARY_RGB.len();
        let fine_index = tone / 2;
        let amount = (1..=255)
            .filter(|value| !COARSE.contains(value))
            .nth(fine_index)
            .unwrap_or(255);
        (amount, tone.is_multiple_of(2))
    };
    let base = MONDRIAN_PRIMARY_RGB[family];
    base.map(|channel| {
        let channel = channel as u16;
        if toward_white {
            (channel + (255 - channel) * amount / 256) as u8
        } else {
            (channel * (256 - amount) / 256) as u8
        }
    })
}

/// Se a cor de texto deve ser preta para manter contraste com uma barra.
pub fn mondrian_window_uses_dark_ink(rgb: [u8; 3]) -> bool {
    let linear = |channel: u8| {
        let value = channel as f64 / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(rgb[0]) + 0.7152 * linear(rgb[1]) + 0.0722 * linear(rgb[2]) > 0.179
}

#[cfg(test)]
mod mondrian_palette_tests {
    use super::{
        mondrian_next_window_slot, mondrian_window_rgb, mondrian_window_uses_dark_ink,
        MONDRIAN_PRIMARY_RGB, MONDRIAN_WINDOW_SLOT_CAPACITY,
    };

    #[test]
    fn window_palette_starts_with_the_three_primaries_and_varies_tones() {
        assert_eq!(mondrian_window_rgb(0), MONDRIAN_PRIMARY_RGB[0]);
        assert_eq!(mondrian_window_rgb(1), MONDRIAN_PRIMARY_RGB[1]);
        assert_eq!(mondrian_window_rgb(2), MONDRIAN_PRIMARY_RGB[2]);
        let unique: std::collections::HashSet<_> =
            (0..MONDRIAN_WINDOW_SLOT_CAPACITY).map(mondrian_window_rgb).collect();
        assert!(
            unique.len() >= 1300,
            "tons insuficientemente distintos: {}",
            unique.len()
        );
    }

    #[test]
    fn allocator_never_reuses_a_live_window_color() {
        let mut used = Vec::new();
        let mut slots = Vec::new();
        for _ in 0..24 {
            let slot = mondrian_next_window_slot(&used).expect("paleta disponível");
            let rgb = mondrian_window_rgb(slot);
            assert!(!used.contains(&rgb));
            slots.push(slot);
            used.push(rgb);
        }
        assert_eq!(slots[0], 0);
        assert_eq!(slots[1], 1);
        assert_eq!(slots[2], 2);
        assert_eq!(slots.len(), used.len());
        // Ao fechar a primeira janela, seu slot/color fica livre para a próxima.
        used.remove(0);
        assert_eq!(mondrian_next_window_slot(&used), Some(slots[0]));
    }

    #[test]
    fn text_ink_contrasts_with_primary_colors() {
        assert!(!mondrian_window_uses_dark_ink(MONDRIAN_PRIMARY_RGB[0]));
        assert!(mondrian_window_uses_dark_ink(MONDRIAN_PRIMARY_RGB[1]));
        assert!(!mondrian_window_uses_dark_ink(MONDRIAN_PRIMARY_RGB[2]));
    }

    #[test]
    fn every_allocatable_window_tone_has_readable_ink() {
        let linear = |channel: u8| {
            let value = channel as f64 / 255.0;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        for slot in 0..MONDRIAN_WINDOW_SLOT_CAPACITY {
            let rgb = mondrian_window_rgb(slot);
            let luminance =
                0.2126 * linear(rgb[0]) + 0.7152 * linear(rgb[1]) + 0.0722 * linear(rgb[2]);
            let contrast = if mondrian_window_uses_dark_ink(rgb) {
                (luminance + 0.05) / 0.05
            } else {
                1.05 / (luminance + 0.05)
            };
            assert!(contrast >= 4.5, "slot {slot} contraste {contrast:.2}");
        }
    }
}
