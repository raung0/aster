//! WebGL implementation of the cached focus glow paint callback.

use super::*;
use eframe::{egui_glow, glow as gl, glow::HasContext as _};

const ID: &str = "webgl-glow";

#[derive(Clone, Copy)]
struct Renderer {
    program: gl::Program,
    buffer: gl::Buffer,
    vao: Option<gl::VertexArray>,
}

pub(crate) fn init(cc: &eframe::CreationContext<'_>) {
    if let Some(gl) = &cc.gl {
        match unsafe { Renderer::new(gl) } {
            Ok(renderer) => cc
                .egui_ctx
                .data_mut(|data| data.insert_temp(Id::new(ID), renderer)),
            Err(error) => eprintln!("Could not initialize focus glow: {error}"),
        }
    }
}

impl Renderer {
    // Keep shader compilation and attribute binding together so a partial
    // initialization can be cleaned up before the renderer enters egui state.
    unsafe fn new(gl: &gl::Context) -> Result<Self, String> {
        let version = egui_glow::ShaderVersion::get(gl);
        let modern = version.is_new_shader_interface();
        let program = gl.create_program()?;
        let source = include_str!("glow.glsl");
        let result = (|| {
            for (stage, defines) in [
                (gl::VERTEX_SHADER, "#define VERTEX\n"),
                (gl::FRAGMENT_SHADER, ""),
            ] {
                let shader = gl.create_shader(stage)?;
                gl.shader_source(
                    shader,
                    &format!(
                        "{}{defines}{}{source}",
                        version.version_declaration(),
                        if modern { "#define MODERN\n" } else { "" }
                    ),
                );
                gl.compile_shader(shader);
                if !gl.get_shader_compile_status(shader) {
                    let error = gl.get_shader_info_log(shader);
                    gl.delete_shader(shader);
                    return Err(error);
                }
                gl.attach_shader(program, shader);
                gl.delete_shader(shader);
            }
            // These locations must match the packed vertex order in `Glow::push_quad`.
            for (index, attr) in [
                "position",
                "uv",
                "bounds",
                "filter_step",
                "compositing",
                "neighbor_offsets",
                "left_bounds",
                "right_bounds",
            ]
            .iter()
            .enumerate()
            {
                gl.bind_attrib_location(program, index as u32, attr);
            }
            gl.link_program(program);
            if !gl.get_program_link_status(program) {
                return Err(gl.get_program_info_log(program));
            }
            let buffer = gl.create_buffer()?;
            let vao = if modern
                || gl
                    .supported_extensions()
                    .contains("OES_vertex_array_object")
            {
                match gl.create_vertex_array() {
                    Ok(vao) => Some(vao),
                    Err(error) => {
                        gl.delete_buffer(buffer);
                        return Err(error);
                    }
                }
            } else {
                None
            };
            Ok(Self {
                program,
                buffer,
                vao,
            })
        })();
        if result.is_err() {
            gl.delete_program(program);
        }
        result
    }
}

pub(super) fn callback(
    p: &Painter,
    rect: Rect,
    glow: Arc<Glow>,
    opacity: f32,
) -> Option<PaintCallback> {
    let renderer = p
        .ctx()
        .data(|data| data.get_temp::<Renderer>(Id::new(ID)))?;
    let atlas = (glow.texture == TextureId::default())
        .then(|| p.ctx().fonts(|fonts| fonts.texture_atlas()));

    Some(PaintCallback {
        rect,
        callback: Arc::new(egui_glow::CallbackFn::new(move |info, painter| {
            let Some(texture) = painter.texture(glow.texture) else {
                return;
            };
            let vertices = glow.vertices(&info, opacity);
            if vertices.is_empty() {
                return;
            }
            let size = atlas.as_ref().map_or_else(
                || glow.rows[0][0].uv.size(),
                |atlas| {
                    let [width, height] = atlas.lock().size();
                    vec2(width as f32, height as f32)
                },
            );
            let gl = painter.gl();
            unsafe {
                gl.use_program(Some(renderer.program));
                gl.active_texture(gl::TEXTURE0);
                gl.bind_texture(gl::TEXTURE_2D, Some(texture));
                gl.uniform_1_i32(
                    gl.get_uniform_location(renderer.program, "mask").as_ref(),
                    0,
                );
                gl.uniform_2_f32(
                    gl.get_uniform_location(renderer.program, "mask_size")
                        .as_ref(),
                    size.x,
                    size.y,
                );
                if let Some(vao) = renderer.vao {
                    gl.bind_vertex_array(Some(vao));
                }
                gl.bind_buffer(gl::ARRAY_BUFFER, Some(renderer.buffer));
                gl.buffer_data_u8_slice(gl::ARRAY_BUFFER, vertex_bytes(&vertices), gl::STREAM_DRAW);
                for (index, (size, offset)) in [
                    (2, 0),
                    (3, 2),
                    (4, 5),
                    (4, 9),
                    (4, 13),
                    (4, 17),
                    (4, 21),
                    (4, 25),
                ]
                .into_iter()
                .enumerate()
                {
                    gl.enable_vertex_attrib_array(index as u32);
                    gl.vertex_attrib_pointer_f32(
                        index as u32,
                        size,
                        gl::FLOAT,
                        false,
                        Glow::STRIDE as i32,
                        offset * 4,
                    );
                }
                gl.draw_arrays(
                    gl::TRIANGLES,
                    0,
                    (vertices.len() / Glow::VERTEX_FLOATS) as i32,
                );
                if renderer.vao.is_none() {
                    for index in 0..8 {
                        gl.disable_vertex_attrib_array(index);
                    }
                }
                // egui restores its program, viewport, VAO, and blend state after the callback.
            }
        })),
    })
}
