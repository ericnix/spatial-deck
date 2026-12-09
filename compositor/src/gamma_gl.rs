//! Passe de gamma na GPU: aplica a rampa no frame já composto.
//!
//! A alternativa (ler o framebuffer para a CPU, corrigir e subir de volta)
//! custava ~78% de CPU com o night light ligado. Aqui a cópia e a correção
//! acontecem inteiramente no GL: o back buffer é copiado para uma textura
//! (`glCopyTexSubImage2D`) e um quad de tela cheia o reescreve passando cada
//! canal pela LUT em `u_lut` — um passe barato, sem readback.

use smithay::reexports::glow::{self, HasContext};

const VERTEX_SHADER: &str = r#"
attribute vec2 a_pos;
attribute vec2 a_uv;
varying vec2 v_uv;
void main() {
    v_uv = a_uv;
    gl_Position = vec4(a_pos, 0.0, 1.0);
}
"#;

const FRAGMENT_SHADER: &str = r#"
precision mediump float;
uniform sampler2D u_src;
uniform sampler2D u_lut;
varying vec2 v_uv;
void main() {
    vec4 color = texture2D(u_src, v_uv);
    vec3 corrected = vec3(
        texture2D(u_lut, vec2(color.r, 0.5)).r,
        texture2D(u_lut, vec2(color.g, 0.5)).g,
        texture2D(u_lut, vec2(color.b, 0.5)).b
    );
    gl_FragColor = vec4(corrected, color.a);
}
"#;

/// Recursos do passe: programa, quad e as duas texturas.
pub struct GammaPass {
    /// Contexto glow carregado uma vez: as chamadas valem enquanto o EGL
    /// context estiver corrente (o `with_context` do Smithay desvincula a
    /// surface, por isso não é chamado a cada frame).
    gl: std::sync::Arc<glow::Context>,
    program: glow::Program,
    vao: glow::VertexArray,
    source: glow::Texture,
    lut: glow::Texture,
    width: i32,
    height: i32,
}

impl GammaPass {
    /// Cria os recursos com o contexto GL corrente.
    pub fn new(gl: &std::sync::Arc<glow::Context>, width: i32, height: i32) -> Result<Self, String> {
        unsafe {
            let program = create_program(gl, VERTEX_SHADER, FRAGMENT_SHADER)?;

            // Triângulo único cobrindo a tela (evita costura entre dois).
            let vertices: [f32; 12] = [
                -1.0, -1.0, 0.0, 0.0, // inferior esquerdo
                3.0, -1.0, 2.0, 0.0, // inferior direito (fora)
                -1.0, 3.0, 0.0, 2.0, // superior esquerdo (fora)
            ];
            let bytes = std::slice::from_raw_parts(
                vertices.as_ptr().cast::<u8>(),
                std::mem::size_of_val(&vertices),
            );
            let vao = gl
                .create_vertex_array()
                .map_err(|error| format!("create_vertex_array: {error}"))?;
            let vbo = gl
                .create_buffer()
                .map_err(|error| format!("create_buffer: {error}"))?;
            gl.bind_vertex_array(Some(vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, bytes, glow::STATIC_DRAW);
            let stride = 4 * std::mem::size_of::<f32>() as i32;
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, stride, 0);
            gl.enable_vertex_attrib_array(1);
            gl.vertex_attrib_pointer_f32(1, 2, glow::FLOAT, false, stride, 8);
            gl.bind_vertex_array(None);

            let source = create_texture(gl, width, height)?;
            let lut = create_texture(gl, 256, 1)?;
            gl.bind_texture(glow::TEXTURE_2D, Some(lut));
            gl.tex_parameter_i32(
                glow::TEXTURE_2D,
                glow::TEXTURE_MIN_FILTER,
                glow::NEAREST as i32,
            );
            gl.tex_parameter_i32(
                glow::TEXTURE_2D,
                glow::TEXTURE_MAG_FILTER,
                glow::NEAREST as i32,
            );
            gl.bind_texture(glow::TEXTURE_2D, None);

            Ok(Self {
                gl: std::sync::Arc::clone(gl),
                program,
                vao,
                source,
                lut,
                width,
                height,
            })
        }
    }

    /// Copia o back buffer para a textura e o reescreve com a rampa aplicada.
    ///
    /// Deve rodar depois do `frame.finish()` e antes do `submit`. `width` e
    /// `height` são o tamanho **atual** do back buffer: a janela do deck pode
    /// ser redimensionada e o passe precisa acompanhar (a cópia realoca a
    /// textura e o viewport muda junto). Com o tamanho congelado na criação,
    /// o efeito saía só numa parte da tela.
    pub fn apply(&mut self, ramp: &[u16], width: i32, height: i32) -> Result<(), String> {
        let gl = &self.gl;
        let size = crate::gamma::GAMMA_SIZE as usize;
        if ramp.len() != size * 3 {
            return Err(format!("rampa com {} entradas, esperado {}", ramp.len(), size * 3));
        }
        self.width = width;
        self.height = height;
        unsafe {
            //1) frame atual -> textura de origem (cópia só de GPU). A cópia
            // lê do *read* framebuffer: aponta para o back buffer, que é onde
            // o Smithay acabou de desenhar.
            gl.bind_framebuffer(glow::READ_FRAMEBUFFER, None);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.source));
            gl.copy_tex_image_2d(
                glow::TEXTURE_2D,
                0,
                glow::RGBA,
                0,
                0,
                self.width,
                self.height,
                0,
            );

            // 2) rampa -> textura de 256x1 (R, G e B canais).
            let mut pixels = vec![0u8; size * 4];
            for index in 0..size {
                pixels[index * 4] = (ramp[index] >> 8) as u8;
                pixels[index * 4 + 1] = (ramp[size + index] >> 8) as u8;
                pixels[index * 4 + 2] = (ramp[2 * size + index] >> 8) as u8;
                pixels[index * 4 + 3] = 0xff;
            }
            gl.bind_texture(glow::TEXTURE_2D, Some(self.lut));
            gl.tex_sub_image_2d(
                glow::TEXTURE_2D,
                0,
                0,
                0,
                size as i32,
                1,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(&pixels)),
            );

            // 3) quad de tela cheia: origem -> back buffer, corrigido.
            // O Smithay reajusta o viewport em todo `render()` (e o frame
            // vazio que vem logo depois religa o contexto), então aqui só
            // precisamos cobrir o back buffer inteiro.
            gl.viewport(0, 0, self.width, self.height);

            gl.disable(glow::BLEND);
            gl.disable(glow::DEPTH_TEST);
            gl.disable(glow::SCISSOR_TEST);
            gl.use_program(Some(self.program));
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.source));
            gl.uniform_1_i32(
                gl.get_uniform_location(self.program, "u_src").as_ref(),
                0,
            );
            gl.active_texture(glow::TEXTURE1);
            gl.bind_texture(glow::TEXTURE_2D, Some(self.lut));
            gl.uniform_1_i32(
                gl.get_uniform_location(self.program, "u_lut").as_ref(),
                1,
            );
            gl.bind_vertex_array(Some(self.vao));
            gl.draw_arrays(glow::TRIANGLES, 0, 3);

            // 4) estado de volta ao que o Smithay espera.
            gl.bind_vertex_array(None);
            gl.use_program(None);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, None);

        }
        Ok(())
    }
}

fn create_texture(gl: &glow::Context, width: i32, height: i32) -> Result<glow::Texture, String> {
    unsafe {
        let texture = gl
            .create_texture()
            .map_err(|error| format!("create_texture: {error}"))?;
        gl.bind_texture(glow::TEXTURE_2D, Some(texture));
        gl.tex_image_2d(
            glow::TEXTURE_2D,
            0,
            glow::RGBA as i32,
            width,
            height,
            0,
            glow::RGBA,
            glow::UNSIGNED_BYTE,
            glow::PixelUnpackData::Slice(None),
        );
        gl.tex_parameter_i32(
            glow::TEXTURE_2D,
            glow::TEXTURE_MIN_FILTER,
            glow::LINEAR as i32,
        );
        gl.tex_parameter_i32(
            glow::TEXTURE_2D,
            glow::TEXTURE_MAG_FILTER,
            glow::LINEAR as i32,
        );
        gl.tex_parameter_i32(
            glow::TEXTURE_2D,
            glow::TEXTURE_WRAP_S,
            glow::CLAMP_TO_EDGE as i32,
        );
        gl.tex_parameter_i32(
            glow::TEXTURE_2D,
            glow::TEXTURE_WRAP_T,
            glow::CLAMP_TO_EDGE as i32,
        );
        gl.bind_texture(glow::TEXTURE_2D, None);
        Ok(texture)
    }
}

fn create_program(
    gl: &glow::Context,
    vertex: &str,
    fragment: &str,
) -> Result<glow::Program, String> {
    unsafe {
        let compile = |kind: u32, source: &str| -> Result<glow::Shader, String> {
            let shader = gl
                .create_shader(kind)
                .map_err(|error| format!("create_shader: {error}"))?;
            gl.shader_source(shader, source);
            gl.compile_shader(shader);
            if !gl.get_shader_compile_status(shader) {
                let log = gl.get_shader_info_log(shader);
                gl.delete_shader(shader);
                return Err(log);
            }
            Ok(shader)
        };
        let vertex_shader = compile(glow::VERTEX_SHADER, vertex)?;
        let fragment_shader = compile(glow::FRAGMENT_SHADER, fragment)?;
        let program = gl
            .create_program()
            .map_err(|error| format!("create_program: {error}"))?;
        gl.attach_shader(program, vertex_shader);
        gl.attach_shader(program, fragment_shader);
        gl.link_program(program);
        if !gl.get_program_link_status(program) {
            let log = gl.get_program_info_log(program);
            gl.delete_program(program);
            return Err(log);
        }
        gl.detach_shader(program, vertex_shader);
        gl.detach_shader(program, fragment_shader);
        gl.delete_shader(vertex_shader);
        gl.delete_shader(fragment_shader);
        Ok(program)
    }
}
