//! macOS offscreen OpenGL 4.1 for the single WebGL2 cube fixture.
use std::sync::{Mutex, MutexGuard};

use euclid::default::Size2D;
use glow::HasContext;
use mozangle::shaders::{self, BuiltInResources, Output, ShaderValidator};
use surfman::{Connection, ContextAttributeFlags, ContextAttributes, Device, GLVersion, SurfaceAccess, SurfaceType};

// surfman requires explicit destruction even if opening the surface fails.
struct Native {
    device: Device,
    context: surfman::Context,
}

impl Drop for Native {
    fn drop(&mut self) {
        // A bound surface belongs to its context and is destroyed with it.
        let _ = self.device.destroy_context(&mut self.context);
    }
}

pub(super) struct Context {
    pub(super) gl: glow::Context,
    // Keep the native context alive through glow's drop and release the slot last.
    _native: Native,
    _slot: MutexGuard<'static, ()>,
}

impl Drop for Context {
    fn drop(&mut self) {
        let _ = shaders::finalize();
    }
}

fn fail(error: surfman::Error) -> String {
    format!("surfman {error:?}")
}

pub(super) fn open() -> Result<Context, String> {
    // mozangle's global initialize/finalize pair has no reference count.
    static SLOT: Mutex<()> = Mutex::new(());
    let slot = SLOT.try_lock().map_err(|_| "The system GL trial requires one active context")?;
    let connection = Connection::new().map_err(fail)?;
    let adapter = connection.create_adapter().map_err(fail)?;
    let device = connection.create_device(&adapter).map_err(fail)?;
    let descriptor = device
        .create_context_descriptor(&ContextAttributes {
            version: GLVersion::new(4, 1),
            flags: ContextAttributeFlags::ALPHA | ContextAttributeFlags::DEPTH,
        })
        .map_err(fail)?;
    let context = device.create_context(&descriptor, None).map_err(fail)?;
    let mut native = Native { device, context };
    let Native { device, context } = &mut native;
    device.make_context_current(context).map_err(fail)?;
    let size = Size2D::new(600, 400);
    let surface = device.create_surface(context, SurfaceAccess::GPUOnly, SurfaceType::Generic { size }).map_err(fail)?;
    if let Err((error, mut surface)) = device.bind_surface_to_context(context, surface) {
        device.destroy_surface(context, &mut surface).map_err(fail)?;
        return Err(fail(error));
    }
    let fbo = device.context_surface_info(context).map_err(fail)?.and_then(|info| info.framebuffer_object).ok_or("Missing offscreen framebuffer")?;

    // SAFETY: surfman made this thread's context current. The loader and framebuffer
    // both belong to that context, which stays alive until after glow is dropped.
    let gl = unsafe {
        let gl = glow::Context::from_loader_function(|name| device.get_proc_address(context, name));
        gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
        if gl.check_framebuffer_status(glow::FRAMEBUFFER) != glow::FRAMEBUFFER_COMPLETE {
            return Err("Incomplete offscreen framebuffer".into());
        }
        gl.viewport(0, 0, size.width, size.height);
        eprintln!(
            "{} / {} / {} / framebuffer {fbo:?}",
            gl.get_parameter_string(glow::RENDERER),
            gl.get_parameter_string(glow::VERSION),
            gl.get_parameter_string(glow::SHADING_LANGUAGE_VERSION),
        );
        let error = gl.get_error();
        if error != glow::NO_ERROR {
            return Err(format!("OpenGL setup returned 0x{error:x}"));
        }
        gl
    };
    shaders::initialize()?;
    Ok(Context { gl, _native: native, _slot: slot })
}

pub(super) fn translate(kind: u32, source: &str) -> Result<String, String> {
    if !matches!(kind, glow::VERTEX_SHADER | glow::FRAGMENT_SHADER) {
        return Err(format!("Unsupported shader type 0x{kind:x}"));
    }
    let validator =
        ShaderValidator::for_webgl2(kind, Output::Glsl410Core, &BuiltInResources::default()).ok_or("Failed to create the WebGL2 shader validator")?;
    let translated = validator.compile_and_translate(&[source]).map_err(|error| format!("{error}: {}", validator.info_log()))?;
    if std::env::var_os("GL_TRACE").is_some() {
        eprintln!("translated {kind}: {} bytes to {} bytes", source.len(), translated.len());
    }
    Ok(translated)
}

// mozangle 0.7.1 prefixes the cube's user-defined attributes and uniforms
// with kUserDefinedNamePrefix when identifier hashing is disabled.
pub(super) fn mapped(name: &str) -> String {
    format!("_u{name}")
}

pub(super) fn original(name: &str) -> &str {
    name.strip_prefix("_u").unwrap_or(name)
}

/// # Safety
/// The desktop GL context that supplied `gl` must be current on this thread.
pub(super) unsafe fn clear_depth(gl: &glow::Context, depth: f32) {
    // SAFETY: the caller keeps the desktop context current for this scalar call.
    unsafe { gl.clear_depth_f64(f64::from(depth)) }
}
