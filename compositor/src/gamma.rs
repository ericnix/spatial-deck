//! `wlr-gamma-control-unstable-v1` + aplicação da rampa no frame final.
//!
//! Como no `screencopy.rs`, o Smithay 0.7 não publica este protocolo: o XML
//! fica em `compositor/protocols/` e as ligações são geradas com
//! `wayland-scanner`. Um cliente (ou o próprio night light do deck) define a
//! rampa RGB de `GAMMA_SIZE` entradas por canal e o compositor a aplica como
//! pós-processo no framebuffer já composto — assim o efeito atinge **todas**
//! as janelas, inclusive as reais.
//!
//! No modo aninhado não há CRTC/KMS onde encaixar uma LUT de hardware, então a
//! rampa sai por leitura do framebuffer e uma textura por cima (um passe extra
//! só enquanto há rampa ativa). Sem rampa o caminho de render não muda.

use std::{io::Read, os::unix::io::OwnedFd, sync::OnceLock};

use smithay::{
    reexports::wayland_server::{
        Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource,
    },
};
use tracing::{debug, info, warn};

use crate::App;

pub mod protocol {
    use smithay::reexports::wayland_server;
    use smithay::reexports::wayland_server::protocol::*;

    pub mod __interfaces {
        use smithay::reexports::wayland_server::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("./protocols/wlr-gamma-control-unstable-v1.xml");
    }
    use self::__interfaces::*;

    wayland_scanner::generate_server_code!("./protocols/wlr-gamma-control-unstable-v1.xml");
}

use protocol::{
    zwlr_gamma_control_manager_v1::{self, ZwlrGammaControlManagerV1},
    zwlr_gamma_control_v1::{self, ZwlrGammaControlV1},
};

/// Entradas por canal na rampa (é o que o compositor anuncia em `gamma_size`).
pub const GAMMA_SIZE: u32 = 256;

/// Rampas do night light do deck: aproximação de ~4500K (vermelho intacto,
/// azul cortado), calculada uma vez.
pub fn night_light_ramp() -> &'static [u16] {
    static RAMP: OnceLock<Vec<u16>> = OnceLock::new();
    RAMP.get_or_init(|| {
        const FACTORS: [f32; 3] = [1.0, 0.93, 0.78];
        let mut ramp = Vec::with_capacity(GAMMA_SIZE as usize * 3);
        for factor in FACTORS {
            for index in 0..GAMMA_SIZE {
                let normalized = index as f32 / (GAMMA_SIZE - 1) as f32;
                let value = (normalized * factor).clamp(0.0, 1.0) * 65535.0;
                ramp.push(value.round() as u16);
            }
        }
        ramp
    })
}

/// Aplica a rampa (`r`, `g`, `b`, cada uma com `GAMMA_SIZE` entradas u16)
/// sobre um RGBA já composto.
pub fn apply_lut(rgba: &mut [u8], lut: &[u16]) {
    let size = GAMMA_SIZE as usize;
    if lut.len() != size * 3 || !rgba.len().is_multiple_of(4) {
        return;
    }
    let mut tables = [[0u8; 256]; 3];
    for (channel, table) in tables.iter_mut().enumerate() {
        for (index, entry) in lut[channel * size..(channel + 1) * size]
            .iter()
            .enumerate()
        {
            table[index] = (entry >> 8) as u8;
        }
    }
    for pixel in rgba.as_chunks_mut::<4>().0 {
        pixel[0] = tables[0][pixel[0] as usize];
        pixel[1] = tables[1][pixel[1] as usize];
        pixel[2] = tables[2][pixel[2] as usize];
    }
}

/// A rampa é identidade? (aí não há o que aplicar)
pub fn is_identity(lut: &[u16]) -> bool {
    let size = GAMMA_SIZE as usize;
    if lut.len() != size * 3 {
        return true;
    }
    lut.iter().enumerate().all(|(index, value)| {
        let channel_index = index % size;
        let expected = (channel_index * 65535 / (size - 1)) as i32;
        ((*value as i32) - expected).abs() <= 512
    })
}

impl App {
    /// Cliente pediu controle da rampa (um por saída).
    pub fn gamma_bind(&mut self, control: ZwlrGammaControlV1) {
        if self.gamma.is_some() {
            // Regra do protocolo: o segundo cliente recebe `failed`.
            warn!("gamma: outro cliente já controla a rampa, recusando");
            control.failed();
            return;
        }
        info!("gamma: cliente assumiu o controle da rampa");
        control.gamma_size(GAMMA_SIZE);
        self.gamma = Some(GammaControl {
            control,
            lut: None,
        });
        self.needs_redraw = true;
    }

    /// `set_gamma`: a rampa vem num fd com `GAMMA_SIZE * 3` entradas u16.
    pub fn gamma_set(&mut self, control: &ZwlrGammaControlV1, fd: OwnedFd) {
        let expected = GAMMA_SIZE as usize * 3 * 2;
        let mut bytes = vec![0u8; expected];
        let mut file = std::fs::File::from(fd);
        if let Err(error) = file.read_exact(&mut bytes) {
            warn!(%error, "gamma: rampa incompleta do cliente");
            control.post_error(
                zwlr_gamma_control_v1::Error::InvalidGamma,
                "rampa incompleta",
            );
            return;
        }
        let lut: Vec<u16> = bytes
            .as_chunks::<2>().0.iter()
            .map(|pair| u16::from_le_bytes([pair[0], pair[1]]))
            .collect();

        let Some(current) = self.gamma.as_mut() else {
            control.post_error(
                zwlr_gamma_control_v1::Error::InvalidGamma,
                "set_gamma sem get_gamma_control",
            );
            return;
        };
        if current.control.id() != control.id() {
            control.failed();
            return;
        }
        debug!("gamma: rampa recebida ({} entradas/canal)", GAMMA_SIZE);
        current.lut = Some(lut);
        self.needs_redraw = true;
    }

    /// O cliente destruiu o controle: a rampa volta ao normal.
    pub fn gamma_release(&mut self, control: &ZwlrGammaControlV1) {
        if self
            .gamma
            .as_ref()
            .is_some_and(|current| current.control.id() == control.id())
        {
            info!("gamma: cliente soltou o controle da rampa");
            self.gamma = None;
            self.needs_redraw = true;
        }
    }

    /// Rampas vigentes para o próximo frame: a do cliente externo vence; sem
    /// ela vale a do night light do deck.
    pub fn effective_gamma(&self) -> Option<&[u16]> {
        if let Some(current) = self.gamma.as_ref() {
            if let Some(lut) = current.lut.as_ref() {
                if !is_identity(lut) {
                    return Some(lut);
                }
            }
        }
        if self.night_light {
            return Some(night_light_ramp());
        }
        None
    }
}

/// Estado do controle de gamma de um cliente.
pub struct GammaControl {
    pub control: ZwlrGammaControlV1,
    /// `None` enquanto não chegou `set_gamma`.
    pub lut: Option<Vec<u16>>,
}

// ---------------------------------------------------------------------------
// Ligações do protocolo
// ---------------------------------------------------------------------------

impl GlobalDispatch<ZwlrGammaControlManagerV1, ()> for App {
    fn bind(
        _state: &mut Self,
        _handle: &DisplayHandle,
        _client: &Client,
        resource: New<ZwlrGammaControlManagerV1>,
        _global_data: &(),
        data_init: &mut DataInit<'_, Self>,
    ) {
        data_init.init::<ZwlrGammaControlManagerV1, ()>(resource, ());
    }
}

impl Dispatch<ZwlrGammaControlManagerV1, ()> for App {
    fn request(
        state: &mut Self,
        _client: &Client,
        _resource: &ZwlrGammaControlManagerV1,
        request: <ZwlrGammaControlManagerV1 as Resource>::Request,
        _data: &(),
        _handle: &DisplayHandle,
        data_init: &mut DataInit<'_, Self>,
    ) {
        match request {
            zwlr_gamma_control_manager_v1::Request::GetGammaControl { id, output: _ } => {
                let control = data_init.init::<ZwlrGammaControlV1, ()>(id, ());
                state.gamma_bind(control);
            }
            zwlr_gamma_control_manager_v1::Request::Destroy => {}
        }
    }
}

impl Dispatch<ZwlrGammaControlV1, ()> for App {
    fn request(
        state: &mut Self,
        _client: &Client,
        resource: &ZwlrGammaControlV1,
        request: <ZwlrGammaControlV1 as Resource>::Request,
        _data: &(),
        _handle: &DisplayHandle,
        _data_init: &mut DataInit<'_, Self>,
    ) {
        match request {
            zwlr_gamma_control_v1::Request::SetGamma { fd } => {
                state.gamma_set(resource, fd);
            }
            zwlr_gamma_control_v1::Request::Destroy => {
                state.gamma_release(resource);
            }
        }
    }

    fn destroyed(
        state: &mut Self,
        _client: smithay::reexports::wayland_server::backend::ClientId,
        resource: &ZwlrGammaControlV1,
        _data: &(),
    ) {
        state.gamma_release(resource);
    }
}

// O código gerado referencia `super::wayland_server`.
#[allow(unused_imports)]
use smithay::reexports::wayland_server;

#[cfg(test)]
mod tests {
    use super::{apply_lut, is_identity, night_light_ramp, GAMMA_SIZE};

    #[test]
    fn identity_ramp_passes_through() {
        let mut rgba = vec![0u8; 4 * 8];
        for (index, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let value = (index * 37 % 256) as u8;
            pixel[0] = value;
            pixel[1] = value;
            pixel[2] = value;
            pixel[3] = 0xff;
        }
        let identity: Vec<u16> = (0..GAMMA_SIZE as usize * 3)
            .map(|index| {
                let channel = index % GAMMA_SIZE as usize;
                (channel * 65535 / (GAMMA_SIZE as usize - 1)) as u16
            })
            .collect();
        assert!(is_identity(&identity));
        let before = rgba.clone();
        apply_lut(&mut rgba, &identity);
        assert_eq!(rgba, before);
    }

    #[test]
    fn night_light_ramp_cools_the_blue_channel() {
        let ramp = night_light_ramp();
        assert_eq!(ramp.len(), GAMMA_SIZE as usize * 3);
        let size = GAMMA_SIZE as usize;
        // No topo da rampa o vermelho fica inteiro e o azul é cortado.
        assert!(ramp[size - 1] >= 65000);
        assert!(ramp[size - 1 + 2 * size] < 65000);
        assert!(ramp[size - 1 + 2 * size] > 40000);
        assert!(!is_identity(ramp));

        // E o efeito anda na direção certa: azul escurece, vermelho não.
        let mut rgba = vec![0u8; 4];
        rgba[0] = 255;
        rgba[1] = 255;
        rgba[2] = 255;
        apply_lut(&mut rgba, ramp);
        assert_eq!(rgba[0], 255);
        assert!(rgba[2] < 200, "azul deveria escurecer, veio {}", rgba[2]);
        assert!(rgba[1] < 255 && rgba[1] > 200);
    }
}
