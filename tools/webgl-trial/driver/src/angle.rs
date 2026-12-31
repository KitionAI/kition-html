//! A single EGL pbuffer. The process owns its display for the life of the trial.
use glow::HasContext;
use libloading::Library;
use std::ffi::{CString, c_char, c_void};
use std::ptr::null_mut;

type Handle = *mut c_void;
type GetProc = unsafe extern "system" fn(*const c_char) -> *const c_void;
type PlatformDisplay = unsafe extern "system" fn(u32, Handle, *const i32) -> Handle;
type Initialize = unsafe extern "system" fn(Handle, *mut i32, *mut i32) -> u32;
type Choose = unsafe extern "system" fn(Handle, *const i32, *mut Handle, i32, *mut i32) -> u32;
type Pbuffer = unsafe extern "system" fn(Handle, Handle, *const i32) -> Handle;
type Create = unsafe extern "system" fn(Handle, Handle, Handle, *const i32) -> Handle;
type Make = unsafe extern "system" fn(Handle, Handle, Handle, Handle) -> u32;
type Destroy = unsafe extern "system" fn(Handle, Handle) -> u32;
type Terminate = unsafe extern "system" fn(Handle) -> u32;

struct Display {
    display: Handle,
    surface: Handle,
    context: Handle,
    make_current: Make,
    destroy_surface: Destroy,
    destroy_context: Destroy,
    terminate: Terminate,
    _library: Library,
    #[cfg(target_os = "linux")]
    _gles: Library,
}

impl Drop for Display {
    fn drop(&mut self) {
        // SAFETY: Release only handles this display created, on the thread that owns them.
        // All entry points remain loaded until the fields drop.
        unsafe {
            if !self.context.is_null() {
                (self.make_current)(self.display, null_mut(), null_mut(), null_mut());
                (self.destroy_context)(self.display, self.context);
            }
            if !self.surface.is_null() {
                (self.destroy_surface)(self.display, self.surface);
            }
            (self.terminate)(self.display);
        }
    }
}

pub(super) struct Context {
    pub(super) gl: glow::Context,
    _owner: Display,
}

pub(super) fn open() -> Result<Context, String> {
    const END: i32 = 0x3038;
    const ANGLE: u32 = 0x3202;
    const TYPE: i32 = 0x3203;
    const METAL: i32 = 0x3489;
    const VULKAN: i32 = 0x3450;
    const DEVICE: i32 = 0x3209;
    const SWIFTSHADER: i32 = 0x3487;
    let driver: &[i32] = match std::env::var("M0_BACKEND").as_deref() {
        Ok("metal") => &[TYPE, METAL, END],
        Ok("swiftshader") => &[TYPE, VULKAN, DEVICE, SWIFTSHADER, END],
        _ => return Err("Set M0_BACKEND to metal or swiftshader".into()),
    };
    let path = std::path::Path::new(env!("ANGLE_LIB"));
    if !path.is_absolute() {
        return Err("ANGLE_LIB must be an absolute build-time path".into());
    }
    // SAFETY: The builder supplies a trusted ANGLE distribution. Signatures follow
    // egl.h and eglext.h. All lists are EGL_NONE terminated. EGL writes at most one
    // config. Display owns the libraries, handles and current context on this thread.
    unsafe {
        // Some Linux libEGL builds abort if a dependency of libGLESv2 is missing.
        #[cfg(target_os = "linux")]
        let gles = Library::new(path.with_file_name("libGLESv2.so")).map_err(|e| e.to_string())?;
        let lib = Library::new(path).map_err(|e| e.to_string())?;
        macro_rules! entry {
            ($name:literal, $ty:ty) => {
                *lib.get::<$ty>(concat!($name, "\0").as_bytes()).map_err(|e| e.to_string())?
            };
        }
        let load = entry!("eglGetProcAddress", GetProc);
        let platform = entry!("eglGetPlatformDisplayEXT", PlatformDisplay);
        let init = entry!("eglInitialize", Initialize);
        let choose = entry!("eglChooseConfig", Choose);
        let surface = entry!("eglCreatePbufferSurface", Pbuffer);
        let create = entry!("eglCreateContext", Create);
        let make_current = entry!("eglMakeCurrent", Make);
        let destroy_surface = entry!("eglDestroySurface", Destroy);
        let destroy_context = entry!("eglDestroyContext", Destroy);
        let terminate = entry!("eglTerminate", Terminate);
        let display = platform(ANGLE, null_mut(), driver.as_ptr());
        if display.is_null() || init(display, null_mut(), null_mut()) == 0 {
            return Err("Cannot initialize the requested ANGLE display".into());
        }
        let mut owner = Display {
            display,
            surface: null_mut(),
            context: null_mut(),
            make_current,
            destroy_surface,
            destroy_context,
            terminate,
            _library: lib,
            #[cfg(target_os = "linux")]
            _gles: gles,
        };
        // PBUFFER_BIT, OPENGL_ES3_BIT, then red, green, blue, alpha and depth sizes.
        let attrs = [0x3033, 1, 0x3040, 0x40, 0x3024, 8, 0x3023, 8, 0x3022, 8, 0x3021, 8, 0x3025, 24, END];
        let mut config = null_mut();
        let mut n = 0;
        if choose(display, attrs.as_ptr(), &mut config, 1, &mut n) == 0 || n != 1 {
            return Err("No ES 3 RGBA8 pbuffer with 24-bit depth".into());
        }
        owner.surface = surface(display, config, [0x3057, 600, 0x3056, 400, END].as_ptr());
        // ES 3, WebGL compatibility, client arrays off, robust resource initialization.
        let context = [0x3098, 3, 0x33ac, 1, 0x3452, 0, 0x3453, 1, END];
        owner.context = create(display, config, null_mut(), context.as_ptr());
        if owner.surface.is_null() || owner.context.is_null() || make_current(display, owner.surface, owner.surface, owner.context) == 0 {
            return Err("Cannot activate the offscreen ES 3 context".into());
        }
        let gl = glow::Context::from_loader_function(|name| CString::new(name).map_or(std::ptr::null(), |c| load(c.as_ptr())));
        eprintln!("{} / {}", gl.get_parameter_string(glow::RENDERER), gl.get_parameter_string(glow::VERSION));
        Ok(Context { gl, _owner: owner })
    }
}

pub(super) fn translate(_: u32, source: &str) -> Result<String, String> {
    Ok(source.to_owned())
}
pub(super) fn mapped(name: &str) -> String {
    name.to_owned()
}
pub(super) fn original(name: &str) -> &str {
    name
}
pub(super) unsafe fn clear_depth(gl: &glow::Context, depth: f32) {
    // SAFETY: The caller holds the current ES context.
    unsafe { gl.clear_depth_f32(depth) }
}
