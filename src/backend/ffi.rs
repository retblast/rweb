use std::ffi::{c_char, c_void};

#[repr(C)]
pub struct RwebEngine {
    _private: [u8; 0],
}

#[repr(C)]
pub struct RwebView {
    _private: [u8; 0],
}

#[repr(C)]
pub struct RwebViewCallbacks {
    pub user_data: *mut c_void,
    pub on_frame: Option<
        unsafe extern "C" fn(
            user_data: *mut c_void,
            rgba: *const u8,
            width: u32,
            height: u32,
            stride: u32,
        ),
    >,
    pub on_title_change:
        Option<unsafe extern "C" fn(user_data: *mut c_void, title_utf8: *const c_char)>,
    pub on_url_change:
        Option<unsafe extern "C" fn(user_data: *mut c_void, url_utf8: *const c_char)>,
    pub on_loading_state_change:
        Option<unsafe extern "C" fn(user_data: *mut c_void, is_loading: bool)>,
    pub on_load_finish:
        Option<unsafe extern "C" fn(user_data: *mut c_void, url_utf8: *const c_char)>,
    pub on_link_hover:
        Option<unsafe extern "C" fn(user_data: *mut c_void, url_utf8: *const c_char)>,
    pub on_link_unhover: Option<unsafe extern "C" fn(user_data: *mut c_void)>,
    pub on_find_in_page: Option<
        unsafe extern "C" fn(
            user_data: *mut c_void,
            current_match: usize,
            total_matches: usize,
            has_total: bool,
        ),
    >,
    pub on_background_color:
        Option<unsafe extern "C" fn(user_data: *mut c_void, r: u8, g: u8, b: u8, a: u8)>,
    pub on_nav_state: Option<
        unsafe extern "C" fn(user_data: *mut c_void, can_go_back: bool, can_go_forward: bool),
    >,
    pub on_favicon: Option<
        unsafe extern "C" fn(user_data: *mut c_void, rgba: *const u8, width: u32, height: u32),
    >,
    pub on_cursor_change: Option<unsafe extern "C" fn(user_data: *mut c_void, cursor_kind: u8)>,
    pub on_audibility: Option<unsafe extern "C" fn(user_data: *mut c_void, is_audible: bool)>,
    pub on_crash:
        Option<unsafe extern "C" fn(user_data: *mut c_void, failed_url_utf8: *const c_char)>,
    pub on_clipboard_write:
        Option<unsafe extern "C" fn(user_data: *mut c_void, text_utf8: *const c_char)>,
}

unsafe extern "C" {
    pub fn rweb_engine_create(
        ladybird_prefix: *const c_char,
        error_out: *mut *const c_char,
    ) -> *mut RwebEngine;
    pub fn rweb_engine_destroy(engine: *mut RwebEngine);
    pub fn rweb_engine_pump_events(engine: *mut RwebEngine, wait_for_events: u32);
    pub fn rweb_engine_quit(engine: *mut RwebEngine);

    pub fn rweb_view_create(
        engine: *mut RwebEngine,
        width: u32,
        height: u32,
        dpr: f64,
        is_private: bool,
        callbacks: RwebViewCallbacks,
    ) -> *mut RwebView;
    pub fn rweb_view_destroy(view: *mut RwebView);

    pub fn rweb_view_load_url(view: *mut RwebView, url_utf8: *const c_char);
    pub fn rweb_view_load_html(view: *mut RwebView, html_utf8: *const c_char);
    pub fn rweb_view_reload(view: *mut RwebView, bypass_cache: bool);
    pub fn rweb_view_stop(view: *mut RwebView);
    pub fn rweb_view_go_back(view: *mut RwebView);
    pub fn rweb_view_go_forward(view: *mut RwebView);

    pub fn rweb_view_resize(view: *mut RwebView, width: u32, height: u32, dpr: f64);
    pub fn rweb_view_set_visible(view: *mut RwebView, visible: bool);
    pub fn rweb_view_set_zoom(view: *mut RwebView, zoom_level: f64);
    pub fn rweb_view_reset_zoom(view: *mut RwebView);
    pub fn rweb_view_toggle_mute(view: *mut RwebView);

    pub fn rweb_view_select_all(view: *mut RwebView);
    pub fn rweb_view_request_copy(view: *mut RwebView);
    pub fn rweb_view_request_cut(view: *mut RwebView);
    pub fn rweb_view_paste_text(view: *mut RwebView, text_utf8: *const c_char);

    pub fn rweb_view_mouse_event(
        view: *mut RwebView,
        event_type: u8,
        x: i32,
        y: i32,
        button: u32,
        buttons: u32,
        modifiers: u32,
        click_count: i32,
    );

    pub fn rweb_view_wheel_event(
        view: *mut RwebView,
        x: i32,
        y: i32,
        delta_x: f64,
        delta_y: f64,
        precise: bool,
        modifiers: u32,
    );

    pub fn rweb_view_key_event(
        view: *mut RwebView,
        is_key_down: bool,
        key_code: u32,
        modifiers: u32,
        code_point: u32,
        repeat: bool,
    );

    pub fn rweb_view_find_in_page(view: *mut RwebView, query_utf8: *const c_char);
    pub fn rweb_view_find_next(view: *mut RwebView);
    pub fn rweb_view_find_prev(view: *mut RwebView);
    pub fn rweb_view_find_end(view: *mut RwebView);
}
