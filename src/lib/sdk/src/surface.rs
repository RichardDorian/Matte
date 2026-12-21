//! Surfaces an app draws into: shared memory buffers the shell maps, or
//! the GPU's DMA-BUFs.

use std::os::fd::{AsFd, AsRawFd, FromRawFd, OwnedFd};

use matte_api::rpc::{self, CallError, Reply};
use matte_api::{ui, Empty};

use crate::{App, Error, Rect};

impl App {
    /// Create a surface for GPU DMA-BUF buffers (no memfds allocated).
    pub fn create_gpu_surface(&self, width: u32, height: u32) -> Result<GpuSurface<'_>, Error> {
        let mut c = self
            .ui
            .lock()
            .map_err(|_| CallError::Decode("poisoned".into()))?;
        let r: Reply<ui::SurfaceReply> = rpc::call(
            &mut c,
            ui::CREATE_SURFACE,
            &ui::CreateSurface {
                width: width as i64,
                height: height as i64,
                format: ui::FORMAT_RGBA8888.into(),
                scale_hint: 1.0,
            },
            &[],
        )?;
        Ok(GpuSurface {
            app: self,
            id: r.parameters.surface,
        })
    }

    /// A surface with three buffers of `width` x `height` RGBA pixels
    /// (premultiplied), each a sealed memfd the shell maps read-only.
    pub fn create_surface(&self, width: u32, height: u32) -> Result<Surface<'_>, Error> {
        let mut c = self
            .ui
            .lock()
            .map_err(|_| CallError::Decode("poisoned".into()))?;
        let r: Reply<ui::SurfaceReply> = rpc::call(
            &mut c,
            ui::CREATE_SURFACE,
            &ui::CreateSurface {
                width: width as i64,
                height: height as i64,
                format: ui::FORMAT_RGBA8888.into(),
                scale_hint: 1.0,
            },
            &[],
        )?;
        let id = r.parameters.surface;
        let stride = width as usize * 4;
        let len = stride * height as usize;
        let mut buffers = Vec::new();
        for i in 0..ui::MAX_BUFFERS as usize {
            let b = Buffer::new(len).map_err(CallError::Wire)?;
            rpc::call::<_, Empty>(
                &mut c,
                ui::ATTACH_BUFFER,
                &ui::AttachBuffer {
                    surface: id,
                    buffer_index: i as i64,
                    buffer_fd: 0,
                    offset: 0,
                    stride: stride as i64,
                    width: width as i64,
                    height: height as i64,
                },
                &[b.fd.as_fd()],
            )?;
            buffers.push(b);
        }
        Ok(Surface {
            app: self,
            id,
            width,
            height,
            buffers,
        })
    }
}

struct Buffer {
    fd: OwnedFd,
    ptr: *mut u8,
    len: usize,
}

unsafe impl Send for Buffer {}

impl Buffer {
    fn new(len: usize) -> Result<Buffer, matte_api::Error> {
        let os = |_| matte_api::Error::Io(std::io::Error::last_os_error());
        let fd = unsafe {
            libc::memfd_create(
                c"matte-surface".as_ptr(),
                libc::MFD_CLOEXEC | libc::MFD_ALLOW_SEALING,
            )
        };
        if fd < 0 {
            return Err(os(()));
        }
        let fd = unsafe { OwnedFd::from_raw_fd(fd) };
        if unsafe { libc::ftruncate(fd.as_raw_fd(), len as libc::off_t) } != 0 {
            return Err(os(()));
        }
        // The shell refuses a buffer it could see shrink (SIGBUS).
        let seals = libc::F_SEAL_SHRINK | libc::F_SEAL_GROW | libc::F_SEAL_SEAL;
        if unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_ADD_SEALS, seals) } != 0 {
            return Err(os(()));
        }
        let ptr = unsafe {
            libc::mmap(
                std::ptr::null_mut(),
                len,
                libc::PROT_READ | libc::PROT_WRITE,
                libc::MAP_SHARED,
                fd.as_raw_fd(),
                0,
            )
        };
        if ptr == libc::MAP_FAILED {
            return Err(os(()));
        }
        Ok(Buffer {
            fd,
            ptr: ptr.cast(),
            len,
        })
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        unsafe { libc::munmap(self.ptr.cast(), self.len) };
    }
}

pub struct Surface<'a> {
    app: &'a App,
    id: i64,
    pub width: u32,
    pub height: u32,
    buffers: Vec<Buffer>,
}

impl Surface<'_> {
    pub fn buffer_count(&self) -> usize {
        self.buffers.len()
    }

    /// A buffer's pixels: `width * 4` bytes a row, R, G, B, A. Don't write
    /// one between its `commit` and its `Released`.
    pub fn buffer_mut(&mut self, i: usize) -> &mut [u8] {
        let b = &self.buffers[i];
        unsafe { std::slice::from_raw_parts_mut(b.ptr, b.len) }
    }

    /// Show buffer `i`; `damage` what changed (empty: all of it).
    pub fn commit(&mut self, i: usize, damage: &[Rect]) -> Result<(), Error> {
        let mut c = self
            .app
            .ui
            .lock()
            .map_err(|_| CallError::Decode("poisoned".into()))?;
        rpc::call::<_, Empty>(
            &mut c,
            ui::COMMIT,
            &ui::Commit {
                surface: self.id,
                buffer_index: i as i64,
                damage: damage.to_vec(),
            },
            &[],
        )
        .map(|_| ())
    }
}

/// A GPU DMA-BUF surface (zero-copy `EGLImage` in the shell).
pub struct GpuSurface<'a> {
    app: &'a App,
    id: i64,
}

impl GpuSurface<'_> {
    /// Attach DMA-BUF plane fds for buffer slot `buffer_index` (`0..MAX_BUFFERS`).
    #[allow(clippy::too_many_arguments)]
    pub fn attach_dmabuf(
        &mut self,
        buffer_index: usize,
        plane_fds: &[std::os::fd::BorrowedFd<'_>],
        width: u32,
        height: u32,
        fourcc: u32,
        modifier: u64,
        offsets: &[u32],
        pitches: &[u32],
    ) -> Result<(), Error> {
        let mut c = self
            .app
            .ui
            .lock()
            .map_err(|_| CallError::Decode("poisoned".into()))?;
        let indices: Vec<i64> = (0..plane_fds.len() as i64).collect();
        rpc::call::<_, Empty>(
            &mut c,
            ui::ATTACH_DMABUF,
            &ui::AttachDmabuf {
                surface: self.id,
                buffer_index: buffer_index as i64,
                plane_fds: indices,
                width: width as i64,
                height: height as i64,
                fourcc: fourcc as i64,
                modifier: modifier as i64,
                offsets: offsets.iter().map(|&v| v as i64).collect(),
                pitches: pitches.iter().map(|&v| v as i64).collect(),
            },
            plane_fds,
        )
        .map(|_| ())
    }

    /// Show GPU buffer `i`; `damage` what changed (empty: all of it).
    pub fn commit(&mut self, i: usize, damage: &[Rect]) -> Result<(), Error> {
        let mut c = self
            .app
            .ui
            .lock()
            .map_err(|_| CallError::Decode("poisoned".into()))?;
        rpc::call::<_, Empty>(
            &mut c,
            ui::COMMIT,
            &ui::Commit {
                surface: self.id,
                buffer_index: i as i64,
                damage: damage.to_vec(),
            },
            &[],
        )
        .map(|_| ())
    }
}
