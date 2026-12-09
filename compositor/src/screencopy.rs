//! `wlr-screencopy-unstable-v1` implementado à mão.
//!
//! O Smithay 0.7 não publica este protocolo (nem `grim` nem `wf-recorder`
//! enxergariam o compositor), então o XML fica vendored em
//! `compositor/protocols/` e as ligações são geradas aqui com
//! `wayland-scanner`. O desenho é o do protocolo:
//!
//! 1. `capture_output`/`capture_output_region` → o compositor anuncia com o
//!    evento `buffer` o formato/tamanho/stride que o cliente deve alocar;
//! 2. o cliente manda `copy(buffer)`;
//! 3. no próximo render (back buffer ainda válido) os pixels são copiados e
//!    o composto recebe `flags` + `ready` — ou `failed`.
//!
//! Só buffers `wl_shm` no formato `XRGB8888` (o que `grim` pede); dmabuf não
//! é anunciado. Sem frame callback recente (janela oculta) a cópia falha
//! rápido em vez de bloquear o loop, igual ao screenshot por IPC.

use std::time::{SystemTime, UNIX_EPOCH};

use smithay::{
    reexports::wayland_server::{
        self,
        protocol::{wl_buffer::WlBuffer, wl_shm::Format as ShmFormat},
        Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource,
    },
    utils::{Physical, Rectangle, Size},
    wayland::shm::with_buffer_contents_mut,
};
use tracing::{debug, warn};

use crate::App;

pub mod protocol {
    use smithay::reexports::wayland_server;
    use smithay::reexports::wayland_server::protocol::*;

    pub mod __interfaces {
        use smithay::reexports::wayland_server::protocol::__interfaces::*;
        wayland_scanner::generate_interfaces!("./protocols/wlr-screencopy-unstable-v1.xml");
    }
    use self::__interfaces::*;

    wayland_scanner::generate_server_code!("./protocols/wlr-screencopy-unstable-v1.xml");
}

use protocol::{
    zwlr_screencopy_frame_v1::{self, ZwlrScreencopyFrameV1},
    zwlr_screencopy_manager_v1::ZwlrScreencopyManagerV1,
};

/// Versão anunciada no registry (v1: só `wl_shm`, sem `buffer_done`).
pub const SCREENCOPY_VERSION: u32 = 1;

/// Um pedido de captura aceito: região da saída + buffer do cliente.
pub struct ScreencopyRequest {
    pub frame: ZwlrScreencopyFrameV1,
    /// Região em pixels da saída (recortada aos limites da saída).
    pub region: Rectangle<i32, Physical>,
    /// Preenchido quando o cliente manda `copy`.
    pub buffer: Option<WlBuffer>,
}

impl App {
    /// Anuncia o buffer que o cliente deve alocar e guarda o pedido.
    pub fn screencopy_begin(
        &mut self,
        frame: ZwlrScreencopyFrameV1,
        region: Option<Rectangle<i32, Physical>>,
    ) {
        // Pixels físicos: é o que o render desenha e o que o RGBA usa.
        let Some(output_size) = self.output.current_mode().map(|mode| mode.size) else {
            frame.failed();
            return;
        };
        let region = region
            .map(|asked| clip_to_output(asked, output_size))
            .unwrap_or_else(|| Rectangle::from_size(output_size));
        if region.size.w <= 0 || region.size.h <= 0 {
            frame.failed();
            return;
        }

        let width = region.size.w as u32;
        let height = region.size.h as u32;
        // `XRGB8888` little-endian: B,G,R,X — é o que grim/wf-recorder
        // alocam quando o compositor anuncia este formato.
        frame.buffer(ShmFormat::Xrgb8888, width, height, width * 4);

        debug!(width, height, "screencopy: buffer anunciado");
        self.screencopy.push(ScreencopyRequest {
            frame,
            region,
            buffer: None,
        });
    }

    /// Cliente pediu a cópia: valida, enfileira e pede um quadro novo.
    pub fn screencopy_copy(&mut self, frame: &ZwlrScreencopyFrameV1, buffer: WlBuffer) {
        let Some(request) = self
            .screencopy
            .iter_mut()
            .find(|request| request.frame.id() == frame.id())
        else {
            frame.post_error(
                zwlr_screencopy_frame_v1::Error::InvalidBuffer,
                "copy sem capture correspondente",
            );
            return;
        };
        if request.buffer.is_some() {
            frame.post_error(
                zwlr_screencopy_frame_v1::Error::AlreadyUsed,
                "frame já copiado",
            );
            return;
        }

        // Sem frame callback recente o host não está compondo a janela:
        // renderizar agora bloquearia o `eglSwapBuffers`. Falhe rápido.
        let oculta = self
            .presented_at
            .is_some_and(|at| at.elapsed() > std::time::Duration::from_millis(400));
        if oculta {
            warn!("screencopy: janela do deck oculta, recusando a captura");
            frame.failed();
            return;
        }

        request.buffer = Some(buffer);
        // Queremos um quadro novo; o loop converte isso em `request_redraw`.
        self.needs_redraw = true;
    }

    /// Copia o frame acabado de renderizar para os buffers pedidos.
    ///
    /// Chamado com o back buffer ainda válido (antes do `submit`), no mesmo
    /// ponto do screenshot por IPC.
    pub fn complete_screencopy(&mut self, rgba: &[u8], output_size: Size<i32, Physical>) {
        let pending = std::mem::take(&mut self.screencopy);
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default();
        let seconds = now.as_secs();

        for request in pending {
            let Some(buffer) = request.buffer else {
                // Ainda sem `copy`: mantém o pedido para o próximo quadro.
                self.screencopy.push(request);
                continue;
            };

            let copied = copy_into_shm(&buffer, rgba, output_size, request.region);
            if copied {
                // Sem y_invert: a saída já é top-down.
                request.frame.flags(zwlr_screencopy_frame_v1::Flags::empty());
                request.frame.ready(
                    (seconds >> 32) as u32,
                    seconds as u32,
                    now.subsec_nanos(),
                );
                debug!(region = ?request.region, "screencopy: frame entregue");
            } else {
                warn!("screencopy: não consegui escrever no buffer do cliente");
                request.frame.failed();
            }
        }
    }

    /// Desiste de todos os pedidos (ex.: falha na leitura do framebuffer).
    pub fn fail_screencopy(&mut self) {
        for request in std::mem::take(&mut self.screencopy) {
            if request.buffer.is_some() {
                request.frame.failed();
            }
        }
    }
}

/// Escreve a saída (RGBA top-down) no buffer shm do cliente, recortando na
/// região pedida. `false` = formato/tamanho incompatível.
fn copy_into_shm(
    buffer: &WlBuffer,
    rgba: &[u8],
    output_size: Size<i32, Physical>,
    region: Rectangle<i32, Physical>,
) -> bool {
    let region_width = region.size.w as usize;
    let region_height = region.size.h as usize;
    let output_width = output_size.w as usize;

    with_buffer_contents_mut(buffer, |ptr, len, data| {
        if data.format != ShmFormat::Xrgb8888 {
            warn!(?data.format, "screencopy: formato do cliente não suportado");
            return false;
        }
        if data.width != region.size.w || data.height != region.size.h {
            warn!(
                buffer_w = data.width,
                buffer_h = data.height,
                esperado_w = region.size.w,
                esperado_h = region.size.h,
                "screencopy: tamanho do buffer não bate com o anunciado"
            );
            return false;
        }
        if data.stride < region.size.w * 4 {
            warn!(data.stride, "screencopy: stride pequeno demais");
            return false;
        }
        let needed = data.offset as usize + data.stride as usize * region_height;
        if needed > len {
            warn!(needed, len, "screencopy: buffer menor que o pedido");
            return false;
        }

        let stride = data.stride as usize;
        for row in 0..region_height {
            let source_row = region.loc.y as usize + row;
            let source_offset =
                (source_row * output_width + region.loc.x as usize) * 4;
            let Some(source) = rgba.get(source_offset..source_offset + region_width * 4)
            else {
                return false;
            };
            // SAFETY: os limites foram conferidos acima (`needed <= len`) e
            // cada linha cabe no stride anunciado.
            let target = unsafe {
                std::slice::from_raw_parts_mut(
                    ptr.add(data.offset as usize + row * stride),
                    region_width * 4,
                )
            };
            rgba_row_to_xrgb(source, target);
        }
        true
    })
    .unwrap_or_else(|error| {
        warn!(%error, "screencopy: falha ao mapear o buffer do cliente");
        false
    })
}

/// RGBA (4 bytes/pixel) → `XRGB8888` little-endian (`B,G,R,X`), na mesma
/// ordem de pixels.
fn rgba_row_to_xrgb(source: &[u8], target: &mut [u8]) {
    for (pixel, bytes) in source.as_chunks::<4>().0.iter().zip(target.as_chunks_mut::<4>().0) {
        bytes[0] = pixel[2];
        bytes[1] = pixel[1];
        bytes[2] = pixel[0];
        bytes[3] = 0xff;
    }
}

fn clip_to_output(
    asked: Rectangle<i32, Physical>,
    output: Size<i32, Physical>,
) -> Rectangle<i32, Physical> {
    let x = asked.loc.x.clamp(0, output.w);
    let y = asked.loc.y.clamp(0, output.h);
    let width = asked.size.w.clamp(0, output.w - x);
    let height = asked.size.h.clamp(0, output.h - y);
    Rectangle::new(
        smithay::utils::Point::from((x, y)),
        Size::from((width, height)),
    )
}

// ---------------------------------------------------------------------------
// Ligações do protocolo
// ---------------------------------------------------------------------------

impl GlobalDispatch<ZwlrScreencopyManagerV1, ()> for App {
    fn bind(
        _state: &mut Self,
        _handle: &DisplayHandle,
        _client: &Client,
        resource: New<ZwlrScreencopyManagerV1>,
        _global_data: &(),
        data_init: &mut DataInit<'_, Self>,
    ) {
        data_init.init::<ZwlrScreencopyManagerV1, ()>(resource, ());
    }
}

impl Dispatch<ZwlrScreencopyManagerV1, ()> for App {
    fn request(
        state: &mut Self,
        _client: &Client,
        _resource: &ZwlrScreencopyManagerV1,
        request: <ZwlrScreencopyManagerV1 as Resource>::Request,
        _data: &(),
        _handle: &DisplayHandle,
        data_init: &mut DataInit<'_, Self>,
    ) {
        match request {
            protocol::zwlr_screencopy_manager_v1::Request::CaptureOutput {
                frame,
                // Cursor composto não é suportado (o protocolo torna opcional).
                overlay_cursor: _,
                output: _,
            } => {
                let frame = data_init.init::<ZwlrScreencopyFrameV1, ()>(frame, ());
                state.screencopy_begin(frame, None);
            }
            protocol::zwlr_screencopy_manager_v1::Request::CaptureOutputRegion {
                frame,
                overlay_cursor: _,
                output: _,
                x,
                y,
                width,
                height,
            } => {
                let frame = data_init.init::<ZwlrScreencopyFrameV1, ()>(frame, ());
                let region = Rectangle::new(
                    smithay::utils::Point::from((x, y)),
                    Size::from((width, height)),
                );
                state.screencopy_begin(frame, Some(region));
            }
            protocol::zwlr_screencopy_manager_v1::Request::Destroy => {}
        }
    }
}

impl Dispatch<ZwlrScreencopyFrameV1, ()> for App {
    fn request(
        state: &mut Self,
        _client: &Client,
        resource: &ZwlrScreencopyFrameV1,
        request: <ZwlrScreencopyFrameV1 as Resource>::Request,
        _data: &(),
        _handle: &DisplayHandle,
        _data_init: &mut DataInit<'_, Self>,
    ) {
        match request {
            protocol::zwlr_screencopy_frame_v1::Request::Copy { buffer }
            | protocol::zwlr_screencopy_frame_v1::Request::CopyWithDamage { buffer } => {
                state.screencopy_copy(resource, buffer);
            }
            protocol::zwlr_screencopy_frame_v1::Request::Destroy => {
                // Se o cliente desistiu, descarta o pedido pendente.
                state
                    .screencopy
                    .retain(|request| request.frame.id() != resource.id());
            }
        }
    }

    fn destroyed(
        state: &mut Self,
        _client: wayland_server::backend::ClientId,
        resource: &ZwlrScreencopyFrameV1,
        _data: &(),
    ) {
        state
            .screencopy
            .retain(|request| request.frame.id() != resource.id());
    }
}

#[cfg(test)]
mod tests {
    use super::{clip_to_output, rgba_row_to_xrgb};
    use smithay::utils::{Physical, Rectangle, Size};

    #[test]
    fn rgba_becomes_xrgb8888_little_endian() {
        // Vermelho puro em RGBA vira B=0,G=0,R=255,X=255 na ordem do shm.
        let source = [255u8, 0, 0, 128, 0, 255, 0, 64];
        let mut target = [0u8; 8];
        rgba_row_to_xrgb(&source, &mut target);
        assert_eq!(target, [0, 0, 255, 0xff, 0, 255, 0, 0xff]);
    }

    #[test]
    fn partial_rows_are_ignored_silently() {
        // 4 pixels de origem, 2 de destino: só os dois primeiros saem.
        let source = [1u8, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14, 15, 16];
        let mut target = [0u8; 8];
        rgba_row_to_xrgb(&source, &mut target);
        assert_eq!(target, [3, 2, 1, 0xff, 7, 6, 5, 0xff]);
    }

    #[test]
    fn region_is_clipped_to_the_output() {
        let output = Size::<i32, Physical>::from((1280, 720));
        // Pedindo fora da área útil: sobra a interseção.
        let clipped = clip_to_output(
            Rectangle::new(
                smithay::utils::Point::from((1200, 700)),
                Size::from((200, 100)),
            ),
            output,
        );
        assert_eq!(clipped.loc.x, 1200);
        assert_eq!(clipped.loc.y, 700);
        assert_eq!(clipped.size.w, 80);
        assert_eq!(clipped.size.h, 20);

        // Totalmente fora: área zero (o chamador responde `failed`).
        let outside = clip_to_output(
            Rectangle::new(
                smithay::utils::Point::from((2000, 2000)),
                Size::from((10, 10)),
            ),
            output,
        );
        assert_eq!(outside.size.w, 0);
        assert_eq!(outside.size.h, 0);
    }
}
