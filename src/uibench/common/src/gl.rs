//! An OpenGL ES context without a display: EGL's surfaceless platform, on
//! the machine's GPU when it has one, else on the CPU (llvmpipe).

use khronos_egl as egl;
use std::ffi::{CStr, c_char, c_void};

type Egl = egl::DynamicInstance<egl::EGL1_5>;

const PLATFORM_SURFACELESS_MESA: egl::Enum = 0x31DD;

pub struct Gl {
    egl: Egl,
    /// The driver, as OpenGL names it.
    pub renderer: String,
    size: (u32, u32),
}

impl Gl {
    pub fn new(width: u32, height: u32) -> Self {
        let egl = unsafe { Egl::load_required() }.expect("libEGL.so.1, EGL 1.5");
        let display = unsafe {
            egl.get_platform_display(
                PLATFORM_SURFACELESS_MESA,
                egl::DEFAULT_DISPLAY,
                &[egl::ATTRIB_NONE],
            )
        }
        .expect("EGL without a display");
        egl.initialize(display).expect("EGL starts");
        egl.bind_api(egl::OPENGL_ES_API).expect("OpenGL ES");
        let config = egl
            .choose_first_config(
                display,
                &[
                    egl::SURFACE_TYPE,
                    egl::PBUFFER_BIT,
                    egl::RENDERABLE_TYPE,
                    egl::OPENGL_ES3_BIT,
                    egl::RED_SIZE,
                    8,
                    egl::GREEN_SIZE,
                    8,
                    egl::BLUE_SIZE,
                    8,
                    egl::ALPHA_SIZE,
                    8,
                    egl::STENCIL_SIZE,
                    8,
                    egl::NONE,
                ],
            )
            .ok()
            .flatten()
            .expect("an RGBA8 config");
        let context = egl
            .create_context(
                display,
                config,
                None,
                &[egl::CONTEXT_CLIENT_VERSION, 3, egl::NONE],
            )
            .expect("an OpenGL ES 3 context");
        let surface = egl
            .create_pbuffer_surface(
                display,
                config,
                &[
                    egl::WIDTH,
                    width as i32,
                    egl::HEIGHT,
                    height as i32,
                    egl::NONE,
                ],
            )
            .expect("a surface");
        // One context for the process's life: it stays current.
        egl.make_current(display, Some(surface), Some(surface), Some(context))
            .expect("current");
        let mut gl = Self {
            egl,
            renderer: String::new(),
            size: (width, height),
        };
        let get_string: extern "system" fn(u32) -> *const c_char =
            unsafe { std::mem::transmute(gl.proc_address("glGetString")) };
        gl.renderer = unsafe { CStr::from_ptr(get_string(0x1F01)) }
            .to_string_lossy()
            .into_owned();
        gl
    }

    pub fn proc_address(&self, name: &str) -> *const c_void {
        self.egl
            .get_proc_address(name)
            .map_or(std::ptr::null(), |f| f as *const c_void)
    }

    /// Wait until the GPU has drawn everything: its time is the frame's too.
    pub fn finish(&self) {
        let finish: extern "system" fn() =
            unsafe { std::mem::transmute(self.proc_address("glFinish")) };
        finish();
    }

    /// The frame, as XRGB rows from the top.
    pub fn read(&self, out: &mut [u32]) {
        let read: extern "system" fn(i32, i32, i32, i32, u32, u32, *mut c_void) =
            unsafe { std::mem::transmute(self.proc_address("glReadPixels")) };
        let (w, h) = self.size;
        let mut px = vec![0u8; (w * h * 4) as usize];
        // GL_RGBA, GL_UNSIGNED_BYTE; rows from the bottom.
        read(
            0,
            0,
            w as i32,
            h as i32,
            0x1908,
            0x1401,
            px.as_mut_ptr() as _,
        );
        let rows = px.chunks_exact(w as usize * 4).rev();
        for (o, i) in out.iter_mut().zip(rows.flat_map(|r| r.chunks_exact(4))) {
            *o = u32::from_be_bytes([0, i[0], i[1], i[2]]);
        }
    }
}
