//! Synchronous calls from the pinned cube in one disposable native process.
//! The CLI compares the entire page with the fixture before loading any script.
use glow::{self as gl, HasContext};
use serde_json::{Value as V, json};
use std::{cell::RefCell, collections::HashMap, num::NonZeroU32};

#[cfg(not(any(feature = "angle", feature = "system")))]
compile_error!("Choose the angle or system backend");
#[cfg(all(feature = "angle", feature = "system"))]
compile_error!("Build one backend at a time");
#[cfg(feature = "angle")]
#[path = "angle.rs"]
mod driver;
#[cfg(feature = "system")]
#[path = "system.rs"]
mod driver;
use driver::{mapped, original, translate};

#[derive(Default)]
struct Cube {
    context: Option<driver::Context>,
    types: HashMap<u32, u32>,
    calls: u32,
}
type Reply = Result<(V, Option<Vec<u8>>), String>;
thread_local! { static CUBE: RefCell<Cube> = RefCell::default(); }

/// Dispatch on the Boa thread. Only the draw returns a canvas bitmap.
pub fn command(request: &V, width: u32, height: u32) -> Reply {
    if (width, height) != (600, 400) {
        return Err("Expected a 600 by 400 canvas".into());
    }
    let op = request["method"].as_str().ok_or("Missing GL method")?;
    let args = request["args"].as_array().ok_or("Missing GL arguments")?;
    CUBE.with(|slot| {
        let mut cube = slot.try_borrow_mut().map_err(|_| "Reentrant GL call")?;
        if cube.calls >= 256 {
            return Err("Exceeded the cube call budget".into());
        }
        cube.calls += 1;
        if cube.context.is_none() {
            cube.context = Some(driver::open()?);
        }
        let Cube { context, types, .. } = &mut *cube;
        let gl = &context.as_ref().ok_or("No context")?.gl;
        dispatch(gl, types, op, args).map_err(|reason| format!("gl.{op}: {reason}"))
    })
}

fn dispatch(g: &gl::Context, types: &mut HashMap<u32, u32>, m: &str, a: &[V]) -> Reply {
    let arg = |i: usize| a.get(i).ok_or("Missing argument");
    let uint = |i| arg(i)?.as_u64().and_then(|n| u32::try_from(n).ok()).ok_or("Expected unsigned integer");
    let int = |i| arg(i)?.as_i64().and_then(|n| i32::try_from(n).ok()).ok_or("Expected integer");
    let f = |i| arg(i)?.as_f64().map(|n| n as f32).ok_or("Expected number");
    let b = |i| arg(i)?.as_bool().ok_or("Expected boolean");
    let st = |i| arg(i)?.as_str().ok_or("Expected string");
    let id = |i| Ok::<_, &str>(NonZeroU32::new(uint(i)?));
    let shader = |i| id(i)?.map(gl::NativeShader).ok_or("Missing shader");
    let prog = || id(0)?.map(gl::NativeProgram).ok_or("Missing program");
    let loc = || uint(0).map(gl::NativeUniformLocation);
    let mut out = V::Null;
    let mut frame = None;
    // SAFETY: The trial owns the current context. Queries have fixed result widths.
    // Only buffer offsets reach vertex or index pointers. Texture data, matrix slices
    // and readback have exact sizes. No operation can bind a pixel pack/unpack buffer
    // or change pixel storage.
    unsafe {
        match m {
            "getShaderPrecisionFormat" => {
                if let Some(q) = g.get_shader_precision_format(uint(0)?, uint(1)?) {
                    out = json!({"precision":q.precision,"rangeMin":q.range_min,"rangeMax":q.range_max})
                }
            }
            "getParameter" => {
                out = match uint(0)? {
                    gl::VERSION | gl::SHADING_LANGUAGE_VERSION | gl::VENDOR | gl::RENDERER => {
                        json!(g.get_parameter_string(uint(0)?))
                    }
                    gl::VIEWPORT | gl::SCISSOR_BOX => {
                        let mut v = [0; 4];
                        g.get_parameter_i32_slice(uint(0)?, &mut v);
                        json!(v)
                    }
                    gl::MAX_TEXTURE_IMAGE_UNITS
                    | gl::MAX_VERTEX_TEXTURE_IMAGE_UNITS
                    | gl::MAX_TEXTURE_SIZE
                    | gl::MAX_CUBE_MAP_TEXTURE_SIZE
                    | gl::MAX_VERTEX_ATTRIBS
                    | gl::MAX_VERTEX_UNIFORM_VECTORS
                    | gl::MAX_VARYING_VECTORS
                    | gl::MAX_FRAGMENT_UNIFORM_VECTORS
                    | gl::MAX_SAMPLES
                    | gl::SAMPLES
                    | gl::MAX_COMBINED_TEXTURE_IMAGE_UNITS
                    | gl::STENCIL_BITS
                    | gl::MAX_UNIFORM_BUFFER_BINDINGS => json!(g.get_parameter_i32(uint(0)?)),
                    _ => return Err(format!("unknown query {a:?}")),
                }
            }
            "createShader" => {
                let id = g.create_shader(uint(0)?)?.0.get();
                types.insert(id, uint(0)?);
                out = json!(id)
            }
            "shaderSource" => g.shader_source(shader(0)?, &translate(*types.get(&uint(0)?).ok_or("unknown shader")?, st(1)?)?),
            "compileShader" => {
                g.compile_shader(shader(0)?);
                if !g.get_shader_compile_status(shader(0)?) {
                    return Err(g.get_shader_info_log(shader(0)?));
                }
            }
            "getShaderInfoLog" => out = json!(g.get_shader_info_log(shader(0)?)),
            "deleteShader" => g.delete_shader(shader(0)?),
            "createProgram" => out = json!(g.create_program()?.0.get()),
            "attachShader" => g.attach_shader(prog()?, shader(1)?),
            "bindAttribLocation" => g.bind_attrib_location(prog()?, uint(1)?, &mapped(st(2)?)),
            "linkProgram" => {
                g.link_program(prog()?);
                if !g.get_program_link_status(prog()?) {
                    return Err(g.get_program_info_log(prog()?));
                }
            }
            "useProgram" => g.use_program(id(0)?.map(gl::NativeProgram)),
            "getProgramParameter" => {
                out = match uint(1)? {
                    gl::LINK_STATUS => json!(g.get_program_link_status(prog()?)),
                    gl::ACTIVE_UNIFORMS => json!(g.get_active_uniforms(prog()?)),
                    gl::ACTIVE_ATTRIBUTES => json!(g.get_active_attributes(prog()?)),
                    _ => return Err(format!("unknown program query {a:?}")),
                }
            }
            "getProgramInfoLog" => out = json!(g.get_program_info_log(prog()?)),
            "getActiveUniform" => {
                if let Some(v) = g.get_active_uniform(prog()?, uint(1)?) {
                    out = json!({"name":original(&v.name),"size":v.size,"type":v.utype})
                }
            }
            "getActiveAttrib" => {
                if let Some(v) = g.get_active_attribute(prog()?, uint(1)?) {
                    out = json!({"name":original(&v.name),"size":v.size,"type":v.atype})
                }
            }
            "getUniformLocation" => out = json!(g.get_uniform_location(prog()?, &mapped(st(1)?)).map(|l| l.0)),
            "getAttribLocation" => out = json!(g.get_attrib_location(prog()?, &mapped(st(1)?)).map_or(-1, |i| i as i32)),
            "uniformMatrix4fv" => {
                g.uniform_matrix_4_f32_slice(Some(&loc()?), b(1)?, &serde_json::from_value::<[f32; 16]>(arg(2)?.clone()).map_err(|e| e.to_string())?)
            }
            "uniformMatrix3fv" => {
                g.uniform_matrix_3_f32_slice(Some(&loc()?), b(1)?, &serde_json::from_value::<[f32; 9]>(arg(2)?.clone()).map_err(|e| e.to_string())?)
            }
            "uniform1f" => g.uniform_1_f32(Some(&loc()?), f(1)?),
            "createBuffer" => out = json!(g.create_buffer()?.0.get()),
            "bindBuffer" => {
                if !matches!(uint(0)?, gl::ARRAY_BUFFER | gl::ELEMENT_ARRAY_BUFFER) {
                    return Err("Only geometry buffers are allowed".into());
                }
                g.bind_buffer(uint(0)?, id(1)?.map(gl::NativeBuffer));
            }
            "bufferData" => {
                let data: Vec<u8> = serde_json::from_value(arg(1)?.clone()).map_err(|e| e.to_string())?;
                match uint(0)? {
                    gl::ARRAY_BUFFER if matches!(data.len(), 192 | 288) => {}
                    gl::ELEMENT_ARRAY_BUFFER if data.len() == 72 && data.as_chunks::<2>().0.iter().all(|v| u16::from_ne_bytes(*v) < 24) => {}
                    _ => return Err("Expected the cube's vertex or index buffer".into()),
                }
                g.buffer_data_u8_slice(uint(0)?, &data, uint(2)?);
            }
            "enableVertexAttribArray" => g.enable_vertex_attrib_array(uint(0)?),
            "vertexAttribPointer" => {
                if g.get_parameter_i32(gl::ARRAY_BUFFER_BINDING) == 0
                    || g.get_buffer_parameter_i32(gl::ARRAY_BUFFER, gl::BUFFER_SIZE) != 288
                    || (int(1)?, uint(2)?, b(3)?, int(4)?, int(5)?) != (3, gl::FLOAT, false, 12, 0)
                {
                    return Err("Expected a bound 24-vertex attribute".into());
                }
                g.vertex_attrib_pointer_f32(uint(0)?, 3, gl::FLOAT, false, 12, 0);
            }
            "createVertexArray" => out = json!(g.create_vertex_array()?.0.get()),
            "bindVertexArray" => g.bind_vertex_array(id(0)?.map(gl::NativeVertexArray)),
            "createFramebuffer" => out = json!(g.create_framebuffer()?.0.get()),
            "getContextAttributes" => {
                out = json!({"alpha":true,"depth":true,"stencil":false,"antialias":false,"premultipliedAlpha":true,"preserveDrawingBuffer":true})
            }
            "createTexture" => out = json!(g.create_texture()?.0.get()),
            "bindTexture" => g.bind_texture(uint(0)?, id(1)?.map(gl::NativeTexture)),
            "texParameteri" => g.tex_parameter_i32(uint(0)?, uint(1)?, int(2)?),
            "texImage2D" | "texImage3D" => {
                let d = m == "texImage3D";
                let z = usize::from(d);
                let pixels = serde_json::from_value::<[u8; 4]>(arg(8 + z)?.clone()).map_err(|e| e.to_string())?;
                if uint(3)? != 1 || uint(4)? != 1 || (d && uint(5)? != 1) || uint(6 + z)? != gl::RGBA || uint(7 + z)? != gl::UNSIGNED_BYTE {
                    return Err("expected RGBA8 placeholder".into());
                }
                let raw = gl::PixelUnpackData::Slice(Some(&pixels));
                if d {
                    g.tex_image_3d(uint(0)?, int(1)?, int(2)?, 1, 1, 1, 0, gl::RGBA, gl::UNSIGNED_BYTE, raw)
                } else {
                    g.tex_image_2d(uint(0)?, int(1)?, int(2)?, 1, 1, 0, gl::RGBA, gl::UNSIGNED_BYTE, raw)
                }
            }
            "clearColor" => g.clear_color(f(0)?, f(1)?, f(2)?, f(3)?),
            "clearDepth" => driver::clear_depth(g, f(0)?),
            "clearStencil" => g.clear_stencil(int(0)?),
            "clear" => g.clear(uint(0)?),
            "enable" => g.enable(uint(0)?),
            "disable" => g.disable(uint(0)?),
            "frontFace" => g.front_face(uint(0)?),
            "depthFunc" => g.depth_func(uint(0)?),
            "cullFace" => g.cull_face(uint(0)?),
            "depthMask" => g.depth_mask(b(0)?),
            "colorMask" => g.color_mask(b(0)?, b(1)?, b(2)?, b(3)?),
            "stencilMask" => g.stencil_mask(uint(0)?),
            "drawElements" => {
                if g.get_parameter_i32(gl::ELEMENT_ARRAY_BUFFER_BINDING) == 0
                    || g.get_buffer_parameter_i32(gl::ELEMENT_ARRAY_BUFFER, gl::BUFFER_SIZE) != 72
                    || uint(0)? != gl::TRIANGLES
                    || int(1)? != 36
                    || uint(2)? != gl::UNSIGNED_SHORT
                    || int(3)? != 0
                {
                    return Err("expected 36 cube indices".into());
                }
                g.draw_elements(uint(0)?, int(1)?, uint(2)?, int(3)?);
                let mut buf = vec![0u8; 600 * 400 * 4];
                g.read_pixels(0, 0, 600, 400, gl::RGBA, gl::UNSIGNED_BYTE, gl::PixelPackData::Slice(Some(&mut buf)));
                frame = Some(buf.as_chunks::<{ 600 * 4 }>().0.iter().rev().flatten().copied().collect());
            }
            _ => return Err(format!("unsupported {m}")),
        }
        let code = g.get_error();
        if code != gl::NO_ERROR {
            return Err(format!("GL {m} returned 0x{code:x}"));
        }
    }
    Ok((out, frame))
}
