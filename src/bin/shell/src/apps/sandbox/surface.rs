//! `dev.mattetv.ui.v1`: the app's surface, the buffers it attaches (checked,
//! then mapped) and the frames it commits.

use super::*;

/// A buffer the app attached, mapped read-only.
pub(super) struct Mapped {
    ptr: *const u8,
    len: usize,
    pub offset: usize,
    pub stride: usize,
    pub width: u32,
    pub height: u32,
}

unsafe impl Send for Mapped {}

impl std::fmt::Debug for Mapped {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(
            f,
            "Mapped({}x{}, {} bytes)",
            self.width, self.height, self.len
        )
    }
}

impl Drop for Mapped {
    fn drop(&mut self) {
        unsafe { libc::munmap(self.ptr as *mut libc::c_void, self.len) };
    }
}

impl Mapped {
    /// The rows of the frame, `stride` bytes apart from `offset`.
    pub fn bytes(&self) -> &[u8] {
        unsafe { std::slice::from_raw_parts(self.ptr, self.len) }
    }
}

/// Check a buffer the app sent and map it (plan section 4.5's rules).
/// Every failure is the app's: a `BadBuffer` reason.
pub(super) fn check_buffer(fd: BorrowedFd, a: &ui::AttachBuffer) -> Result<Mapped, String> {
    let mut st: libc::stat = unsafe { std::mem::zeroed() };
    if unsafe { libc::fstat(fd.as_raw_fd(), &mut st) } != 0 {
        return Err("fstat failed".into());
    }
    if st.st_mode & libc::S_IFMT != libc::S_IFREG {
        return Err("not a memfd".into());
    }
    let seals = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_GET_SEALS) };
    let needed = libc::F_SEAL_SHRINK | libc::F_SEAL_GROW;
    if seals < 0 || seals & needed != needed {
        return Err("not sealed against shrinking and growing".into());
    }
    let size = st.st_size as u64;
    if size == 0 || size > MAX_BUFFER_BYTES {
        return Err(format!("{size} bytes"));
    }
    if a.width <= 0 || a.height <= 0 || a.width > ui::MAX_WIDTH || a.height > ui::MAX_HEIGHT {
        return Err("bad size".into());
    }
    if a.offset < 0 || a.stride < 0 || a.stride % 4 != 0 || a.stride < a.width * 4 {
        return Err("bad stride or offset".into());
    }
    let end = (a.stride as u64)
        .checked_mul(a.height as u64)
        .and_then(|n| n.checked_add(a.offset as u64))
        .ok_or("overflow")?;
    if end > size {
        return Err(format!(
            "offset + stride * height is {end}, the buffer {size}"
        ));
    }
    let ptr = unsafe {
        libc::mmap(
            std::ptr::null_mut(),
            size as usize,
            libc::PROT_READ,
            libc::MAP_SHARED,
            fd.as_raw_fd(),
            0,
        )
    };
    if ptr == libc::MAP_FAILED {
        return Err(format!("mmap: {}", std::io::Error::last_os_error()));
    }
    Ok(Mapped {
        ptr: ptr.cast(),
        len: size as usize,
        offset: a.offset as usize,
        stride: a.stride as usize,
        width: a.width as u32,
        height: a.height as u32,
    })
}

/// One app's surface: its buffers and the frame being composed.
#[derive(Default)]
pub(super) struct Surface {
    pub created: Option<(i64, i64)>,
    pub buffers: Vec<Option<Mapped>>,
    pub gpu_buffers: Vec<Option<Arc<crate::app::AppBuffer>>>,
    pub gpu_sent: Vec<bool>,
    pub current: Option<slint::SharedPixelBuffer<slint::Rgba8Pixel>>,
}

/// What a `Commit` produced: either a copied CPU frame or a zero-copy GPU buffer.
pub(super) enum UiFrame {
    Cpu(slint::SharedPixelBuffer<slint::Rgba8Pixel>, i64),
    Gpu {
        buffer: u32,
        import: Option<Arc<crate::app::AppBuffer>>,
    },
}

impl std::fmt::Debug for UiFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            UiFrame::Cpu(_, i) => write!(f, "UiFrame::Cpu(buffer={i})"),
            UiFrame::Gpu { buffer, import } => {
                write!(f, "UiFrame::Gpu(buffer={buffer}, import={})", import.is_some())
            }
        }
    }
}

/// What a ui call answers: its reply's parameters, and the frame if one
/// was committed.
type CallReply = Result<(serde_json::Value, Option<UiFrame>), Fault>;

/// Handle one ui call (everything but Events). Pure enough to test: the
/// frame copied (or GPU buffer), if any, is returned.
pub(super) fn ui_call(surface: &mut Surface, req: &Request) -> CallReply {
    match req.method.as_str() {
        ui::CREATE_SURFACE => create_surface(surface, req),
        ui::ATTACH_BUFFER => attach_buffer(surface, req),
        ui::ATTACH_DMABUF => attach_dmabuf(surface, req),
        ui::COMMIT => commit(surface, req),
        ui::REQUEST_TEXT => Ok((serde_json::json!({}), None)),
        m => Err(Fault::method_not_found(m)),
    }
}

/// The fault `name`, with its parameters.
fn err(name: &str, p: serde_json::Value) -> Fault {
    Fault::new(name, p)
}

/// `CreateSurface`: the one surface, at most the largest size.
fn create_surface(surface: &mut Surface, req: &Request) -> CallReply {
    let p: ui::CreateSurface = req.params()?;
    if p.format != ui::FORMAT_RGBA8888 {
        return Err(err(
            ui::ERROR_BAD_FORMAT,
            serde_json::json!({ "format": p.format.chars().take(64).collect::<String>() }),
        ));
    }
    if p.width <= 0 || p.height <= 0 || p.width > ui::MAX_WIDTH || p.height > ui::MAX_HEIGHT
    {
        return Err(err(
            ui::ERROR_TOO_LARGE,
            serde_json::json!({ "max_width": ui::MAX_WIDTH, "max_height": ui::MAX_HEIGHT }),
        ));
    }
    if surface.created.is_some() {
        return Err(err(ui::ERROR_BUSY, serde_json::json!({})));
    }
    surface.created = Some((p.width, p.height));
    surface.buffers = (0..ui::MAX_BUFFERS).map(|_| None).collect();
    surface.gpu_buffers = (0..ui::MAX_BUFFERS).map(|_| None).collect();
    surface.gpu_sent = vec![false; ui::MAX_BUFFERS as usize];
    Ok((serde_json::json!({ "surface": 1 }), None))
}

/// `AttachBuffer`: a memfd, checked and mapped, in a buffer slot.
fn attach_buffer(surface: &mut Surface, req: &Request) -> CallReply {
    let p: ui::AttachBuffer = req.params()?;
    if p.surface != 1 || surface.created.is_none() {
        return Err(err(
            ui::ERROR_NO_SUCH_SURFACE,
            serde_json::json!({ "surface": p.surface }),
        ));
    }
    if p.buffer_index < 0 || p.buffer_index >= ui::MAX_BUFFERS {
        return Err(err(
            ui::ERROR_TOO_MANY_BUFFERS,
            serde_json::json!({ "max": ui::MAX_BUFFERS }),
        ));
    }
    let fd = usize::try_from(p.buffer_fd)
        .ok()
        .and_then(|i| req.fds.get(i))
        .ok_or_else(|| {
            err(
                ui::ERROR_BAD_BUFFER,
                serde_json::json!({ "reason": "no fd with the call" }),
            )
        })?;
    let (w, h) = surface.created.unwrap_or_default();
    if p.width > w || p.height > h {
        return Err(err(
            ui::ERROR_TOO_LARGE,
            serde_json::json!({ "max_width": w, "max_height": h }),
        ));
    }
    let m = check_buffer(fd.as_fd(), &p).map_err(|reason| {
        err(
            ui::ERROR_BAD_BUFFER,
            serde_json::json!({ "reason": reason }),
        )
    })?;
    let idx = p.buffer_index as usize;
    surface.buffers[idx] = Some(m);
    surface.gpu_buffers[idx] = None;
    surface.gpu_sent[idx] = false;
    Ok((serde_json::json!({}), None))
}

/// `AttachDmabuf`: a GPU buffer's planes in a buffer slot, for the shell's
/// GPU to import when it is first committed.
fn attach_dmabuf(surface: &mut Surface, req: &Request) -> CallReply {
    let p: ui::AttachDmabuf = req.params()?;
    if p.surface != 1 || surface.created.is_none() {
        return Err(err(
            ui::ERROR_NO_SUCH_SURFACE,
            serde_json::json!({ "surface": p.surface }),
        ));
    }
    if p.buffer_index < 0 || p.buffer_index >= ui::MAX_BUFFERS {
        return Err(err(
            ui::ERROR_TOO_MANY_BUFFERS,
            serde_json::json!({ "max": ui::MAX_BUFFERS }),
        ));
    }
    let (w, h) = surface.created.unwrap_or_default();
    if p.width <= 0 || p.height <= 0 || p.width > w || p.height > h {
        return Err(err(
            ui::ERROR_TOO_LARGE,
            serde_json::json!({ "max_width": w, "max_height": h }),
        ));
    }
    let n = p.plane_fds.len();
    if n == 0 || n > 4 || p.offsets.len() != n || p.pitches.len() != n {
        return Err(err(
            ui::ERROR_BAD_BUFFER,
            serde_json::json!({ "reason": "invalid plane count" }),
        ));
    }
    let mut fds = Vec::with_capacity(n);
    for &fd_idx in &p.plane_fds {
        let fd = usize::try_from(fd_idx)
            .ok()
            .and_then(|i| req.fds.get(i))
            .ok_or_else(|| {
                err(
                    ui::ERROR_BAD_BUFFER,
                    serde_json::json!({ "reason": "missing plane fd" }),
                )
            })?;
        let dup = fd.try_clone().map_err(|e| {
            err(
                ui::ERROR_BAD_BUFFER,
                serde_json::json!({ "reason": format!("dup fd: {e}") }),
            )
        })?;
        fds.push(dup);
    }
    let mut offsets = [0u32; 4];
    let mut pitches = [0u32; 4];
    for i in 0..n {
        offsets[i] = u32::try_from(p.offsets[i]).unwrap_or(0);
        pitches[i] = u32::try_from(p.pitches[i]).unwrap_or(0);
    }
    let idx = p.buffer_index as usize;
    surface.buffers[idx] = None;
    surface.gpu_buffers[idx] = Some(Arc::new(crate::app::AppBuffer {
        fds,
        width: p.width as u32,
        height: p.height as u32,
        fourcc: p.fourcc as u32,
        modifier: p.modifier as u64,
        offsets,
        pitches,
    }));
    surface.gpu_sent[idx] = false;
    Ok((serde_json::json!({}), None))
}

/// `Commit`: a GPU buffer handed on, or the damage of a CPU one copied into
/// the surface's frame.
fn commit(surface: &mut Surface, req: &Request) -> CallReply {
    let p: ui::Commit = req.params()?;
    if p.surface != 1 {
        return Err(err(
            ui::ERROR_NO_SUCH_SURFACE,
            serde_json::json!({ "surface": p.surface }),
        ));
    }
    let idx = usize::try_from(p.buffer_index)
        .ok()
        .filter(|&i| i < ui::MAX_BUFFERS as usize)
        .ok_or_else(|| {
            err(
                ui::ERROR_NO_SUCH_BUFFER,
                serde_json::json!({ "buffer_index": p.buffer_index }),
            )
        })?;
    if let Some(gpu_buf) = surface.gpu_buffers.get(idx).and_then(|b| b.as_ref()) {
        let import = if surface.gpu_sent[idx] {
            None
        } else {
            surface.gpu_sent[idx] = true;
            Some(Arc::clone(gpu_buf))
        };
        return Ok((
            serde_json::json!({}),
            Some(UiFrame::Gpu {
                buffer: idx as u32,
                import,
            }),
        ));
    }
    let m = surface
        .buffers
        .get(idx)
        .and_then(|b| b.as_ref())
        .ok_or_else(|| {
            err(
                ui::ERROR_NO_SUCH_BUFFER,
                serde_json::json!({ "buffer_index": p.buffer_index }),
            )
        })?;
    let damage: Vec<Rect> = if p.damage.len() > ui::MAX_DAMAGE {
        Vec::new() // everything
    } else {
        p.damage
            .iter()
            .filter(|r| r.w > 0 && r.h > 0 && r.x >= 0 && r.y >= 0)
            .map(|r| Rect {
                x: r.x.min(u32::MAX as i64) as u32,
                y: r.y.min(u32::MAX as i64) as u32,
                w: r.w.min(u32::MAX as i64) as u32,
                h: r.h.min(u32::MAX as i64) as u32,
            })
            .collect()
    };
    let damage = if damage.is_empty() {
        vec![Rect {
            x: 0,
            y: 0,
            w: m.width,
            h: m.height,
        }]
    } else {
        damage
    };
    let bytes = &m.bytes()[m.offset..];
    let frame = crate::apps::process::copy_frame(
        bytes,
        &mut surface.current,
        (m.width, m.height, (m.stride / 4) as u32),
        &damage,
    )
    .map_err(|reason| {
        err(
            ui::ERROR_BAD_BUFFER,
            serde_json::json!({ "reason": reason }),
        )
    })?;
    Ok((serde_json::json!({}), Some(UiFrame::Cpu(frame, p.buffer_index))))
}

/// Text from the app for the keyboard's labels: bounded, no control
/// characters.
fn short(s: Option<&str>, max: usize) -> String {
    s.unwrap_or("")
        .chars()
        .filter(|c| !c.is_control())
        .take(max)
        .collect()
}

pub(super) fn serve_ui(s: UnixStream, link: &Arc<Link>, generation: u64, size: (u32, u32, f32), sink: &Sink) {
    let mut c = Connection::new(s);
    let mut surface = Surface::default();
    loop {
        let Ok(req) = rpc::recv_request(&mut c) else {
            return;
        };
        if rpc::builtin(&mut c, &req, "shell", &[(ui::INTERFACE, idl::UI)]).unwrap_or(true) {
            continue;
        }
        if req.method == ui::EVENTS {
            if !req.more {
                let _ = rpc::reply_error(&mut c, &Fault::expected_more());
                continue;
            }
            match take_stream(link, &c, false, size) {
                Ok(()) => return,
                Err(f) => {
                    let _ = rpc::reply_error(&mut c, &f);
                    continue;
                }
            }
        }
        if req.method == ui::REQUEST_TEXT {
            match req.params::<ui::RequestText>() {
                Ok(p) => {
                    sink(Update::App {
                        generation,
                        req: Box::new(AppRequest::TextInput(matte_ipc::app::TextRequest {
                            id: 1,
                            title: p.title.chars().take(64).collect(),
                            secret: p.secret,
                            max_len: p.max_length.clamp(0, 1024) as u32,
                            subtitle: short(p.subtitle.as_deref(), 128),
                            initial: short(p.initial.as_deref(), 1024),
                            min_len: p.min_length.unwrap_or(0).clamp(0, 1024) as u32,
                            done_label: short(p.done_label.as_deref(), 24),
                            layout: match p.layout {
                                Some(ui::TextLayout::Address) => matte_ipc::app::TextLayout::Address,
                                _ => matte_ipc::app::TextLayout::Text,
                            },
                            ..Default::default()
                        })),
                    });
                }
                Err(f) => {
                    let _ = rpc::reply_error(&mut c, &f);
                    continue;
                }
            }
        }
        if req.method == ui::GET_LANGUAGE {
            let language = matte_i18n::language().to_string();
            if let Ok(mut s) = link.streams.lock() {
                s.language = Some(language.clone());
            }
            if rpc::reply(&mut c, &ui::LanguageReply { language }, false, &[]).is_err() {
                return;
            }
            continue;
        }
        if req.method == ui::GET_RENDER_NODE {
            let reply = ui::RenderNodeReply {
                path: link.render_node.clone(),
            };
            if rpc::reply(&mut c, &reply, false, &[]).is_err() {
                return;
            }
            continue;
        }
        match ui_call(&mut surface, &req) {
            Ok((params, frame)) => {
                if rpc::reply(&mut c, &params, false, &[]).is_err() {
                    return;
                }
                match frame {
                    Some(UiFrame::Cpu(frame, i)) => {
                        sink(Update::AppFrame { generation, frame });
                        // Copied already: the buffer is the app's again. The
                        // next frame is due once this one is on screen.
                        wait_for_frame(link);
                        if let Ok(mut st) = link.streams.lock() {
                            let mut ev = ui::Event::new(ui::EventKind::Released);
                            ev.surface = Some(1);
                            ev.buffer_index = Some(i);
                            send_on(&mut st.ui, &ui::EventReply { event: ev });
                        }
                    }
                    Some(UiFrame::Gpu { buffer, import }) => {
                        sink(Update::AppGpuFrame {
                            generation,
                            buffer,
                            import,
                        });
                        wait_for_frame(link);
                    }
                    None => {}
                }
            }
            Err(f) => {
                if rpc::reply_error(&mut c, &f).is_err() {
                    return;
                }
            }
        }
    }
}
