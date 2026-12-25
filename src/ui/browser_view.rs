use crate::{
    backend::{
        CursorKind, EngineHandle, FrameBuffer, MouseButton as LMouseButton, MouseEventType,
        ViewCommand, ViewEvent, ViewId,
    },
    startpage::{self, NEWTAB_URL},
    store::{BrowserData, DataStore, SavedTab},
    theme::Theme,
    ui::{
        keys,
        palette::{self, PaletteAction},
    },
};
use gpui::{
    AnyElement, ClipboardItem, Context, CursorStyle, Entity, FocusHandle, Focusable,
    InteractiveElement, IntoElement, KeyDownEvent, KeyUpEvent, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, Render, RenderImage, ScrollDelta, ScrollEvent, SharedString,
    Window, canvas, div, img, prelude::*, px,
};
use image::{Frame, RgbaImage};
use meniscus_core::theme::{SurfaceTag, Tokens};
use meniscus_ui::{
    button, compositor, controls,
    icons::{self, IconName},
    level, materials, tab,
    text_input::{Input, InputEvent, InputState},
    toast::{ToastData, toast_card},
    widget,
};
use smallvec::smallvec;
use std::{
    cell::Cell,
    rc::Rc,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

struct TabState {
    id: ViewId,
    url: String,
    title: String,
    is_private: bool,
    is_loading: bool,
    is_audible: bool,
    is_muted: bool,
    can_go_back: bool,
    can_go_forward: bool,
    crashed_url: Option<String>,
    zoom: f64,
    cursor: CursorKind,
    hover_link: Option<String>,
    bg_rgb: [u8; 3],
    favicon: Option<Arc<RenderImage>>,
    frame: Option<Arc<RenderImage>>,
    frame_size: (u32, u32),
}

impl TabState {
    fn new(id: ViewId, url: String, is_private: bool, zoom: f64) -> Self {
        let title = if url == NEWTAB_URL {
            "New Tab".to_owned()
        } else {
            url.clone()
        };
        Self {
            id,
            url,
            title,
            is_private,
            is_loading: false,
            is_audible: false,
            is_muted: false,
            can_go_back: false,
            can_go_forward: false,
            crashed_url: None,
            zoom,
            cursor: CursorKind::Arrow,
            hover_link: None,
            bg_rgb: [15, 22, 28],
            favicon: None,
            frame: None,
            frame_size: (0, 0),
        }
    }

    fn display_title(&self) -> String {
        if self.title.is_empty() {
            if self.url == NEWTAB_URL {
                "New Tab".to_owned()
            } else {
                self.url.clone()
            }
        } else {
            self.title.clone()
        }
    }

    fn is_secure(&self) -> bool {
        self.url.starts_with("https://") || self.url == NEWTAB_URL
    }
}

struct ToastBanner {
    data: ToastData,
    expires_at: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum DrawerTab {
    Bookmarks,
    History,
}

pub struct BrowserView {
    engine: Arc<EngineHandle>,
    store: Option<Arc<DataStore>>,
    data: BrowserData,
    tabs: Vec<TabState>,
    active_tab: usize,
    split_tab: Option<usize>,
    next_view_id: ViewId,
    omnibox: Entity<InputState>,
    find_input: Entity<InputState>,
    library_filter: Entity<InputState>,
    palette_input: Entity<InputState>,
    viewport_focus: FocusHandle,
    viewport_origin: Rc<Cell<(f32, f32)>>,
    viewport_size: Rc<Cell<(u32, u32)>>,
    last_sent_size: (u32, u32),
    find_open: bool,
    find_status: String,
    drawer_open: bool,
    drawer_tab: DrawerTab,
    palette_open: bool,
    site_info_open: bool,
    context_menu_pos: Option<(f32, f32)>,
    pending_window_title: Option<String>,
    toast: Option<ToastBanner>,
}

impl Focusable for BrowserView {
    fn focus_handle(&self, _cx: &gpui::App) -> FocusHandle {
        self.viewport_focus.clone()
    }
}

impl BrowserView {
    pub fn new(
        engine: Arc<EngineHandle>,
        store: Option<DataStore>,
        data: BrowserData,
        initial_urls: Vec<String>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let omnibox = cx.new(|cx| {
            let mut input = InputState::new(window, cx).default_value(NEWTAB_URL);
            input.set_placeholder("Search or enter address", window, cx);
            input
        });
        let find_input = cx.new(|cx| {
            let mut input = InputState::new(window, cx);
            input.set_placeholder("Find in page", window, cx);
            input
        });
        let library_filter = cx.new(|cx| {
            let mut input = InputState::new(window, cx);
            input.set_placeholder("Filter library...", window, cx);
            input
        });
        let palette_input = cx.new(|cx| {
            let mut input = InputState::new(window, cx);
            input.set_placeholder("Jump to tab, bookmark, history, or command...", window, cx);
            input
        });

        let restore_tabs = initial_urls.is_empty() && !data.session.tabs.is_empty();
        let initial_active = if restore_tabs {
            data.session.active_tab
        } else {
            0
        };
        let urls = if !initial_urls.is_empty() {
            initial_urls
        } else if restore_tabs {
            data.session.tabs.iter().map(|t| t.url.clone()).collect()
        } else {
            vec![NEWTAB_URL.to_owned()]
        };

        let mut view = Self {
            engine: engine.clone(),
            store: store.map(Arc::new),
            data,
            tabs: Vec::new(),
            active_tab: 0,
            split_tab: None,
            next_view_id: 1,
            omnibox,
            find_input: find_input.clone(),
            library_filter: library_filter.clone(),
            palette_input: palette_input.clone(),
            viewport_focus: cx.focus_handle(),
            viewport_origin: Rc::new(Cell::new((0., 116.))),
            viewport_size: Rc::new(Cell::new((1256, 680))),
            last_sent_size: (1256, 680),
            find_open: false,
            find_status: String::new(),
            drawer_open: false,
            drawer_tab: DrawerTab::Bookmarks,
            palette_open: false,
            site_info_open: false,
            context_menu_pos: None,
            pending_window_title: None,
            toast: None,
        };

        for url in urls {
            let resolved = startpage::resolve_input(&url);
            view.create_tab_internal(resolved, false, false, window, cx);
        }
        view.active_tab = initial_active.min(view.tabs.len().saturating_sub(1));
        view.update_tab_visibility();
        view.sync_omnibox_from_active(window, cx);
        view.queue_window_title();

        cx.subscribe(&find_input, |this, entity, event: &InputEvent, cx| {
            if *event == InputEvent::Change && this.find_open {
                let query = entity.read(cx).value().to_string();
                if let Some(view_id) = this.active_tab_ref().map(|t| t.id) {
                    if query.is_empty() {
                        this.find_status.clear();
                        let _ = this.engine.send(ViewCommand::FindEnd { view_id });
                    } else {
                        let _ = this.engine.send(ViewCommand::Find { view_id, query });
                    }
                    cx.notify();
                }
            }
        })
        .detach();

        cx.subscribe(&library_filter, |_, _, event: &InputEvent, cx| {
            if *event == InputEvent::Change {
                cx.notify();
            }
        })
        .detach();

        cx.subscribe(&palette_input, |_, _, event: &InputEvent, cx| {
            if *event == InputEvent::Change {
                cx.notify();
            }
        })
        .detach();

        let rx = engine.events();
        let weak = cx.weak_entity();
        cx.spawn(async move |_, cx| {
            while let Ok(event) = rx.recv().await {
                let keep = weak
                    .update(cx, |this, cx| {
                        this.handle_engine_event(event, cx);
                    })
                    .is_ok();
                if !keep {
                    break;
                }
            }
        })
        .detach();

        view
    }

    fn tokens(&self, _window: &Window, cx: &gpui::App) -> Tokens {
        let sys_reduce = cx.reduce_motion();
        cx.global::<Theme>().tokens(sys_reduce)
    }

    fn active_tab_ref(&self) -> Option<&TabState> {
        self.tabs.get(self.active_tab)
    }

    fn active_tab_mut(&mut self) -> Option<&mut TabState> {
        self.tabs.get_mut(self.active_tab)
    }

    fn queue_window_title(&mut self) {
        let title = self
            .active_tab_ref()
            .map(TabState::display_title)
            .unwrap_or_else(|| "rweb".to_owned());
        self.pending_window_title = Some(format!("{title} — rweb"));
    }

    fn show_toast(
        &mut self,
        title: impl Into<String>,
        body: impl Into<String>,
        cx: &mut Context<Self>,
    ) {
        let data = ToastData {
            app: "rweb".into(),
            summary: title.into(),
            body: body.into(),
            actions: Vec::new(),
        };
        self.toast = Some(ToastBanner {
            data,
            expires_at: Instant::now() + Duration::from_secs(3),
        });
        let weak = cx.weak_entity();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |_, cx| {
            executor.timer(Duration::from_millis(3100)).await;
            let _ = weak.update(cx, |this, cx| {
                if let Some(banner) = &this.toast
                    && Instant::now() >= banner.expires_at
                {
                    this.toast = None;
                    cx.notify();
                }
            });
        })
        .detach();
        cx.notify();
    }

    fn persist_data(&mut self) {
        let session_tabs: Vec<SavedTab> = self
            .tabs
            .iter()
            .filter(|t| !t.is_private)
            .map(|t| SavedTab {
                url: t.url.clone(),
                title: t.display_title(),
            })
            .collect();
        self.data.set_session(session_tabs, self.active_tab);

        let Some(store) = self.store.clone() else {
            return;
        };
        let snapshot = self.data.clone();
        if let Err(err) = thread::Builder::new()
            .name("rweb-save-data".into())
            .spawn(move || {
                if let Err(err) = store.save(&snapshot) {
                    log::warn!("failed to save browser data: {err}");
                }
            })
        {
            log::warn!("failed to spawn persistence thread: {err}");
        }
    }

    fn update_tab_visibility(&self) {
        for (index, tab) in self.tabs.iter().enumerate() {
            let visible = index == self.active_tab || self.split_tab == Some(index);
            let _ = self.engine.send(ViewCommand::SetVisible {
                view_id: tab.id,
                visible,
            });
        }
    }

    fn create_tab_internal(
        &mut self,
        url: String,
        is_private: bool,
        switch_to: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let view_id = self.next_view_id;
        self.next_view_id += 1;
        let (w, h) = self.viewport_size.get();
        let dpr = f64::from(window.scale_factor());

        if let Err(err) = self.engine.send(ViewCommand::CreateView {
            view_id,
            width: w.max(320),
            height: h.max(240),
            dpr,
            is_private,
        }) {
            self.show_toast("Engine Error", err.to_string(), cx);
            return;
        }

        let zoom = self.data.host_zoom(&url);
        let tab = TabState::new(view_id, url.clone(), is_private, zoom);
        self.tabs.push(tab);
        if (zoom - 1.0).abs() > 0.01 {
            let _ = self.engine.send(ViewCommand::SetZoom { view_id, zoom });
        }
        if switch_to {
            self.active_tab = self.tabs.len().saturating_sub(1);
        }
        self.load_in_view(view_id, &url, cx);
        self.update_tab_visibility();
        self.sync_omnibox_from_active(window, cx);
        self.queue_window_title();
        self.persist_data();
        cx.notify();
    }

    fn close_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index >= self.tabs.len() {
            return;
        }
        let removed = self.tabs.remove(index);
        let _ = self.engine.send(ViewCommand::DestroyView {
            view_id: removed.id,
        });

        if self.split_tab == Some(index) {
            self.split_tab = None;
        } else if let Some(split) = self.split_tab
            && index < split
        {
            self.split_tab = Some(split.saturating_sub(1));
        }

        if self.tabs.is_empty() {
            self.create_tab_internal(NEWTAB_URL.to_owned(), false, true, window, cx);
        } else if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len() - 1;
        } else if index < self.active_tab {
            self.active_tab = self.active_tab.saturating_sub(1);
        }
        self.update_tab_visibility();
        self.sync_omnibox_from_active(window, cx);
        self.queue_window_title();
        self.persist_data();
        cx.notify();
    }

    fn switch_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index < self.tabs.len() && self.active_tab != index {
            self.active_tab = index;
            self.context_menu_pos = None;
            self.site_info_open = false;
            self.update_tab_visibility();
            self.sync_omnibox_from_active(window, cx);
            self.queue_window_title();
            self.persist_data();
            cx.notify();
        }
    }

    fn toggle_split_view(&mut self, cx: &mut Context<Self>) {
        if self.split_tab.is_some() {
            self.split_tab = None;
        } else if self.tabs.len() > 1 {
            let other = (self.active_tab + 1) % self.tabs.len();
            self.split_tab = Some(other);
        } else {
            self.show_toast("Split View", "Open another tab first (Ctrl+T)", cx);
            return;
        }
        self.update_tab_visibility();
        cx.notify();
    }

    fn sync_omnibox_from_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.active_tab_ref() else {
            return;
        };
        let url = tab.url.clone();
        self.omnibox.update(cx, |input, cx| {
            input.set_value(url, window, cx);
        });
    }

    fn load_in_view(&self, view_id: ViewId, raw_url: &str, cx: &gpui::App) {
        let resolved = startpage::resolve_input(raw_url);
        let cmd = if resolved == NEWTAB_URL {
            let accent = cx.global::<Theme>().accent_hex();
            ViewCommand::LoadHtml {
                view_id,
                html: startpage::newtab_html(&accent),
            }
        } else {
            ViewCommand::LoadUrl {
                view_id,
                url: resolved,
            }
        };
        if let Err(err) = self.engine.send(cmd) {
            log::error!("failed to send navigation command: {err}");
        }
    }

    fn navigate_active(&mut self, raw_input: &str, window: &mut Window, cx: &mut Context<Self>) {
        let resolved = startpage::resolve_input(raw_input);
        let zoom = self.data.host_zoom(&resolved);
        let Some(tab) = self.active_tab_mut() else {
            return;
        };
        let view_id = tab.id;
        tab.url = resolved.clone();
        tab.crashed_url = None;
        tab.zoom = zoom;
        if resolved == NEWTAB_URL {
            tab.title = "New Tab".to_owned();
        }
        self.load_in_view(view_id, &resolved, cx);
        let _ = self.engine.send(ViewCommand::SetZoom { view_id, zoom });
        self.omnibox.update(cx, |input, cx| {
            input.set_value(resolved, window, cx);
        });
        self.queue_window_title();
        self.persist_data();
        window.focus(&self.viewport_focus, cx);
        cx.notify();
    }

    fn set_active_zoom(&mut self, zoom: f64, cx: &mut Context<Self>) {
        let clamped = zoom.clamp(0.5, 3.0);
        let engine = self.engine.clone();
        let Some(tab) = self.active_tab_mut() else {
            return;
        };
        tab.zoom = clamped;
        let view_id = tab.id;
        let url = tab.url.clone();
        let _ = engine.send(ViewCommand::SetZoom {
            view_id,
            zoom: clamped,
        });
        self.data.set_host_zoom(&url, clamped);
        self.persist_data();
        cx.notify();
    }

    fn handle_engine_event(&mut self, event: ViewEvent, cx: &mut Context<Self>) {
        match event {
            ViewEvent::Frame { view_id, frame } => {
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == view_id) {
                    tab.frame_size = (frame.width, frame.height);
                    tab.frame = build_render_image(frame);
                    cx.notify();
                }
            }
            ViewEvent::TitleChanged { view_id, title } => {
                let is_active = self.active_tab_ref().is_some_and(|t| t.id == view_id);
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == view_id) {
                    tab.title = title;
                    if is_active {
                        self.queue_window_title();
                    }
                    cx.notify();
                }
            }
            ViewEvent::UrlChanged { view_id, url } => {
                let is_active = self.active_tab_ref().is_some_and(|t| t.id == view_id);
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == view_id)
                    && !url.starts_with("data:")
                    && !url.is_empty()
                {
                    tab.url = url;
                    tab.crashed_url = None;
                    if is_active {
                        self.persist_data();
                        cx.notify();
                    }
                }
            }
            ViewEvent::LoadingChanged {
                view_id,
                is_loading,
            } => {
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == view_id) {
                    tab.is_loading = is_loading;
                    cx.notify();
                }
            }
            ViewEvent::LoadFinished { view_id, url } => {
                let mut record = None;
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == view_id) {
                    tab.is_loading = false;
                    let title = tab.display_title();
                    if !url.starts_with("data:") && !url.is_empty() {
                        tab.url = url.clone();
                        if !tab.is_private {
                            record = Some((url, title));
                        }
                    }
                }
                if let Some((url, title)) = record {
                    self.data.record_visit(url, title);
                    self.persist_data();
                }
                cx.notify();
            }
            ViewEvent::LinkHovered { view_id, url } => {
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == view_id) {
                    tab.hover_link = url;
                    cx.notify();
                }
            }
            ViewEvent::FindResult {
                view_id,
                current,
                total,
            } => {
                if self.active_tab_ref().is_some_and(|t| t.id == view_id) {
                    self.find_status = match total {
                        Some(0) => "0/0".to_owned(),
                        Some(t) => format!("{}/{}", current + 1, t),
                        None => format!("{}", current + 1),
                    };
                    cx.notify();
                }
            }
            ViewEvent::BackgroundColor { view_id, rgb } => {
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == view_id) {
                    tab.bg_rgb = rgb;
                    cx.notify();
                }
            }
            ViewEvent::NavState {
                view_id,
                can_go_back,
                can_go_forward,
            } => {
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == view_id) {
                    tab.can_go_back = can_go_back;
                    tab.can_go_forward = can_go_forward;
                    cx.notify();
                }
            }
            ViewEvent::Favicon { view_id, frame } => {
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == view_id) {
                    tab.favicon = build_render_image(frame);
                    cx.notify();
                }
            }
            ViewEvent::CursorChanged { view_id, cursor } => {
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == view_id) {
                    tab.cursor = cursor;
                    cx.notify();
                }
            }
            ViewEvent::AudibilityChanged {
                view_id,
                is_audible,
            } => {
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == view_id) {
                    tab.is_audible = is_audible;
                    cx.notify();
                }
            }
            ViewEvent::Crashed {
                view_id,
                failed_url,
            } => {
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == view_id) {
                    tab.crashed_url = Some(failed_url);
                    tab.is_loading = false;
                    cx.notify();
                }
            }
            ViewEvent::ClipboardWrite { text, .. } => {
                cx.write_to_clipboard(ClipboardItem::new_string(text));
            }
            ViewEvent::EngineError(msg) => {
                self.show_toast("Ladybird Error", msg, cx);
            }
        }
    }

    fn toggle_bookmark(&mut self, cx: &mut Context<Self>) {
        let Some(tab) = self.active_tab_ref() else {
            return;
        };
        let url = tab.url.clone();
        let title = tab.display_title();
        let added = self.data.toggle_bookmark(&url, &title);
        self.persist_data();
        if added {
            self.show_toast("Bookmark saved", title, cx);
        } else {
            self.show_toast("Bookmark removed", title, cx);
        }
    }

    fn execute_palette_action(
        &mut self,
        action: PaletteAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.palette_open = false;
        self.palette_input.update(cx, |input, cx| {
            input.set_value("", window, cx);
        });
        match action {
            PaletteAction::SwitchTab(idx) => self.switch_tab(idx, window, cx),
            PaletteAction::Navigate(url) => self.navigate_active(&url, window, cx),
            PaletteAction::NewTab => {
                self.create_tab_internal(NEWTAB_URL.to_owned(), false, true, window, cx);
            }
            PaletteAction::NewPrivateTab => {
                self.create_tab_internal(NEWTAB_URL.to_owned(), true, true, window, cx);
            }
            PaletteAction::ToggleSplitView => self.toggle_split_view(cx),
            PaletteAction::ToggleBookmarksBar => {
                self.data.show_bookmarks_bar = !self.data.show_bookmarks_bar;
                self.persist_data();
                cx.notify();
            }
            PaletteAction::ClearHistory => {
                self.data.clear_history();
                self.persist_data();
                self.show_toast("History cleared", "Removed all saved visits", cx);
            }
        }
        window.focus(&self.viewport_focus, cx);
    }

    fn handle_global_keydown(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mods = &event.keystroke.modifiers;
        let key = event.keystroke.key.as_str();
        let omnibox_focused = self.omnibox.read(cx).focus_handle(cx).is_focused(window);
        let find_focused = self.find_input.read(cx).focus_handle(cx).is_focused(window);
        let library_focused = self
            .library_filter
            .read(cx)
            .focus_handle(cx)
            .is_focused(window);
        let palette_focused = self
            .palette_input
            .read(cx)
            .focus_handle(cx)
            .is_focused(window);
        let input_focused = omnibox_focused || find_focused || library_focused || palette_focused;

        if mods.control && key.eq_ignore_ascii_case("k")
            || mods.control && mods.shift && key.eq_ignore_ascii_case("a")
        {
            self.palette_open = !self.palette_open;
            if self.palette_open {
                let focus = self.palette_input.read(cx).focus_handle(cx);
                window.focus(&focus, cx);
            } else {
                window.focus(&self.viewport_focus, cx);
            }
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if mods.control && key.eq_ignore_ascii_case("l")
            || mods.alt && key.eq_ignore_ascii_case("d")
        {
            let focus = self.omnibox.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
            cx.stop_propagation();
            return;
        }
        if mods.control && mods.shift && key.eq_ignore_ascii_case("n") {
            self.create_tab_internal(NEWTAB_URL.to_owned(), true, true, window, cx);
            let focus = self.omnibox.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
            cx.stop_propagation();
            return;
        }
        if mods.control && key.eq_ignore_ascii_case("t") {
            self.create_tab_internal(NEWTAB_URL.to_owned(), false, true, window, cx);
            let focus = self.omnibox.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
            cx.stop_propagation();
            return;
        }
        if mods.control && key.eq_ignore_ascii_case("w") {
            self.close_tab(self.active_tab, window, cx);
            cx.stop_propagation();
            return;
        }
        if mods.control && mods.shift && key.eq_ignore_ascii_case("b") {
            self.data.show_bookmarks_bar = !self.data.show_bookmarks_bar;
            self.persist_data();
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if mods.control && key == "\\" {
            self.toggle_split_view(cx);
            cx.stop_propagation();
            return;
        }
        if (mods.control && key.eq_ignore_ascii_case("r")) || key.eq_ignore_ascii_case("f5") {
            if let Some(tab) = self.active_tab_ref() {
                let _ = self.engine.send(ViewCommand::Reload {
                    view_id: tab.id,
                    bypass_cache: mods.shift,
                });
            }
            cx.stop_propagation();
            return;
        }
        if mods.alt && key.eq_ignore_ascii_case("left") {
            if let Some(tab) = self.active_tab_ref()
                && tab.can_go_back
            {
                let _ = self.engine.send(ViewCommand::GoBack { view_id: tab.id });
            }
            cx.stop_propagation();
            return;
        }
        if mods.alt && key.eq_ignore_ascii_case("right") {
            if let Some(tab) = self.active_tab_ref()
                && tab.can_go_forward
            {
                let _ = self.engine.send(ViewCommand::GoForward { view_id: tab.id });
            }
            cx.stop_propagation();
            return;
        }
        if mods.control && key.eq_ignore_ascii_case("tab") {
            if !self.tabs.is_empty() {
                let next = if mods.shift {
                    (self.active_tab + self.tabs.len() - 1) % self.tabs.len()
                } else {
                    (self.active_tab + 1) % self.tabs.len()
                };
                self.switch_tab(next, window, cx);
            }
            cx.stop_propagation();
            return;
        }
        if mods.control && (key == "=" || key == "+") {
            let next = self.active_tab_ref().map_or(1.1, |t| t.zoom + 0.1);
            self.set_active_zoom(next, cx);
            cx.stop_propagation();
            return;
        }
        if mods.control && key == "-" {
            let next = self.active_tab_ref().map_or(0.9, |t| t.zoom - 0.1);
            self.set_active_zoom(next, cx);
            cx.stop_propagation();
            return;
        }
        if mods.control && key == "0" {
            self.set_active_zoom(1.0, cx);
            cx.stop_propagation();
            return;
        }
        if mods.control && key.eq_ignore_ascii_case("f") {
            self.find_open = true;
            let focus = self.find_input.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if mods.control && key.eq_ignore_ascii_case("d") {
            self.toggle_bookmark(cx);
            cx.stop_propagation();
            return;
        }
        if mods.control && key.eq_ignore_ascii_case("h") {
            self.drawer_open = !self.drawer_open;
            cx.notify();
            cx.stop_propagation();
            return;
        }
        if key.eq_ignore_ascii_case("escape") {
            if self.palette_open {
                self.palette_open = false;
                window.focus(&self.viewport_focus, cx);
                cx.notify();
                cx.stop_propagation();
                return;
            }
            if self.context_menu_pos.is_some() {
                self.context_menu_pos = None;
                cx.notify();
                cx.stop_propagation();
                return;
            }
            if self.site_info_open {
                self.site_info_open = false;
                cx.notify();
                cx.stop_propagation();
                return;
            }
            if self.find_open {
                self.find_open = false;
                self.find_status.clear();
                if let Some(tab) = self.active_tab_ref() {
                    let _ = self.engine.send(ViewCommand::FindEnd { view_id: tab.id });
                }
                window.focus(&self.viewport_focus, cx);
                cx.notify();
                cx.stop_propagation();
                return;
            }
            if self.drawer_open {
                self.drawer_open = false;
                cx.notify();
                cx.stop_propagation();
                return;
            }
            if omnibox_focused {
                self.sync_omnibox_from_active(window, cx);
                window.focus(&self.viewport_focus, cx);
                cx.stop_propagation();
                return;
            }
            if let Some(tab) = self.active_tab_ref()
                && tab.is_loading
            {
                let _ = self.engine.send(ViewCommand::Stop { view_id: tab.id });
                cx.stop_propagation();
                return;
            }
        }

        if omnibox_focused
            && (key.eq_ignore_ascii_case("enter") || key.eq_ignore_ascii_case("return"))
        {
            let query = self.omnibox.read(cx).value().to_string();
            self.navigate_active(&query, window, cx);
            cx.stop_propagation();
            return;
        }

        if find_focused && (key.eq_ignore_ascii_case("enter") || key.eq_ignore_ascii_case("return"))
        {
            let query = self.find_input.read(cx).value().to_string();
            if let Some(tab) = self.active_tab_ref() {
                if mods.shift {
                    let _ = self.engine.send(ViewCommand::FindPrev { view_id: tab.id });
                } else {
                    let _ = self.engine.send(ViewCommand::Find {
                        view_id: tab.id,
                        query,
                    });
                }
            }
            cx.stop_propagation();
            return;
        }

        if palette_focused
            && (key.eq_ignore_ascii_case("enter") || key.eq_ignore_ascii_case("return"))
        {
            let query = self.palette_input.read(cx).value().to_string();
            let tab_entries: Vec<(String, String, bool)> = self
                .tabs
                .iter()
                .map(|t| (t.display_title(), t.url.clone(), t.is_private))
                .collect();
            if let Some(first) = palette::build_palette_items(&query, &tab_entries, &self.data)
                .into_iter()
                .next()
            {
                self.execute_palette_action(first.action, window, cx);
            }
            cx.stop_propagation();
            return;
        }

        if !input_focused && let Some(tab) = self.active_tab_ref() {
            if mods.control && key.eq_ignore_ascii_case("c") {
                let _ = self
                    .engine
                    .send(ViewCommand::CopySelection { view_id: tab.id });
                cx.stop_propagation();
                return;
            }
            if mods.control && key.eq_ignore_ascii_case("x") {
                let _ = self
                    .engine
                    .send(ViewCommand::CutSelection { view_id: tab.id });
                cx.stop_propagation();
                return;
            }
            if mods.control && key.eq_ignore_ascii_case("a") {
                let _ = self.engine.send(ViewCommand::SelectAll { view_id: tab.id });
                cx.stop_propagation();
                return;
            }
            if mods.control && key.eq_ignore_ascii_case("v") {
                if let Some(item) = cx.read_from_clipboard()
                    && let Some(text) = item.text()
                {
                    let _ = self.engine.send(ViewCommand::PasteText {
                        view_id: tab.id,
                        text,
                    });
                }
                cx.stop_propagation();
                return;
            }

            let (code, cp) = keys::map_key_code(key);
            let mapped_mods = keys::map_modifiers(mods);
            let _ = self.engine.send(ViewCommand::Key {
                view_id: tab.id,
                is_key_down: true,
                key_code: code,
                modifiers: mapped_mods,
                code_point: cp,
                repeat: event.is_held,
            });
        }
    }

    fn handle_global_keyup(
        &mut self,
        event: &KeyUpEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let omnibox_focused = self.omnibox.read(cx).focus_handle(cx).is_focused(window);
        let find_focused = self.find_input.read(cx).focus_handle(cx).is_focused(window);
        let library_focused = self
            .library_filter
            .read(cx)
            .focus_handle(cx)
            .is_focused(window);
        let palette_focused = self
            .palette_input
            .read(cx)
            .focus_handle(cx)
            .is_focused(window);
        if omnibox_focused || find_focused || library_focused || palette_focused {
            return;
        }
        if let Some(tab) = self.active_tab_ref() {
            let (code, cp) = keys::map_key_code(event.keystroke.key.as_str());
            let mapped_mods = keys::map_modifiers(&event.keystroke.modifiers);
            let _ = self.engine.send(ViewCommand::Key {
                view_id: tab.id,
                is_key_down: false,
                key_code: code,
                modifiers: mapped_mods,
                code_point: cp,
                repeat: false,
            });
        }
    }

    fn forward_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if event.button == MouseButton::Right {
            let (ox, oy) = self.viewport_origin.get();
            self.context_menu_pos = Some((
                (f32::from(event.position.x) - ox).max(8.0),
                (f32::from(event.position.y) - oy).max(8.0),
            ));
            cx.notify();
            return;
        }
        self.context_menu_pos = None;
        self.site_info_open = false;
        window.focus(&self.viewport_focus, cx);
        let Some(tab) = self.active_tab_ref() else {
            return;
        };
        let (ox, oy) = self.viewport_origin.get();
        let dpr = window.scale_factor();
        let x = ((f32::from(event.position.x) - ox) * dpr) as i32;
        let y = ((f32::from(event.position.y) - oy) * dpr) as i32;
        let btn = match event.button {
            MouseButton::Left => LMouseButton::Primary,
            MouseButton::Right => LMouseButton::Secondary,
            MouseButton::Middle => LMouseButton::Middle,
            _ => LMouseButton::None,
        };
        let _ = self.engine.send(ViewCommand::Mouse {
            view_id: tab.id,
            event_type: MouseEventType::Down,
            x,
            y,
            button: btn,
            buttons: btn as u32,
            modifiers: keys::map_modifiers(&event.modifiers),
            click_count: event.click_count as i32,
        });
    }

    fn forward_mouse_up(
        &mut self,
        event: &MouseUpEvent,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.active_tab_ref() else {
            return;
        };
        let (ox, oy) = self.viewport_origin.get();
        let dpr = window.scale_factor();
        let x = ((f32::from(event.position.x) - ox) * dpr) as i32;
        let y = ((f32::from(event.position.y) - oy) * dpr) as i32;
        let btn = match event.button {
            MouseButton::Left => LMouseButton::Primary,
            MouseButton::Right => LMouseButton::Secondary,
            MouseButton::Middle => LMouseButton::Middle,
            _ => LMouseButton::None,
        };
        let _ = self.engine.send(ViewCommand::Mouse {
            view_id: tab.id,
            event_type: MouseEventType::Up,
            x,
            y,
            button: btn,
            buttons: 0,
            modifiers: keys::map_modifiers(&event.modifiers),
            click_count: event.click_count as i32,
        });
    }

    fn forward_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) {
        let Some(tab) = self.active_tab_ref() else {
            return;
        };
        let (ox, oy) = self.viewport_origin.get();
        let dpr = window.scale_factor();
        let x = ((f32::from(event.position.x) - ox) * dpr) as i32;
        let y = ((f32::from(event.position.y) - oy) * dpr) as i32;
        let buttons = match event.pressed_button {
            Some(MouseButton::Left) => LMouseButton::Primary as u32,
            Some(MouseButton::Right) => LMouseButton::Secondary as u32,
            Some(MouseButton::Middle) => LMouseButton::Middle as u32,
            _ => 0,
        };
        let _ = self.engine.send(ViewCommand::Mouse {
            view_id: tab.id,
            event_type: MouseEventType::Move,
            x,
            y,
            button: LMouseButton::None,
            buttons,
            modifiers: keys::map_modifiers(&event.modifiers),
            click_count: 0,
        });
    }

    fn forward_wheel(&mut self, event: &ScrollEvent, window: &mut Window, _cx: &mut Context<Self>) {
        let Some(tab) = self.active_tab_ref() else {
            return;
        };
        let (ox, oy) = self.viewport_origin.get();
        let dpr = window.scale_factor();
        let x = ((f32::from(event.position.x) - ox) * dpr) as i32;
        let y = ((f32::from(event.position.y) - oy) * dpr) as i32;
        let (dx, dy, precise) = match event.delta {
            ScrollDelta::Pixels(p) => (f64::from(f32::from(p.x)), f64::from(f32::from(p.y)), true),
            ScrollDelta::Lines(l) => (f64::from(l.x) * -40.0, f64::from(l.y) * -40.0, false),
        };
        let _ = self.engine.send(ViewCommand::Wheel {
            view_id: tab.id,
            x,
            y,
            delta_x: dx,
            delta_y: dy,
            precise,
            modifiers: keys::map_modifiers(&event.modifiers),
        });
    }

    fn render_chrome(
        &self,
        tokens: &Tokens,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (frost_bg, ink, muted) = materials::frost_palette(tokens);
        let accent = materials::to_rgba(tokens.accent);
        let edge = materials::to_rgba(tokens.meniscus().paper.edge);
        let active_tab_bg = materials::to_rgba(tokens.river_slate.face);
        let omnibox_focused = self.omnibox.read(cx).focus_handle(cx).is_focused(window);
        let active_url = self
            .active_tab_ref()
            .map(|t| t.url.clone())
            .unwrap_or_default();
        let is_loading = self.active_tab_ref().is_some_and(|t| t.is_loading);
        let is_secure = self.active_tab_ref().is_some_and(TabState::is_secure);
        let can_back = self.active_tab_ref().is_some_and(|t| t.can_go_back);
        let can_fwd = self.active_tab_ref().is_some_and(|t| t.can_go_forward);
        let is_bookmarked = self.data.is_bookmarked(&active_url);

        let mut tabs_row = div()
            .flex()
            .items_center()
            .gap(px(4.))
            .min_w_0()
            .overflow_hidden();

        for (index, tab_state) in self.tabs.iter().enumerate() {
            let selected = index == self.active_tab;
            let title = tab_state.display_title();
            let short_title = truncate_label(&title, 20);
            let loading_dot = tab_state.is_loading;
            let is_private = tab_state.is_private;
            let favicon = tab_state.favicon.clone();
            let is_audible = tab_state.is_audible;
            let is_muted = tab_state.is_muted;
            let tab_id = tab_state.id;
            let show_close = self.tabs.len() > 1;

            let leading = if loading_dot {
                div()
                    .w(px(6.))
                    .h(px(6.))
                    .rounded_full()
                    .bg(accent)
                    .into_any_element()
            } else if let Some(fav) = favicon {
                img(fav).w(px(14.)).h(px(14.)).into_any_element()
            } else if is_private {
                icons::sized_icon(IconName::AppWindow, 13., accent).into_any_element()
            } else {
                icons::sized_icon(IconName::LayoutDashboard, 12., muted).into_any_element()
            };

            let mut tab_card = div()
                .id(SharedString::from(format!("rweb-tab-{index}")))
                .h(px(30.))
                .min_w(px(110.))
                .max_w(px(210.))
                .px(px(10.))
                .flex()
                .items_center()
                .justify_between()
                .gap(px(6.))
                .rounded(px(tokens.radii.field))
                .cursor_pointer()
                .when(selected, |el| {
                    el.bg(active_tab_bg).border_1().border_color(edge)
                })
                .when(!selected, |el| el.opacity(0.76))
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        this.switch_tab(index, window, cx);
                    }),
                )
                .on_mouse_down(
                    MouseButton::Middle,
                    cx.listener(move |this, _, window, cx| {
                        this.close_tab(index, window, cx);
                    }),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .min_w_0()
                        .overflow_hidden()
                        .child(leading)
                        .child(
                            div()
                                .text_xs()
                                .text_color(if selected { ink } else { muted })
                                .truncate()
                                .child(short_title),
                        ),
                );

            if is_audible {
                tab_card = tab_card.child(
                    div()
                        .id(SharedString::from(format!("rweb-tab-mute-{index}")))
                        .p(px(2.))
                        .rounded(px(4.))
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, _, cx| {
                                cx.stop_propagation();
                                if let Some(t) = this.tabs.iter_mut().find(|t| t.id == tab_id) {
                                    t.is_muted = !t.is_muted;
                                }
                                let _ = this
                                    .engine
                                    .send(ViewCommand::ToggleMute { view_id: tab_id });
                                cx.notify();
                            }),
                        )
                        .child(icons::sized_icon(
                            if is_muted {
                                IconName::VolumeX
                            } else {
                                IconName::Volume2
                            },
                            12.,
                            if is_muted { muted } else { accent },
                        )),
                );
            }

            if show_close {
                tab_card = tab_card.child(
                    div()
                        .id(SharedString::from(format!("rweb-tab-close-{index}")))
                        .p(px(2.))
                        .rounded(px(4.))
                        .cursor_pointer()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |this, _, window, cx| {
                                cx.stop_propagation();
                                this.close_tab(index, window, cx);
                            }),
                        )
                        .child(icons::sized_icon(IconName::X, 11., muted)),
                );
            }

            tabs_row = tabs_row.child(tab_card);
        }

        let new_tab_btn = button::icon_button(
            "rweb-new-tab",
            "New tab",
            div().text_sm().text_color(ink).child("+"),
            None,
            true,
            tokens,
            cx.listener(|this, _, window, cx| {
                this.create_tab_internal(NEWTAB_URL.to_owned(), false, true, window, cx);
                let focus = this.omnibox.read(cx).focus_handle(cx);
                window.focus(&focus, cx);
            }),
        );

        let top_bar = tab::tab_strip(
            "rweb-tab-strip",
            tabs_row,
            Some(new_tab_btn.into_any_element()),
            |_, window, _| {
                window.start_window_move();
            },
        );

        let lock_btn = div()
            .id("rweb-site-info-btn")
            .p(px(4.))
            .rounded(px(6.))
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.site_info_open = !this.site_info_open;
                    cx.notify();
                }),
            )
            .child(if is_secure {
                icons::sized_icon(IconName::Lock, 13., accent)
            } else {
                icons::sized_icon(IconName::Info, 13., muted)
            });

        let bookmark_inline = div()
            .id("rweb-bookmark-btn")
            .p(px(4.))
            .rounded(px(6.))
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, _, _, cx| {
                    this.toggle_bookmark(cx);
                }),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(if is_bookmarked { accent } else { muted })
                    .child(if is_bookmarked { "★" } else { "☆" }),
            );

        let omnibox_field = controls::field("rweb-omnibox".into(), omnibox_focused, tokens)
            .flex_1()
            .flex()
            .items_center()
            .gap(px(6.))
            .px(px(8.))
            .h(px(34.))
            .child(lock_btn)
            .child(div().flex_1().min_w_0().child(Input::new(&self.omnibox)))
            .child(bookmark_inline);

        let reload_icon = if is_loading {
            icons::sized_icon(IconName::X, 13., ink).into_any_element()
        } else {
            div()
                .text_sm()
                .text_color(ink)
                .child("↻")
                .into_any_element()
        };

        let toolbar = div()
            .id("rweb-toolbar")
            .flex()
            .items_center()
            .gap(px(4.))
            .child(button::icon_button(
                "rweb-nav-back",
                "Back",
                icons::sized_icon(IconName::ArrowLeft, 14., if can_back { ink } else { muted }),
                None,
                can_back,
                tokens,
                cx.listener(|this, _, _, _| {
                    if let Some(tab) = this.active_tab_ref() {
                        let _ = this.engine.send(ViewCommand::GoBack { view_id: tab.id });
                    }
                }),
            ))
            .child(button::icon_button(
                "rweb-nav-forward",
                "Forward",
                icons::sized_icon(
                    IconName::ChevronRight,
                    14.,
                    if can_fwd { ink } else { muted },
                ),
                None,
                can_fwd,
                tokens,
                cx.listener(|this, _, _, _| {
                    if let Some(tab) = this.active_tab_ref() {
                        let _ = this.engine.send(ViewCommand::GoForward { view_id: tab.id });
                    }
                }),
            ))
            .child(button::icon_button(
                "rweb-nav-reload",
                if is_loading { "Stop" } else { "Reload" },
                reload_icon,
                None,
                true,
                tokens,
                cx.listener(|this, _, _, _| {
                    if let Some(tab) = this.active_tab_ref() {
                        if tab.is_loading {
                            let _ = this.engine.send(ViewCommand::Stop { view_id: tab.id });
                        } else {
                            let _ = this.engine.send(ViewCommand::Reload {
                                view_id: tab.id,
                                bypass_cache: false,
                            });
                        }
                    }
                }),
            ))
            .child(button::icon_button(
                "rweb-nav-home",
                "Home",
                icons::sized_icon(IconName::LayoutDashboard, 14., ink),
                None,
                true,
                tokens,
                cx.listener(|this, _, window, cx| {
                    this.navigate_active(NEWTAB_URL, window, cx);
                }),
            ))
            .child(omnibox_field)
            .child(button::icon_button(
                "rweb-palette-btn",
                "Quick switcher",
                icons::sized_icon(IconName::Grid2x2, 14., ink),
                Some(self.palette_open),
                true,
                tokens,
                cx.listener(|this, _, window, cx| {
                    this.palette_open = !this.palette_open;
                    if this.palette_open {
                        let focus = this.palette_input.read(cx).focus_handle(cx);
                        window.focus(&focus, cx);
                    }
                    cx.notify();
                }),
            ))
            .child(button::icon_button(
                "rweb-find-toggle",
                "Find in page",
                icons::sized_icon(IconName::Search, 14., ink),
                Some(self.find_open),
                true,
                tokens,
                cx.listener(|this, _, window, cx| {
                    this.find_open = !this.find_open;
                    if this.find_open {
                        let focus = this.find_input.read(cx).focus_handle(cx);
                        window.focus(&focus, cx);
                    } else if let Some(tab) = this.active_tab_ref() {
                        let _ = this.engine.send(ViewCommand::FindEnd { view_id: tab.id });
                    }
                    cx.notify();
                }),
            ))
            .child(button::icon_button(
                "rweb-drawer-btn",
                "History and bookmarks",
                icons::sized_icon(IconName::Settings, 14., ink),
                Some(self.drawer_open),
                true,
                tokens,
                cx.listener(|this, _, _, cx| {
                    this.drawer_open = !this.drawer_open;
                    cx.notify();
                }),
            ));

        let prefs = tokens.preferences();
        let mut chrome = div()
            .id("rweb-chrome")
            .relative()
            .flex()
            .flex_col()
            .gap(px(6.))
            .px(px(10.))
            .pt(px(8.))
            .pb(px(8.))
            .border_b_1()
            .border_color(edge)
            .bg(frost_bg)
            .child(compositor::surface_hint(0., SurfaceTag::Frost, prefs))
            .child(top_bar)
            .child(toolbar);

        if self.data.show_bookmarks_bar && !self.data.bookmarks.is_empty() {
            let mut bar = div()
                .id("rweb-bookmarks-bar")
                .flex()
                .items_center()
                .gap(px(4.))
                .pt(px(2.))
                .overflow_hidden();
            for (i, bm) in self.data.bookmarks.iter().take(12).enumerate() {
                let url = bm.url.clone();
                let label = truncate_label(&bm.title, 20);
                bar = bar.child(button::button(
                    SharedString::from(format!("rweb-bm-bar-{i}")),
                    SharedString::from(bm.url.clone()),
                    div().text_xs().text_color(ink).child(label),
                    None,
                    true,
                    tokens,
                    cx.listener(move |this, _, window, cx| {
                        this.navigate_active(&url, window, cx);
                    }),
                ));
            }
            chrome = chrome.child(bar);
        }

        chrome
            .when(is_loading, |el| {
                el.child(
                    div()
                        .absolute()
                        .left_0()
                        .right_0()
                        .bottom_0()
                        .h(px(2.))
                        .bg(accent),
                )
            })
            .into_any_element()
    }

    fn render_viewport(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let origin_cell = self.viewport_origin.clone();
        let size_cell = self.viewport_size.clone();
        let engine = self.engine.clone();
        let active_id = self.active_tab_ref().map(|t| t.id);
        let last_sent = self.last_sent_size;
        let bg = self.active_tab_ref().map_or([15, 22, 28], |t| t.bg_rgb);
        let bg_color = gpui::rgba(
            (u32::from(bg[0]) << 24) | (u32::from(bg[1]) << 16) | (u32::from(bg[2]) << 8) | 0xff,
        );
        let cursor_style = match self
            .active_tab_ref()
            .map_or(CursorKind::Arrow, |t| t.cursor)
        {
            CursorKind::Arrow => CursorStyle::Arrow,
            CursorKind::IBeam => CursorStyle::IBeam,
            CursorKind::Hand => CursorStyle::PointingHand,
            CursorKind::Crosshair => CursorStyle::Crosshair,
            CursorKind::Wait => CursorStyle::Arrow,
            CursorKind::OpenHand => CursorStyle::OpenHand,
            CursorKind::ResizeHorizontal => CursorStyle::ResizeLeftRight,
            CursorKind::ResizeVertical => CursorStyle::ResizeUpDown,
        };

        let frame_content =
            if let Some(failed) = self.active_tab_ref().and_then(|t| t.crashed_url.clone()) {
                let (frost_bg, ink, muted) = materials::frost_palette(tokens);
                div()
                    .size_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(
                        div()
                            .p(px(24.))
                            .rounded(px(tokens.radii.container))
                            .bg(frost_bg)
                            .flex()
                            .flex_col()
                            .gap(px(12.))
                            .items_center()
                            .child(icons::sized_icon(IconName::CircleAlert, 24., ink))
                            .child(div().text_sm().text_color(ink).child("Tab crashed"))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(muted)
                                    .child(truncate_label(&failed, 64)),
                            )
                            .child(button::button(
                                "rweb-crash-reload",
                                "Reload crashed tab",
                                div().text_xs().text_color(ink).child("Reload page"),
                                None,
                                true,
                                tokens,
                                cx.listener(|this, _, _, cx| {
                                    let engine = this.engine.clone();
                                    if let Some(tab) = this.active_tab_mut() {
                                        tab.crashed_url = None;
                                        let _ = engine.send(ViewCommand::Reload {
                                            view_id: tab.id,
                                            bypass_cache: false,
                                        });
                                    }
                                    cx.notify();
                                }),
                            )),
                    )
                    .into_any_element()
            } else {
                let primary = self
                    .active_tab_ref()
                    .and_then(|t| t.frame.clone())
                    .map(|frame| {
                        img(frame)
                            .size_full()
                            .object_fit(gpui::ObjectFit::Contain)
                            .into_any_element()
                    })
                    .unwrap_or_else(|| {
                        let (_, _, muted) = materials::frost_palette(tokens);
                        div()
                            .size_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_sm()
                            .text_color(muted)
                            .child("Starting Ladybird LibWeb...")
                            .into_any_element()
                    });

                if let Some(split_idx) = self.split_tab
                    && let Some(secondary_tab) = self.tabs.get(split_idx)
                {
                    let secondary = secondary_tab
                        .frame
                        .clone()
                        .map(|frame| {
                            img(frame)
                                .size_full()
                                .object_fit(gpui::ObjectFit::Contain)
                                .into_any_element()
                        })
                        .unwrap_or_else(|| {
                            let (_, _, muted) = materials::frost_palette(tokens);
                            div()
                                .size_full()
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_xs()
                                .text_color(muted)
                                .child("Loading split tab...")
                                .into_any_element()
                        });
                    div()
                        .size_full()
                        .flex()
                        .gap(px(6.))
                        .child(div().flex_1().h_full().overflow_hidden().child(primary))
                        .child(
                            div()
                                .flex_1()
                                .h_full()
                                .overflow_hidden()
                                .rounded(px(tokens.radii.container))
                                .child(secondary),
                        )
                        .into_any_element()
                } else {
                    primary
                }
            };

        let mut container = div()
            .id("rweb-viewport")
            .relative()
            .flex_1()
            .overflow_hidden()
            .bg(bg_color)
            .cursor(cursor_style)
            .track_focus(&self.viewport_focus)
            .on_mouse_down(MouseButton::Left, cx.listener(Self::forward_mouse_down))
            .on_mouse_down(MouseButton::Right, cx.listener(Self::forward_mouse_down))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::forward_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::forward_mouse_up))
            .on_mouse_up(MouseButton::Right, cx.listener(Self::forward_mouse_up))
            .on_mouse_up(MouseButton::Middle, cx.listener(Self::forward_mouse_up))
            .on_mouse_move(cx.listener(Self::forward_mouse_move))
            .on_scroll(cx.listener(Self::forward_wheel))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, window, _| {
                        let dpr = window.scale_factor();
                        let ox = f32::from(bounds.origin.x);
                        let oy = f32::from(bounds.origin.y);
                        origin_cell.set((ox, oy));
                        let w = (f32::from(bounds.size.width) * dpr).round().max(1.0) as u32;
                        let h = (f32::from(bounds.size.height) * dpr).round().max(1.0) as u32;
                        size_cell.set((w, h));
                        if let Some(view_id) = active_id
                            && (w, h) != last_sent
                        {
                            let _ = engine.send(ViewCommand::Resize {
                                view_id,
                                width: w,
                                height: h,
                                dpr: f64::from(dpr),
                            });
                        }
                    },
                )
                .absolute()
                .inset_0(),
            )
            .child(frame_content);

        if let Some(link) = self.active_tab_ref().and_then(|t| t.hover_link.clone()) {
            let short = truncate_label(&link, 72);
            container = container.child(div().absolute().left(px(12.)).bottom(px(12.)).child(
                widget::pill("rweb-status-pill", link, IconName::Info, short, tokens),
            ));
        }

        if self.site_info_open
            && let Some(tab) = self.active_tab_ref()
        {
            let (frost_bg, ink, muted) = materials::frost_palette(tokens);
            let url = tab.url.clone();
            let secure_text = if tab.is_secure() {
                "Secure connection"
            } else {
                "Not HTTPS"
            };
            container = container.child(
                div()
                    .id("rweb-site-info")
                    .absolute()
                    .left(px(12.))
                    .top(px(12.))
                    .w(px(280.))
                    .p(px(12.))
                    .flex()
                    .flex_col()
                    .gap(px(8.))
                    .rounded(px(tokens.radii.container))
                    .bg(frost_bg)
                    .child(div().text_xs().text_color(ink).child(secure_text))
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child(truncate_label(&url, 48)),
                    )
                    .child(button::button(
                        "rweb-site-zoom-reset",
                        "Reset site zoom",
                        div().text_xs().text_color(ink).child("Reset zoom (100%)"),
                        None,
                        true,
                        tokens,
                        cx.listener(|this, _, _, cx| {
                            this.set_active_zoom(1.0, cx);
                            this.site_info_open = false;
                        }),
                    )),
            );
        }

        if let Some((mx, my)) = self.context_menu_pos {
            container = container.child(self.render_context_menu(mx, my, tokens, cx));
        }

        if self.find_open {
            let (frost_bg, ink, muted) = materials::frost_palette(tokens);
            container = container.child(
                div()
                    .id("rweb-find-bar")
                    .absolute()
                    .right(px(12.))
                    .top(px(12.))
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .p(px(6.))
                    .rounded(px(tokens.radii.container))
                    .bg(frost_bg)
                    .child(
                        controls::field("rweb-find-input".into(), true, tokens)
                            .w(px(200.))
                            .h(px(30.))
                            .px(px(10.))
                            .flex()
                            .items_center()
                            .child(Input::new(&self.find_input)),
                    )
                    .child(
                        div()
                            .text_xs()
                            .text_color(muted)
                            .child(self.find_status.clone()),
                    )
                    .child(button::icon_button(
                        "rweb-find-prev",
                        "Previous match",
                        div().text_xs().text_color(ink).child("▲"),
                        None,
                        true,
                        tokens,
                        cx.listener(|this, _, _, _| {
                            if let Some(tab) = this.active_tab_ref() {
                                let _ = this.engine.send(ViewCommand::FindPrev { view_id: tab.id });
                            }
                        }),
                    ))
                    .child(button::icon_button(
                        "rweb-find-next",
                        "Next match",
                        div().text_xs().text_color(ink).child("▼"),
                        None,
                        true,
                        tokens,
                        cx.listener(|this, _, _, _| {
                            if let Some(tab) = this.active_tab_ref() {
                                let _ = this.engine.send(ViewCommand::FindNext { view_id: tab.id });
                            }
                        }),
                    ))
                    .child(button::icon_button(
                        "rweb-find-close",
                        "Close find bar",
                        icons::sized_icon(IconName::X, 12., ink),
                        None,
                        true,
                        tokens,
                        cx.listener(|this, _, window, cx| {
                            this.find_open = false;
                            this.find_status.clear();
                            if let Some(tab) = this.active_tab_ref() {
                                let _ = this.engine.send(ViewCommand::FindEnd { view_id: tab.id });
                            }
                            window.focus(&this.viewport_focus, cx);
                            cx.notify();
                        }),
                    )),
            );
        }

        if self.drawer_open {
            container = container.child(self.render_drawer(tokens, cx));
        }

        if self.palette_open {
            container = container.child(self.render_palette(tokens, cx));
        }

        if let Some(banner) = &self.toast {
            let data = banner.data.clone();
            let weak = cx.weak_entity();
            container = container.child(div().absolute().right(px(14.)).bottom(px(14.)).child(
                toast_card(
                    &data,
                    tokens,
                    cx,
                    |_, _| {},
                    |_, _, _| {},
                    move |_, cx| {
                        let _ = weak.update(cx, |this, cx| {
                            this.toast = None;
                            cx.notify();
                        });
                    },
                ),
            ));
        }

        container.into_any_element()
    }

    fn render_context_menu(
        &self,
        mx: f32,
        my: f32,
        tokens: &Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let (frost_bg, ink, _) = materials::frost_palette(tokens);
        let hovered_link = self.active_tab_ref().and_then(|t| t.hover_link.clone());
        let current_url = self
            .active_tab_ref()
            .map(|t| t.url.clone())
            .unwrap_or_default();

        let mut menu = div()
            .id("rweb-context-menu")
            .absolute()
            .left(px(mx))
            .top(px(my))
            .w(px(210.))
            .p(px(8.))
            .flex()
            .flex_col()
            .gap(px(4.))
            .rounded(px(tokens.radii.container))
            .bg(frost_bg);

        if let Some(link) = hovered_link {
            let link_copy = link.clone();
            menu = menu.child(button::button(
                "rweb-ctx-open-tab",
                "Open link in new tab",
                div()
                    .text_xs()
                    .text_color(ink)
                    .child("Open link in new tab"),
                None,
                true,
                tokens,
                cx.listener(move |this, _, window, cx| {
                    this.context_menu_pos = None;
                    this.create_tab_internal(link_copy.clone(), false, false, window, cx);
                }),
            ));
        }

        menu.child(button::button(
            "rweb-ctx-reload",
            "Reload",
            div().text_xs().text_color(ink).child("Reload"),
            None,
            true,
            tokens,
            cx.listener(|this, _, _, cx| {
                this.context_menu_pos = None;
                if let Some(tab) = this.active_tab_ref() {
                    let _ = this.engine.send(ViewCommand::Reload {
                        view_id: tab.id,
                        bypass_cache: false,
                    });
                }
                cx.notify();
            }),
        ))
        .child(button::button(
            "rweb-ctx-copy-url",
            "Copy page URL",
            div().text_xs().text_color(ink).child("Copy page URL"),
            None,
            true,
            tokens,
            cx.listener(move |this, _, _, cx| {
                this.context_menu_pos = None;
                cx.write_to_clipboard(ClipboardItem::new_string(current_url.clone()));
                this.show_toast("Copied", "Page URL copied to clipboard", cx);
            }),
        ))
        .child(button::button(
            "rweb-ctx-split",
            "Toggle split view",
            div().text_xs().text_color(ink).child("Toggle split view"),
            None,
            true,
            tokens,
            cx.listener(|this, _, _, cx| {
                this.context_menu_pos = None;
                this.toggle_split_view(cx);
            }),
        ))
        .into_any_element()
    }

    fn render_palette(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let (frost_bg, ink, muted) = materials::frost_palette(tokens);
        let accent = materials::to_rgba(tokens.accent);
        let query = self.palette_input.read(cx).value().to_string();
        let tab_entries: Vec<(String, String, bool)> = self
            .tabs
            .iter()
            .map(|t| (t.display_title(), t.url.clone(), t.is_private))
            .collect();
        let items = palette::build_palette_items(&query, &tab_entries, &self.data);

        let mut list = div().flex().flex_col().gap(px(4.)).overflow_hidden();
        for (i, item) in items.into_iter().enumerate() {
            let action = item.action.clone();
            let row = div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .w_full()
                .child(
                    div()
                        .text_xs()
                        .text_color(ink)
                        .child(truncate_label(&item.title, 40)),
                )
                .child(div().text_xs().text_color(accent).child(item.badge));
            list = list.child(button::button(
                SharedString::from(format!("rweb-palette-item-{i}")),
                SharedString::from(item.title),
                row,
                None,
                true,
                tokens,
                cx.listener(move |this, _, window, cx| {
                    this.execute_palette_action(action.clone(), window, cx);
                }),
            ));
        }

        div()
            .id("rweb-palette")
            .absolute()
            .left(px(120.))
            .right(px(120.))
            .top(px(28.))
            .p(px(14.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .rounded(px(tokens.radii.container))
            .bg(frost_bg)
            .child(
                controls::field("rweb-palette-input".into(), true, tokens)
                    .h(px(36.))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .child(Input::new(&self.palette_input)),
            )
            .child(list)
            .child(
                div()
                    .text_xs()
                    .text_color(muted)
                    .child("Enter: select first  |  Esc: close"),
            )
            .into_any_element()
    }

    fn render_drawer(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let (frost_bg, ink, muted) = materials::frost_palette(tokens);
        let zoom_pct = self
            .active_tab_ref()
            .map_or(100, |t| (t.zoom * 100.0).round() as i32);
        let filter = self
            .library_filter
            .read(cx)
            .value()
            .to_string()
            .to_ascii_lowercase();

        let header = div()
            .flex()
            .items_center()
            .justify_between()
            .gap(px(8.))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(button::button(
                        "rweb-drawer-bookmarks",
                        "Bookmarks",
                        div().text_xs().text_color(ink).child("Bookmarks"),
                        Some(self.drawer_tab == DrawerTab::Bookmarks),
                        true,
                        tokens,
                        cx.listener(|this, _, _, cx| {
                            this.drawer_tab = DrawerTab::Bookmarks;
                            cx.notify();
                        }),
                    ))
                    .child(button::button(
                        "rweb-drawer-history",
                        "History",
                        div().text_xs().text_color(ink).child("History"),
                        Some(self.drawer_tab == DrawerTab::History),
                        true,
                        tokens,
                        cx.listener(|this, _, _, cx| {
                            this.drawer_tab = DrawerTab::History;
                            cx.notify();
                        }),
                    )),
            )
            .child(button::icon_button(
                "rweb-drawer-close",
                "Close drawer",
                icons::sized_icon(IconName::X, 13., ink),
                None,
                true,
                tokens,
                cx.listener(|this, _, _, cx| {
                    this.drawer_open = false;
                    cx.notify();
                }),
            ));

        let zoom_well = level::Well::new("rweb-zoom-well")
            .aria_label("Zoom level")
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap(px(6.))
                    .child(div().text_xs().text_color(muted).child("Zoom"))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(4.))
                            .child(button::icon_button(
                                "rweb-zoom-out",
                                "Zoom out",
                                div().text_xs().text_color(ink).child("-"),
                                None,
                                true,
                                tokens,
                                cx.listener(|this, _, _, cx| {
                                    let next = this.active_tab_ref().map_or(0.9, |t| t.zoom - 0.1);
                                    this.set_active_zoom(next, cx);
                                }),
                            ))
                            .child(
                                div()
                                    .text_xs()
                                    .text_color(ink)
                                    .child(format!("{zoom_pct}%")),
                            )
                            .child(button::icon_button(
                                "rweb-zoom-in",
                                "Zoom in",
                                div().text_xs().text_color(ink).child("+"),
                                None,
                                true,
                                tokens,
                                cx.listener(|this, _, _, cx| {
                                    let next = this.active_tab_ref().map_or(1.1, |t| t.zoom + 0.1);
                                    this.set_active_zoom(next, cx);
                                }),
                            )),
                    ),
            )
            .build(tokens);

        let toggles_row = div()
            .flex()
            .items_center()
            .gap(px(6.))
            .child(button::button(
                "rweb-toggle-bm-bar",
                "Toggle bookmarks bar",
                div().text_xs().text_color(ink).child("Bookmarks bar"),
                Some(self.data.show_bookmarks_bar),
                true,
                tokens,
                cx.listener(|this, _, _, cx| {
                    this.data.show_bookmarks_bar = !this.data.show_bookmarks_bar;
                    this.persist_data();
                    cx.notify();
                }),
            ))
            .child(button::button(
                "rweb-new-private-btn",
                "New private tab",
                div().text_xs().text_color(ink).child("Private tab"),
                None,
                true,
                tokens,
                cx.listener(|this, _, window, cx| {
                    this.drawer_open = false;
                    this.create_tab_internal(NEWTAB_URL.to_owned(), true, true, window, cx);
                }),
            ));

        let filter_box = controls::field("rweb-library-filter".into(), false, tokens)
            .h(px(30.))
            .px(px(10.))
            .flex()
            .items_center()
            .child(Input::new(&self.library_filter));

        let mut list = div().flex().flex_col().gap(px(4.)).overflow_hidden();
        match self.drawer_tab {
            DrawerTab::Bookmarks => {
                let matches: Vec<_> = self
                    .data
                    .bookmarks
                    .iter()
                    .filter(|b| {
                        filter.is_empty()
                            || b.title.to_ascii_lowercase().contains(&filter)
                            || b.url.to_ascii_lowercase().contains(&filter)
                    })
                    .take(20)
                    .cloned()
                    .collect();
                if matches.is_empty() {
                    list = list.child(div().text_xs().text_color(muted).child("No bookmarks."));
                } else {
                    for (i, item) in matches.into_iter().enumerate() {
                        let url_nav = item.url.clone();
                        let url_del = item.url.clone();
                        let label = truncate_label(&item.title, 26);
                        list = list.child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(4.))
                                .child(button::button(
                                    SharedString::from(format!("rweb-bm-{i}")),
                                    SharedString::from(item.url),
                                    div().text_xs().text_color(ink).child(label),
                                    None,
                                    true,
                                    tokens,
                                    cx.listener(move |this, _, window, cx| {
                                        this.drawer_open = false;
                                        this.navigate_active(&url_nav, window, cx);
                                    }),
                                ))
                                .child(button::icon_button(
                                    SharedString::from(format!("rweb-bm-del-{i}")),
                                    "Remove bookmark",
                                    icons::sized_icon(IconName::X, 11., muted),
                                    None,
                                    true,
                                    tokens,
                                    cx.listener(move |this, _, _, cx| {
                                        this.data.remove_bookmark(&url_del);
                                        this.persist_data();
                                        cx.notify();
                                    }),
                                )),
                        );
                    }
                }
            }
            DrawerTab::History => {
                let matches: Vec<_> = self
                    .data
                    .history
                    .iter()
                    .filter(|h| {
                        filter.is_empty()
                            || h.title.to_ascii_lowercase().contains(&filter)
                            || h.url.to_ascii_lowercase().contains(&filter)
                    })
                    .take(25)
                    .cloned()
                    .collect();
                if matches.is_empty() {
                    list = list.child(div().text_xs().text_color(muted).child("No history."));
                } else {
                    list = list.child(button::button(
                        "rweb-clear-history",
                        "Clear history",
                        div().text_xs().text_color(muted).child("Clear all history"),
                        None,
                        true,
                        tokens,
                        cx.listener(|this, _, _, cx| {
                            this.data.clear_history();
                            this.persist_data();
                            cx.notify();
                        }),
                    ));
                    for (i, item) in matches.into_iter().enumerate() {
                        let url_nav = item.url.clone();
                        let url_del = item.url.clone();
                        let ts = item.visited_at;
                        let label = truncate_label(&item.title, 26);
                        list = list.child(
                            div()
                                .flex()
                                .items_center()
                                .justify_between()
                                .gap(px(4.))
                                .child(button::button(
                                    SharedString::from(format!("rweb-hist-{i}")),
                                    SharedString::from(item.url),
                                    div().text_xs().text_color(ink).child(label),
                                    None,
                                    true,
                                    tokens,
                                    cx.listener(move |this, _, window, cx| {
                                        this.drawer_open = false;
                                        this.navigate_active(&url_nav, window, cx);
                                    }),
                                ))
                                .child(button::icon_button(
                                    SharedString::from(format!("rweb-hist-del-{i}")),
                                    "Delete history entry",
                                    icons::sized_icon(IconName::X, 11., muted),
                                    None,
                                    true,
                                    tokens,
                                    cx.listener(move |this, _, _, cx| {
                                        this.data.remove_history_entry(&url_del, ts);
                                        this.persist_data();
                                        cx.notify();
                                    }),
                                )),
                        );
                    }
                }
            }
        }

        div()
            .id("rweb-drawer")
            .absolute()
            .right(px(12.))
            .top(px(12.))
            .bottom(px(12.))
            .w(px(320.))
            .p(px(12.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .rounded(px(tokens.radii.container))
            .bg(frost_bg)
            .child(header)
            .child(zoom_well)
            .child(toggles_row)
            .child(filter_box)
            .child(list)
            .into_any_element()
    }
}

impl Render for BrowserView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(title) = self.pending_window_title.take() {
            window.set_window_title(&title);
        }

        let omnibox_focused = self.omnibox.read(cx).focus_handle(cx).is_focused(window);
        if !omnibox_focused && let Some(active_url) = self.active_tab_ref().map(|t| t.url.clone()) {
            let shown = self.omnibox.read(cx).value().to_string();
            if shown != active_url {
                self.omnibox.update(cx, |input, cx| {
                    input.set_value(active_url, window, cx);
                });
            }
        }

        let tokens = self.tokens(window, cx);
        compositor::configure_window(window, &tokens, true);
        self.last_sent_size = self.viewport_size.get();

        let (shell_bg, _, _) = materials::frost_palette(&tokens);
        div()
            .id("rweb-shell")
            .size_full()
            .flex()
            .flex_col()
            .bg(shell_bg)
            .on_key_down(cx.listener(Self::handle_global_keydown))
            .on_key_up(cx.listener(Self::handle_global_keyup))
            .child(self.render_chrome(&tokens, window, cx))
            .child(self.render_viewport(&tokens, cx))
    }
}

fn build_render_image(frame: FrameBuffer) -> Option<Arc<RenderImage>> {
    let rgba = RgbaImage::from_raw(frame.width, frame.height, frame.rgba)?;
    Some(Arc::new(RenderImage::new(smallvec![Frame::new(rgba)])))
}

fn truncate_label(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_owned()
    } else {
        let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}
