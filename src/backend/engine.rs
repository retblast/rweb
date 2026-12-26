use super::ffi::{self, RwebEngine, RwebView, RwebViewCallbacks};
use crate::{Error, Result};
use std::{
    collections::HashMap,
    ffi::{CStr, CString, c_char, c_void},
    sync::mpsc,
    thread::{self, JoinHandle},
};

pub type ViewId = u64;

#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseEventType {
    Down = 0,
    Up = 1,
    Move = 2,
    Leave = 3,
    Cancel = 4,
}

#[repr(u32)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MouseButton {
    None = 0,
    Primary = 1,
    Secondary = 2,
    Middle = 4,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CursorKind {
    #[default]
    Arrow,
    IBeam,
    Hand,
    Crosshair,
    Wait,
    OpenHand,
    ResizeHorizontal,
    ResizeVertical,
}

impl From<u8> for CursorKind {
    fn from(value: u8) -> Self {
        match value {
            1 => Self::IBeam,
            2 => Self::Hand,
            3 => Self::Crosshair,
            4 => Self::Wait,
            5 => Self::OpenHand,
            6 => Self::ResizeHorizontal,
            7 => Self::ResizeVertical,
            _ => Self::Arrow,
        }
    }
}

pub mod modifiers {
    pub const NONE: u32 = 0;
    pub const ALT: u32 = 1;
    pub const CTRL: u32 = 2;
    pub const SHIFT: u32 = 4;
    pub const SUPER: u32 = 8;
}

#[derive(Clone)]
pub struct FrameBuffer {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub enum ViewEvent {
    Frame {
        view_id: ViewId,
        frame: FrameBuffer,
    },
    TitleChanged {
        view_id: ViewId,
        title: String,
    },
    UrlChanged {
        view_id: ViewId,
        url: String,
    },
    LoadingChanged {
        view_id: ViewId,
        is_loading: bool,
    },
    LoadFinished {
        view_id: ViewId,
        url: String,
    },
    LinkHovered {
        view_id: ViewId,
        url: Option<String>,
    },
    FindResult {
        view_id: ViewId,
        current: usize,
        total: Option<usize>,
    },
    BackgroundColor {
        view_id: ViewId,
        rgb: [u8; 3],
    },
    NavState {
        view_id: ViewId,
        can_go_back: bool,
        can_go_forward: bool,
    },
    Favicon {
        view_id: ViewId,
        frame: FrameBuffer,
    },
    CursorChanged {
        view_id: ViewId,
        cursor: CursorKind,
    },
    AudibilityChanged {
        view_id: ViewId,
        is_audible: bool,
    },
    Crashed {
        view_id: ViewId,
        failed_url: String,
    },
    ClipboardWrite {
        view_id: ViewId,
        text: String,
    },
    EngineError(String),
}

pub enum ViewCommand {
    CreateView {
        view_id: ViewId,
        width: u32,
        height: u32,
        dpr: f64,
        is_private: bool,
    },
    DestroyView {
        view_id: ViewId,
    },
    LoadUrl {
        view_id: ViewId,
        url: String,
    },
    LoadHtml {
        view_id: ViewId,
        html: String,
    },
    Reload {
        view_id: ViewId,
        bypass_cache: bool,
    },
    Stop {
        view_id: ViewId,
    },
    GoBack {
        view_id: ViewId,
    },
    GoForward {
        view_id: ViewId,
    },
    Resize {
        view_id: ViewId,
        width: u32,
        height: u32,
        dpr: f64,
    },
    SetVisible {
        view_id: ViewId,
        visible: bool,
    },
    SetZoom {
        view_id: ViewId,
        zoom: f64,
    },
    ResetZoom {
        view_id: ViewId,
    },
    ToggleMute {
        view_id: ViewId,
    },
    SelectAll {
        view_id: ViewId,
    },
    CopySelection {
        view_id: ViewId,
    },
    CutSelection {
        view_id: ViewId,
    },
    PasteText {
        view_id: ViewId,
        text: String,
    },
    Mouse {
        view_id: ViewId,
        event_type: MouseEventType,
        x: i32,
        y: i32,
        button: MouseButton,
        buttons: u32,
        modifiers: u32,
        click_count: i32,
    },
    Wheel {
        view_id: ViewId,
        x: i32,
        y: i32,
        delta_x: f64,
        delta_y: f64,
        precise: bool,
        modifiers: u32,
    },
    Key {
        view_id: ViewId,
        is_key_down: bool,
        key_code: u32,
        modifiers: u32,
        code_point: u32,
        repeat: bool,
    },
    Find {
        view_id: ViewId,
        query: String,
    },
    FindNext {
        view_id: ViewId,
    },
    FindPrev {
        view_id: ViewId,
    },
    FindEnd {
        view_id: ViewId,
    },
    Shutdown,
}

struct CallbackContext {
    view_id: ViewId,
    tx: async_channel::Sender<ViewEvent>,
}

struct OwnedView {
    ptr: *mut RwebView,
    _ctx: Box<CallbackContext>,
}

impl Drop for OwnedView {
    fn drop(&mut self) {
        if !self.ptr.is_null() {
            unsafe {
                ffi::rweb_view_destroy(self.ptr);
            }
            self.ptr = std::ptr::null_mut();
        }
    }
}

pub struct EngineHandle {
    cmd_tx: mpsc::SyncSender<ViewCommand>,
    event_rx: async_channel::Receiver<ViewEvent>,
    thread: Option<JoinHandle<()>>,
}

impl EngineHandle {
    pub fn start() -> Result<Self> {
        ensure_gl_library_path();
        let prefix = std::env::var("LADYBIRD_PREFIX")
            .ok()
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| env!("RWEB_LADYBIRD_PREFIX").to_owned());

        let (cmd_tx, cmd_rx) = mpsc::sync_channel::<ViewCommand>(256);
        let (event_tx, event_rx) = async_channel::bounded::<ViewEvent>(128);
        let (ready_tx, ready_rx) = mpsc::sync_channel::<Result<()>>(1);

        let handle = thread::Builder::new()
            .name("rweb-ladybird".into())
            .spawn(move || run_engine_thread(prefix, cmd_rx, event_tx, ready_tx))?;

        match ready_rx.recv() {
            Ok(Ok(())) => Ok(Self {
                cmd_tx,
                event_rx,
                thread: Some(handle),
            }),
            Ok(Err(err)) => Err(err),
            Err(_) => Err(Error::ChannelClosed),
        }
    }

    pub fn send(&self, cmd: ViewCommand) -> Result<()> {
        self.cmd_tx.send(cmd).map_err(|_| Error::ChannelClosed)
    }

    pub fn events(&self) -> async_channel::Receiver<ViewEvent> {
        self.event_rx.clone()
    }
}

impl Drop for EngineHandle {
    fn drop(&mut self) {
        let _ = self.cmd_tx.send(ViewCommand::Shutdown);
        if let Some(handle) = self.thread.take() {
            let _ = handle.join();
        }
    }
}

fn ensure_gl_library_path() {
    let Some(gl_libs) = option_env!("RWEB_GL_LIB_PATH") else {
        return;
    };
    if gl_libs.is_empty() {
        return;
    }
    let current = std::env::var("LD_LIBRARY_PATH").unwrap_or_default();
    // Return only when every GL/Vulkan path is already present; the old
    // `any` check skipped the fixup when just one path overlapped.
    if gl_libs
        .split(':')
        .filter(|p| !p.is_empty())
        .all(|g| current.split(':').any(|p| p == g))
    {
        return;
    }
    let updated = if current.is_empty() {
        gl_libs.to_owned()
    } else {
        format!("{gl_libs}:{current}")
    };
    // Called once before spawning the Ladybird engine thread or helper processes.
    unsafe {
        std::env::set_var("LD_LIBRARY_PATH", updated);
    }
}

fn run_engine_thread(
    prefix: String,
    cmd_rx: mpsc::Receiver<ViewCommand>,
    event_tx: async_channel::Sender<ViewEvent>,
    ready_tx: mpsc::SyncSender<Result<()>>,
) {
    let Ok(c_prefix) = CString::new(prefix.as_str()) else {
        let _ = ready_tx.send(Err(Error::EngineInit("invalid LADYBIRD_PREFIX".into())));
        return;
    };

    let mut error_ptr: *const c_char = std::ptr::null();
    let engine: *mut RwebEngine =
        unsafe { ffi::rweb_engine_create(c_prefix.as_ptr(), &mut error_ptr) };

    if engine.is_null() {
        let msg = if error_ptr.is_null() {
            "unknown initialization error".to_owned()
        } else {
            unsafe { CStr::from_ptr(error_ptr) }
                .to_string_lossy()
                .into_owned()
        };
        let _ = event_tx.force_send(ViewEvent::EngineError(msg.clone()));
        let _ = ready_tx.send(Err(Error::EngineInit(msg)));
        return;
    }

    let _ = ready_tx.send(Ok(()));

    let mut views: HashMap<ViewId, OwnedView> = HashMap::new();
    let mut running = true;

    while running {
        while let Ok(cmd) = cmd_rx.try_recv() {
            match cmd {
                ViewCommand::CreateView {
                    view_id,
                    width,
                    height,
                    dpr,
                    is_private,
                } => {
                    let mut ctx = Box::new(CallbackContext {
                        view_id,
                        tx: event_tx.clone(),
                    });
                    let callbacks = RwebViewCallbacks {
                        user_data: (&mut *ctx as *mut CallbackContext).cast::<c_void>(),
                        on_frame: Some(cb_on_frame),
                        on_title_change: Some(cb_on_title_change),
                        on_url_change: Some(cb_on_url_change),
                        on_loading_state_change: Some(cb_on_loading_state_change),
                        on_load_finish: Some(cb_on_load_finish),
                        on_link_hover: Some(cb_on_link_hover),
                        on_link_unhover: Some(cb_on_link_unhover),
                        on_find_in_page: Some(cb_on_find_in_page),
                        on_background_color: Some(cb_on_background_color),
                        on_nav_state: Some(cb_on_nav_state),
                        on_favicon: Some(cb_on_favicon),
                        on_cursor_change: Some(cb_on_cursor_change),
                        on_audibility: Some(cb_on_audibility),
                        on_crash: Some(cb_on_crash),
                        on_clipboard_write: Some(cb_on_clipboard_write),
                    };
                    let ptr = unsafe {
                        ffi::rweb_view_create(
                            engine,
                            width.max(1),
                            height.max(1),
                            dpr,
                            is_private,
                            callbacks,
                        )
                    };
                    if !ptr.is_null() {
                        views.insert(view_id, OwnedView { ptr, _ctx: ctx });
                    }
                }
                ViewCommand::DestroyView { view_id } => {
                    views.remove(&view_id);
                }
                ViewCommand::LoadUrl { view_id, url } => {
                    if let (Some(view), Ok(c_url)) = (views.get(&view_id), CString::new(url)) {
                        unsafe { ffi::rweb_view_load_url(view.ptr, c_url.as_ptr()) };
                    }
                }
                ViewCommand::LoadHtml { view_id, html } => {
                    if let (Some(view), Ok(c_html)) = (views.get(&view_id), CString::new(html)) {
                        unsafe { ffi::rweb_view_load_html(view.ptr, c_html.as_ptr()) };
                    }
                }
                ViewCommand::Reload {
                    view_id,
                    bypass_cache,
                } => {
                    if let Some(view) = views.get(&view_id) {
                        unsafe { ffi::rweb_view_reload(view.ptr, bypass_cache) };
                    }
                }
                ViewCommand::Stop { view_id } => {
                    if let Some(view) = views.get(&view_id) {
                        unsafe { ffi::rweb_view_stop(view.ptr) };
                    }
                }
                ViewCommand::GoBack { view_id } => {
                    if let Some(view) = views.get(&view_id) {
                        unsafe { ffi::rweb_view_go_back(view.ptr) };
                    }
                }
                ViewCommand::GoForward { view_id } => {
                    if let Some(view) = views.get(&view_id) {
                        unsafe { ffi::rweb_view_go_forward(view.ptr) };
                    }
                }
                ViewCommand::Resize {
                    view_id,
                    width,
                    height,
                    dpr,
                } => {
                    if let Some(view) = views.get(&view_id) {
                        unsafe { ffi::rweb_view_resize(view.ptr, width, height, dpr) };
                    }
                }
                ViewCommand::SetVisible { view_id, visible } => {
                    if let Some(view) = views.get(&view_id) {
                        unsafe { ffi::rweb_view_set_visible(view.ptr, visible) };
                    }
                }
                ViewCommand::SetZoom { view_id, zoom } => {
                    if let Some(view) = views.get(&view_id) {
                        unsafe { ffi::rweb_view_set_zoom(view.ptr, zoom) };
                    }
                }
                ViewCommand::ResetZoom { view_id } => {
                    if let Some(view) = views.get(&view_id) {
                        unsafe { ffi::rweb_view_reset_zoom(view.ptr) };
                    }
                }
                ViewCommand::ToggleMute { view_id } => {
                    if let Some(view) = views.get(&view_id) {
                        unsafe { ffi::rweb_view_toggle_mute(view.ptr) };
                    }
                }
                ViewCommand::SelectAll { view_id } => {
                    if let Some(view) = views.get(&view_id) {
                        unsafe { ffi::rweb_view_select_all(view.ptr) };
                    }
                }
                ViewCommand::CopySelection { view_id } => {
                    if let Some(view) = views.get(&view_id) {
                        unsafe { ffi::rweb_view_request_copy(view.ptr) };
                    }
                }
                ViewCommand::CutSelection { view_id } => {
                    if let Some(view) = views.get(&view_id) {
                        unsafe { ffi::rweb_view_request_cut(view.ptr) };
                    }
                }
                ViewCommand::PasteText { view_id, text } => {
                    if let (Some(view), Ok(c_text)) = (views.get(&view_id), CString::new(text)) {
                        unsafe { ffi::rweb_view_paste_text(view.ptr, c_text.as_ptr()) };
                    }
                }
                ViewCommand::Mouse {
                    view_id,
                    event_type,
                    x,
                    y,
                    button,
                    buttons,
                    modifiers,
                    click_count,
                } => {
                    if let Some(view) = views.get(&view_id) {
                        unsafe {
                            ffi::rweb_view_mouse_event(
                                view.ptr,
                                event_type as u8,
                                x,
                                y,
                                button as u32,
                                buttons,
                                modifiers,
                                click_count,
                            );
                        }
                    }
                }
                ViewCommand::Wheel {
                    view_id,
                    x,
                    y,
                    delta_x,
                    delta_y,
                    precise,
                    modifiers,
                } => {
                    if let Some(view) = views.get(&view_id) {
                        unsafe {
                            ffi::rweb_view_wheel_event(
                                view.ptr, x, y, delta_x, delta_y, precise, modifiers,
                            );
                        }
                    }
                }
                ViewCommand::Key {
                    view_id,
                    is_key_down,
                    key_code,
                    modifiers,
                    code_point,
                    repeat,
                } => {
                    if let Some(view) = views.get(&view_id) {
                        unsafe {
                            ffi::rweb_view_key_event(
                                view.ptr,
                                is_key_down,
                                key_code,
                                modifiers,
                                code_point,
                                repeat,
                            );
                        }
                    }
                }
                ViewCommand::Find { view_id, query } => {
                    if let (Some(view), Ok(c_query)) = (views.get(&view_id), CString::new(query)) {
                        unsafe { ffi::rweb_view_find_in_page(view.ptr, c_query.as_ptr()) };
                    }
                }
                ViewCommand::FindNext { view_id } => {
                    if let Some(view) = views.get(&view_id) {
                        unsafe { ffi::rweb_view_find_next(view.ptr) };
                    }
                }
                ViewCommand::FindPrev { view_id } => {
                    if let Some(view) = views.get(&view_id) {
                        unsafe { ffi::rweb_view_find_prev(view.ptr) };
                    }
                }
                ViewCommand::FindEnd { view_id } => {
                    if let Some(view) = views.get(&view_id) {
                        unsafe { ffi::rweb_view_find_end(view.ptr) };
                    }
                }
                ViewCommand::Shutdown => {
                    running = false;
                }
            }
        }

        if !running {
            break;
        }

        unsafe { ffi::rweb_engine_pump_events(engine, 0) };
        thread::sleep(std::time::Duration::from_millis(4));
    }

    views.clear();
    unsafe {
        ffi::rweb_engine_quit(engine);
        ffi::rweb_engine_destroy(engine);
    }
}

unsafe fn with_ctx(user_data: *mut c_void) -> Option<&'static CallbackContext> {
    if user_data.is_null() {
        None
    } else {
        Some(unsafe { &*user_data.cast::<CallbackContext>() })
    }
}

unsafe fn cstr_to_string(ptr: *const c_char) -> String {
    if ptr.is_null() {
        String::new()
    } else {
        unsafe { CStr::from_ptr(ptr) }
            .to_string_lossy()
            .into_owned()
    }
}

unsafe extern "C" fn cb_on_frame(
    user_data: *mut c_void,
    rgba: *const u8,
    width: u32,
    height: u32,
    stride: u32,
) {
    let Some(ctx) = (unsafe { with_ctx(user_data) }) else {
        return;
    };
    if rgba.is_null() || width == 0 || height == 0 {
        return;
    }
    let byte_len = stride.saturating_mul(height) as usize;
    let slice = unsafe { std::slice::from_raw_parts(rgba, byte_len) };
    let _ = ctx.tx.force_send(ViewEvent::Frame {
        view_id: ctx.view_id,
        frame: FrameBuffer {
            width,
            height,
            rgba: slice.to_vec(),
        },
    });
}

unsafe extern "C" fn cb_on_title_change(user_data: *mut c_void, title_utf8: *const c_char) {
    let Some(ctx) = (unsafe { with_ctx(user_data) }) else {
        return;
    };
    let _ = ctx.tx.force_send(ViewEvent::TitleChanged {
        view_id: ctx.view_id,
        title: unsafe { cstr_to_string(title_utf8) },
    });
}

unsafe extern "C" fn cb_on_url_change(user_data: *mut c_void, url_utf8: *const c_char) {
    let Some(ctx) = (unsafe { with_ctx(user_data) }) else {
        return;
    };
    let _ = ctx.tx.force_send(ViewEvent::UrlChanged {
        view_id: ctx.view_id,
        url: unsafe { cstr_to_string(url_utf8) },
    });
}

unsafe extern "C" fn cb_on_loading_state_change(user_data: *mut c_void, is_loading: bool) {
    let Some(ctx) = (unsafe { with_ctx(user_data) }) else {
        return;
    };
    let _ = ctx.tx.force_send(ViewEvent::LoadingChanged {
        view_id: ctx.view_id,
        is_loading,
    });
}

unsafe extern "C" fn cb_on_load_finish(user_data: *mut c_void, url_utf8: *const c_char) {
    let Some(ctx) = (unsafe { with_ctx(user_data) }) else {
        return;
    };
    let _ = ctx.tx.force_send(ViewEvent::LoadFinished {
        view_id: ctx.view_id,
        url: unsafe { cstr_to_string(url_utf8) },
    });
}

unsafe extern "C" fn cb_on_link_hover(user_data: *mut c_void, url_utf8: *const c_char) {
    let Some(ctx) = (unsafe { with_ctx(user_data) }) else {
        return;
    };
    let _ = ctx.tx.force_send(ViewEvent::LinkHovered {
        view_id: ctx.view_id,
        url: Some(unsafe { cstr_to_string(url_utf8) }),
    });
}

unsafe extern "C" fn cb_on_link_unhover(user_data: *mut c_void) {
    let Some(ctx) = (unsafe { with_ctx(user_data) }) else {
        return;
    };
    let _ = ctx.tx.force_send(ViewEvent::LinkHovered {
        view_id: ctx.view_id,
        url: None,
    });
}

unsafe extern "C" fn cb_on_find_in_page(
    user_data: *mut c_void,
    current_match: usize,
    total_matches: usize,
    has_total: bool,
) {
    let Some(ctx) = (unsafe { with_ctx(user_data) }) else {
        return;
    };
    let _ = ctx.tx.force_send(ViewEvent::FindResult {
        view_id: ctx.view_id,
        current: current_match,
        total: has_total.then_some(total_matches),
    });
}

unsafe extern "C" fn cb_on_background_color(user_data: *mut c_void, r: u8, g: u8, b: u8, _a: u8) {
    let Some(ctx) = (unsafe { with_ctx(user_data) }) else {
        return;
    };
    let _ = ctx.tx.force_send(ViewEvent::BackgroundColor {
        view_id: ctx.view_id,
        rgb: [r, g, b],
    });
}

unsafe extern "C" fn cb_on_nav_state(
    user_data: *mut c_void,
    can_go_back: bool,
    can_go_forward: bool,
) {
    let Some(ctx) = (unsafe { with_ctx(user_data) }) else {
        return;
    };
    let _ = ctx.tx.force_send(ViewEvent::NavState {
        view_id: ctx.view_id,
        can_go_back,
        can_go_forward,
    });
}

unsafe extern "C" fn cb_on_favicon(
    user_data: *mut c_void,
    rgba: *const u8,
    width: u32,
    height: u32,
) {
    let Some(ctx) = (unsafe { with_ctx(user_data) }) else {
        return;
    };
    if rgba.is_null() || width == 0 || height == 0 {
        return;
    }
    let byte_len = width.saturating_mul(height).saturating_mul(4) as usize;
    let slice = unsafe { std::slice::from_raw_parts(rgba, byte_len) };
    let _ = ctx.tx.force_send(ViewEvent::Favicon {
        view_id: ctx.view_id,
        frame: FrameBuffer {
            width,
            height,
            rgba: slice.to_vec(),
        },
    });
}

unsafe extern "C" fn cb_on_cursor_change(user_data: *mut c_void, cursor_kind: u8) {
    let Some(ctx) = (unsafe { with_ctx(user_data) }) else {
        return;
    };
    let _ = ctx.tx.force_send(ViewEvent::CursorChanged {
        view_id: ctx.view_id,
        cursor: CursorKind::from(cursor_kind),
    });
}

unsafe extern "C" fn cb_on_audibility(user_data: *mut c_void, is_audible: bool) {
    let Some(ctx) = (unsafe { with_ctx(user_data) }) else {
        return;
    };
    let _ = ctx.tx.force_send(ViewEvent::AudibilityChanged {
        view_id: ctx.view_id,
        is_audible,
    });
}

unsafe extern "C" fn cb_on_crash(user_data: *mut c_void, failed_url_utf8: *const c_char) {
    let Some(ctx) = (unsafe { with_ctx(user_data) }) else {
        return;
    };
    let _ = ctx.tx.force_send(ViewEvent::Crashed {
        view_id: ctx.view_id,
        failed_url: unsafe { cstr_to_string(failed_url_utf8) },
    });
}

unsafe extern "C" fn cb_on_clipboard_write(user_data: *mut c_void, text_utf8: *const c_char) {
    let Some(ctx) = (unsafe { with_ctx(user_data) }) else {
        return;
    };
    let _ = ctx.tx.force_send(ViewEvent::ClipboardWrite {
        view_id: ctx.view_id,
        text: unsafe { cstr_to_string(text_utf8) },
    });
}
