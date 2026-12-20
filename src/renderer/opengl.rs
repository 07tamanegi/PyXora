//! OpenGL 3.3 Core backend (glow). Sprites are drawn with instanced rendering:
//! one static unit quad plus one 64-byte instance record per sprite.

use std::collections::HashMap;
use std::sync::Arc;

use glam::Mat4;
use glow::HasContext;

use super::{GraphicsBackend, Instance};
use crate::assets::{Filter, TextureAsset};

const VERT: &str = r#"#version 330 core
layout(location = 0) in vec2 a_corner;   // unit quad corner, 0..1
layout(location = 1) in vec4 i_xform;    // x, y, w, h
layout(location = 2) in vec4 i_rot;      // origin.xy, sin, cos
layout(location = 3) in vec4 i_uv;       // u0, v0, u1, v1
layout(location = 4) in vec4 i_color;
uniform mat4 u_view_proj;
out vec2 v_uv;
out vec4 v_color;
void main() {
    vec2 local = (a_corner - i_rot.xy) * i_xform.zw;
    vec2 rotated = vec2(local.x * i_rot.w - local.y * i_rot.z,
                        local.x * i_rot.z + local.y * i_rot.w);
    gl_Position = u_view_proj * vec4(i_xform.xy + rotated, 0.0, 1.0);
    v_uv = mix(i_uv.xy, i_uv.zw, a_corner);
    v_color = i_color;
}
"#;

const FRAG: &str = r#"#version 330 core
in vec2 v_uv;
in vec4 v_color;
uniform sampler2D u_tex;
out vec4 frag;
void main() {
    frag = texture(u_tex, v_uv) * v_color;
}
"#;

pub struct OpenGlBackend {
    gl: Arc<glow::Context>,
    program: glow::Program,
    vao: glow::VertexArray,
    quad_vbo: glow::Buffer,
    quad_ebo: glow::Buffer,
    instance_vbo: glow::Buffer,
    /// Capacity of `instance_vbo` in instances; grown on demand.
    instance_capacity: usize,
    u_view_proj: Option<glow::UniformLocation>,
    textures: HashMap<u64, glow::Texture>,
}

const INSTANCE_STRIDE: i32 = std::mem::size_of::<Instance>() as i32;
const INITIAL_CAPACITY: usize = 16_384;

impl OpenGlBackend {
    /// Must be called with a current GL context.
    pub fn new(gl: Arc<glow::Context>) -> Result<Self, String> {
        unsafe {
            let program = compile_program(&gl)?;
            let vao = gl.create_vertex_array()?;
            let quad_vbo = gl.create_buffer()?;
            let quad_ebo = gl.create_buffer()?;
            let instance_vbo = gl.create_buffer()?;

            gl.bind_vertex_array(Some(vao));

            // Static unit quad.
            let corners: [f32; 8] = [0.0, 0.0, 1.0, 0.0, 1.0, 1.0, 0.0, 1.0];
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(quad_vbo));
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, as_bytes(&corners), glow::STATIC_DRAW);
            gl.enable_vertex_attrib_array(0);
            gl.vertex_attrib_pointer_f32(0, 2, glow::FLOAT, false, 8, 0);

            let indices: [u32; 6] = [0, 1, 2, 0, 2, 3];
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(quad_ebo));
            gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, as_bytes(&indices), glow::STATIC_DRAW);

            // Per-instance data, advanced once per instance (divisor 1).
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(instance_vbo));
            gl.buffer_data_size(glow::ARRAY_BUFFER, INITIAL_CAPACITY as i32 * INSTANCE_STRIDE, glow::DYNAMIC_DRAW);
            for loc in 1..=4u32 {
                gl.enable_vertex_attrib_array(loc);
                gl.vertex_attrib_pointer_f32(loc, 4, glow::FLOAT, false, INSTANCE_STRIDE, (loc as i32 - 1) * 16);
                gl.vertex_attrib_divisor(loc, 1);
            }
            gl.bind_vertex_array(None);

            let u_view_proj = gl.get_uniform_location(program, "u_view_proj");
            gl.use_program(Some(program));
            gl.uniform_1_i32(gl.get_uniform_location(program, "u_tex").as_ref(), 0);

            gl.enable(glow::BLEND);
            gl.blend_func_separate(glow::SRC_ALPHA, glow::ONE_MINUS_SRC_ALPHA, glow::ONE, glow::ONE_MINUS_SRC_ALPHA);

            Ok(Self {
                gl, program, vao, quad_vbo, quad_ebo, instance_vbo,
                instance_capacity: INITIAL_CAPACITY, u_view_proj, textures: HashMap::new(),
            })
        }
    }
}

fn as_bytes<T>(v: &[T]) -> &[u8] {
    // SAFETY: only used with plain `f32`/`u32` arrays, which have no padding.
    unsafe { std::slice::from_raw_parts(v.as_ptr() as *const u8, std::mem::size_of_val(v)) }
}

unsafe fn compile_program(gl: &glow::Context) -> Result<glow::Program, String> {
    let program = gl.create_program()?;
    let mut shaders = Vec::new();
    for (kind, name, src) in [(glow::VERTEX_SHADER, "vertex", VERT), (glow::FRAGMENT_SHADER, "fragment", FRAG)] {
        let s = gl.create_shader(kind)?;
        gl.shader_source(s, src);
        gl.compile_shader(s);
        if !gl.get_shader_compile_status(s) {
            return Err(format!("{name} shader compile error: {}", gl.get_shader_info_log(s)));
        }
        gl.attach_shader(program, s);
        shaders.push(s);
    }
    gl.link_program(program);
    if !gl.get_program_link_status(program) {
        return Err(format!("shader link error: {}", gl.get_program_info_log(program)));
    }
    for s in shaders {
        gl.detach_shader(program, s);
        gl.delete_shader(s);
    }
    Ok(program)
}

impl GraphicsBackend for OpenGlBackend {
    fn begin_frame(&mut self, viewport: (u32, u32), c: [f32; 4], view_proj: Mat4) {
        unsafe {
            let gl = &self.gl;
            gl.viewport(0, 0, viewport.0 as i32, viewport.1 as i32);
            gl.clear_color(c[0], c[1], c[2], c[3]);
            gl.clear(glow::COLOR_BUFFER_BIT);
            gl.use_program(Some(self.program));
            gl.uniform_matrix_4_f32_slice(self.u_view_proj.as_ref(), false, &view_proj.to_cols_array());
        }
    }

    fn set_view_proj(&mut self, view_proj: Mat4) {
        unsafe {
            self.gl.uniform_matrix_4_f32_slice(self.u_view_proj.as_ref(), false, &view_proj.to_cols_array());
        }
    }

    fn has_texture(&self, id: u64) -> bool {
        self.textures.contains_key(&id)
    }

    fn create_texture(&mut self, a: &TextureAsset) -> Result<(), String> {
        unsafe {
            let gl = &self.gl;
            let tex = gl.create_texture()?;
            gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            let filter = match a.filter {
                Filter::Linear => glow::LINEAR,
                Filter::Nearest => glow::NEAREST,
            } as i32;
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MIN_FILTER, filter);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_MAG_FILTER, filter);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_S, glow::CLAMP_TO_EDGE as i32);
            gl.tex_parameter_i32(glow::TEXTURE_2D, glow::TEXTURE_WRAP_T, glow::CLAMP_TO_EDGE as i32);
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            gl.tex_image_2d(
                glow::TEXTURE_2D, 0, glow::RGBA8 as i32, a.width as i32, a.height as i32, 0,
                glow::RGBA, glow::UNSIGNED_BYTE, Some(&a.rgba),
            );
            self.textures.insert(a.id, tex);
        }
        Ok(())
    }

    fn delete_texture(&mut self, id: u64) {
        if let Some(t) = self.textures.remove(&id) {
            unsafe { self.gl.delete_texture(t) };
        }
    }

    fn upload_instances(&mut self, instances: &[Instance]) {
        if instances.is_empty() {
            return;
        }
        unsafe {
            let gl = &self.gl;
            gl.bind_vertex_array(Some(self.vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.instance_vbo));
            if instances.len() > self.instance_capacity {
                // Grow geometrically; also orphans the old storage.
                self.instance_capacity = instances.len().next_power_of_two();
                gl.buffer_data_size(
                    glow::ARRAY_BUFFER,
                    (self.instance_capacity * std::mem::size_of::<Instance>()) as i32,
                    glow::DYNAMIC_DRAW,
                );
            }
            gl.buffer_sub_data_u8_slice(glow::ARRAY_BUFFER, 0, as_bytes(instances));
        }
    }

    fn draw_instances(&mut self, texture_id: u64, first: usize, count: usize) {
        let Some(&tex) = self.textures.get(&texture_id) else { return };
        if count == 0 {
            return;
        }
        unsafe {
            let gl = &self.gl;
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(tex));
            gl.bind_vertex_array(Some(self.vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.instance_vbo));
            // GL 3.3 has no base-instance draw: point the instance attributes at this batch instead.
            let base = first as i32 * INSTANCE_STRIDE;
            for loc in 1..=4u32 {
                gl.vertex_attrib_pointer_f32(loc, 4, glow::FLOAT, false, INSTANCE_STRIDE, base + (loc as i32 - 1) * 16);
            }
            gl.draw_elements_instanced(glow::TRIANGLES, 6, glow::UNSIGNED_INT, 0, count as i32);
        }
    }
}

impl Drop for OpenGlBackend {
    fn drop(&mut self) {
        unsafe {
            for (_, t) in self.textures.drain() {
                self.gl.delete_texture(t);
            }
            self.gl.delete_program(self.program);
            self.gl.delete_vertex_array(self.vao);
            self.gl.delete_buffer(self.quad_vbo);
            self.gl.delete_buffer(self.quad_ebo);
            self.gl.delete_buffer(self.instance_vbo);
        }
    }
}
