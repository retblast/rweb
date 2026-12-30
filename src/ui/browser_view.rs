use crate::{
    backend::{CursorKind, EngineHandle, FrameBuffer, ViewCommand, ViewEvent, ViewId},
    startpage::{self, NEWTAB_URL},
    store::{BrowserData, DataStore, SavedTab},
    theme::Theme,
    ui::palette::PaletteAction,
};
use gpui::{
    Bounds, ClipboardItem, Context, Entity, FocusHandle, Focusable, InteractiveElement,
    IntoElement, Render, RenderImage, Window, div, prelude::*, px,
};
use image::RgbaImage;
use meniscus_core::theme::Tokens;
use meniscus_ui::{
    compositor, controls, materials,
    palette::{CommandPaletteState, PaletteEvent},
    panel, tab,
    text_input::{InputEvent, InputState},
    toast::ToastData,
};
use std::{
    cell::Cell,
    rc::Rc,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

pub(super) const WINDOW_INSET: f32 = 10.;
pub(super) const CHROME_INSET: f32 = 10.;

pub(super) struct TabState {
    pub(super) id: ViewId,
    pub(super) url: String,
    title: String,
    pub(super) is_private: bool,
    pub(super) is_loading: bool,
    pub(super) is_audible: bool,
    pub(super) is_muted: bool,
    pub(super) can_go_back: bool,
    pub(super) can_go_forward: bool,
    pub(super) crashed_url: Option<String>,
    pub(super) zoom: f64,
    pub(super) cursor: CursorKind,
    pub(super) hover_link: Option<String>,
    pub(super) bg_rgb: [u8; 3],
    pub(super) frame: Option<Arc<RenderImage>>,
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
            frame: None,
        }
    }

    pub(super) fn display_title(&self) -> String {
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

    pub(super) fn is_secure(&self) -> bool {
        self.url.starts_with("https://") || self.url == NEWTAB_URL
    }
}

pub(super) struct ToastBanner {
    pub(super) data: ToastData,
    expires_at: Instant,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum DrawerTab {
    Bookmarks,
    History,
}

pub struct BrowserView {
    pub(super) engine: Arc<EngineHandle>,
    saves: Option<async_channel::Sender<BrowserData>>,
    pub(super) data: BrowserData,
    pub(super) tabs: Vec<TabState>,
    pub(super) tab_reveal: tab::GroupedTabReveal,
    pub(super) active_tab: usize,
    pub(super) split_tab: Option<usize>,
    next_view_id: ViewId,
    pub(super) omnibox: Entity<InputState>,
    pub(super) find_input: Entity<InputState>,
    pub(super) library_filter: Entity<InputState>,
    pub(super) palette: Entity<CommandPaletteState>,
    pub(super) palette_actions: std::collections::HashMap<gpui::SharedString, PaletteAction>,
    pub(super) pressed_keys: std::collections::HashMap<String, ViewId>,
    pub(super) viewport_focus: FocusHandle,
    pub(super) viewport_origin: Rc<Cell<(f32, f32)>>,
    pub(super) viewport_size: Rc<Cell<(u32, u32)>>,
    pub(super) last_sent_size: Rc<Cell<(u32, u32)>>,
    pub(super) last_sent_dpr: Rc<Cell<f32>>,
    pub(super) split_last_sent_size: Rc<Cell<(u32, u32)>>,
    pub(super) split_last_sent_dpr: Rc<Cell<f32>>,
    pub(super) smooth_resize: Rc<Cell<meniscus_ui::smooth_resize::SmoothResize>>,
    pub(super) find_open: bool,
    pub(super) find_status: String,
    pub(super) drawer_open: bool,
    pub(super) drawer_tab: DrawerTab,
    pub(super) drawer_scroll: controls::PageScroll,
    pub(super) site_info_open: bool,
    pub(super) context_menu_pos: Option<(f32, f32)>,
    pending_window_title: Option<String>,
    pub(super) toast: Option<ToastBanner>,
    _snapshot_ipc: Option<gpui::UiSnapshotIpcHandle>,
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
        let snapshot_ipc = match std::env::var("GPUI_UI_SNAPSHOT_SOCKET")
            .ok()
            .filter(|path| !path.is_empty())
        {
            Some(path) => {
                window.set_ui_snapshot_enabled(true);
                match window.start_ui_snapshot_socket(path, cx) {
                    Ok(handle) => {
                        log::info!("UI snapshot socket started");
                        Some(handle)
                    }
                    Err(err) => {
                        log::warn!("failed to start UI snapshot socket: {err}");
                        None
                    }
                }
            }
            None => None,
        };

        let initial_tokens = cx.global::<Theme>().tokens(cx.reduce_motion());
        let omnibox = cx.new(|cx| {
            let mut input = InputState::new(window, cx)
                .tokens(&initial_tokens)
                .default_value(NEWTAB_URL);
            input.set_placeholder("Search or enter address", window, cx);
            input
        });
        let find_input = cx.new(|cx| {
            let mut input = InputState::new(window, cx).tokens(&initial_tokens);
            input.set_placeholder("Find in page", window, cx);
            input
        });
        let library_filter = cx.new(|cx| {
            let mut input = InputState::new(window, cx).tokens(&initial_tokens);
            input.set_placeholder("Filter library...", window, cx);
            input
        });
        let palette = cx.new(|cx| {
            let mut state = CommandPaletteState::new(window, cx);
            state.set_placeholder("Jump to tab, bookmark, history, or command...", window, cx);
            state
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
            saves: store.and_then(save_queue),
            data,
            tabs: Vec::new(),
            tab_reveal: tab::GroupedTabReveal::default(),
            active_tab: 0,
            split_tab: None,
            next_view_id: 1,
            omnibox: omnibox.clone(),
            find_input: find_input.clone(),
            library_filter: library_filter.clone(),
            palette: palette.clone(),
            palette_actions: Default::default(),
            pressed_keys: Default::default(),
            viewport_focus: cx.focus_handle(),
            // Sentinels: no bounds have been measured or sent yet. The
            // first canvas paint must always send a Resize, even when the
            // measured size happens to match a guessed default.
            viewport_origin: Rc::new(Cell::new((0., 0.))),
            viewport_size: Rc::new(Cell::new((0, 0))),
            last_sent_size: Rc::new(Cell::new((0, 0))),
            last_sent_dpr: Rc::new(Cell::new(0.)),
            smooth_resize: Rc::new(Cell::new(
                meniscus_ui::smooth_resize::SmoothResize::from_motion(
                    Bounds::default(),
                    &initial_tokens.motion,
                ),
            )),
            split_last_sent_size: Rc::new(Cell::new((0, 0))),
            split_last_sent_dpr: Rc::new(Cell::new(0.)),
            find_open: false,
            find_status: String::new(),
            drawer_open: false,
            drawer_tab: DrawerTab::Bookmarks,
            drawer_scroll: Default::default(),
            site_info_open: false,
            context_menu_pos: None,
            pending_window_title: None,
            toast: None,
            _snapshot_ipc: snapshot_ipc,
        };

        for url in urls {
            let resolved = startpage::resolve_input(&url);
            view.create_tab_internal(resolved, false, false, window, cx);
        }
        view.active_tab = initial_active.min(view.tabs.len().saturating_sub(1));
        view.update_tab_visibility();
        view.sync_omnibox_from_active(window, cx);
        view.queue_window_title();

        cx.subscribe_in(
            &omnibox,
            window,
            |this, input, event, window, cx| match event {
                InputEvent::Submit => {
                    let query = input.read(cx).value();
                    this.navigate_active(&query, window, cx);
                }
                InputEvent::Cancel => {
                    this.sync_omnibox_from_active(window, cx);
                    window.focus(&this.viewport_focus, cx);
                }
                InputEvent::Change => {}
            },
        )
        .detach();

        cx.subscribe_in(&find_input, window, |this, input, event, window, cx| {
            if !this.find_open {
                return;
            }
            if *event == InputEvent::Cancel {
                this.close_find(window, cx);
                return;
            }
            let Some(view_id) = this.active_tab_ref().map(|tab| tab.id) else {
                return;
            };
            let query = input.read(cx).value();
            let command = if query.is_empty() {
                this.find_status.clear();
                ViewCommand::FindEnd { view_id }
            } else if *event == InputEvent::Change {
                ViewCommand::Find {
                    view_id,
                    query: query.to_string(),
                }
            } else if window.modifiers().shift {
                ViewCommand::FindPrev { view_id }
            } else {
                ViewCommand::FindNext { view_id }
            };
            let _ = this.engine.send(command);
            cx.notify();
        })
        .detach();

        cx.subscribe_in(&library_filter, window, |this, _, event, window, cx| {
            match event {
                InputEvent::Change => {
                    this.drawer_scroll.cancel();
                    this.drawer_scroll.set_offset(Default::default());
                }
                InputEvent::Cancel => {
                    this.drawer_open = false;
                    window.focus(&this.viewport_focus, cx);
                }
                InputEvent::Submit => return,
            }
            cx.notify();
        })
        .detach();

        cx.observe(&palette, |_, _, cx| cx.notify()).detach();
        cx.subscribe_in(&palette, window, |this, _, event, window, cx| {
            if let PaletteEvent::Select(id) = event
                && let Some(action) = this.palette_actions.remove(id)
            {
                this.execute_palette_action(action, window, cx);
            }
            this.palette_actions.clear();
            cx.notify();
        })
        .detach();

        let rx = engine.events();
        let weak = cx.weak_entity();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |_, cx| {
            while let Ok(event) = rx.recv().await {
                // Await conversion here to preserve frame order without running
                // the pixel conversion on the GPUI thread.
                let result = if let ViewEvent::Frame { view_id, frame } = event {
                    let image = executor
                        .spawn(async move { build_render_image(frame) })
                        .await;
                    weak.update(cx, |this, cx| {
                        if let Some(tab) = this.tabs.iter_mut().find(|t| t.id == view_id) {
                            tab.frame = image;
                            cx.notify();
                        }
                    })
                } else {
                    weak.update_in(cx, |this, window, cx| {
                        this.handle_engine_event(event, window, cx)
                    })
                };
                if result.is_err() {
                    break;
                }
            }
        })
        .detach();

        window.focus(&view.viewport_focus, cx);
        view
    }

    fn tokens(&self, _window: &Window, cx: &gpui::App) -> Tokens {
        let sys_reduce = cx.reduce_motion();
        cx.global::<Theme>().tokens(sys_reduce)
    }

    pub(super) fn active_tab_ref(&self) -> Option<&TabState> {
        self.tabs.get(self.active_tab)
    }

    pub(super) fn active_tab_mut(&mut self) -> Option<&mut TabState> {
        self.tabs.get_mut(self.active_tab)
    }

    fn queue_window_title(&mut self) {
        let title = self
            .active_tab_ref()
            .map(TabState::display_title)
            .unwrap_or_else(|| "rweb".to_owned());
        self.pending_window_title = Some(format!("{title} — rweb"));
    }

    pub(super) fn show_toast(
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
            ..Default::default()
        };
        self.toast = Some(ToastBanner {
            data,
            expires_at: Instant::now() + Duration::from_secs(3),
        });
        let weak = cx.weak_entity();
        let executor = cx.background_executor().clone();
        cx.spawn(async move |_, cx| {
            executor.timer(Duration::from_millis(3100)).await;
            if let Err(err) = weak.update(cx, |this, cx| {
                if let Some(banner) = &this.toast
                    && Instant::now() >= banner.expires_at
                {
                    this.toast = None;
                    cx.notify();
                }
            }) {
                log::warn!("toast expiry update failed: {err}");
            }
        })
        .detach();
        cx.notify();
    }

    pub(super) fn persist_data(&mut self) {
        let session_tabs: Vec<SavedTab> = self
            .tabs
            .iter()
            .filter(|t| !t.is_private)
            .map(|t| SavedTab {
                url: t.url.clone(),
                title: t.display_title(),
            })
            .collect();
        // Private tabs have no slot in the saved session.
        let active = self
            .tabs
            .iter()
            .take(self.active_tab)
            .filter(|t| !t.is_private)
            .count();
        self.data.set_session(session_tabs, active);
        if let Some(saves) = &self.saves {
            let _ = saves.force_send(self.data.clone());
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

    pub(super) fn create_tab_internal(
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

    pub(super) fn close_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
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

    pub(super) fn switch_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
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

    pub(super) fn toggle_split_view(&mut self, cx: &mut Context<Self>) {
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

    pub(super) fn sync_omnibox_from_active(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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

    pub(super) fn navigate_active(
        &mut self,
        raw_input: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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

    pub(super) fn set_active_zoom(&mut self, zoom: f64, cx: &mut Context<Self>) {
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

    fn sync_omnibox_if_unfocused(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.omnibox.read(cx).focus_handle(cx).is_focused(window) {
            return;
        }
        if let Some(url) = self.active_tab_ref().map(|t| t.url.clone())
            && self.omnibox.read(cx).value().to_string() != url
        {
            self.omnibox.update(cx, |input, cx| {
                input.set_value(url, window, cx);
            });
        }
    }

    fn handle_engine_event(
        &mut self,
        event: ViewEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            // The receive loop handles page frames on the background executor.
            ViewEvent::Frame { .. } => {}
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
                        self.sync_omnibox_if_unfocused(window, cx);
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
                let is_active = self.active_tab_ref().is_some_and(|t| t.id == view_id);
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
                if is_active {
                    self.sync_omnibox_if_unfocused(window, cx);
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
            // GroupedTabPane currently accepts only semantic Meniscus icons.
            ViewEvent::Favicon { .. } => {}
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

    pub(super) fn toggle_bookmark(&mut self, cx: &mut Context<Self>) {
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
        match action {
            PaletteAction::SwitchTab(id) => {
                if let Some(index) = self.tabs.iter().position(|tab| tab.id == id) {
                    self.switch_tab(index, window, cx);
                }
            }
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
        cx.notify();
    }
}

impl Render for BrowserView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some(title) = self.pending_window_title.take() {
            window.set_window_title(&title);
        }

        let tokens = self.tokens(window, cx);
        // set_tokens is a plain field write on the input state and does
        // not notify, and BrowserView does not observe these inputs, so
        // calling it from render cannot trigger a notify loop.
        for input in [&self.omnibox, &self.find_input, &self.library_filter] {
            input.update(cx, |state, cx| state.set_tokens(&tokens, cx));
        }
        compositor::configure_window(window, &tokens, true);
        // last_sent_size updates only when ViewCommand::Resize is sent.

        let toolbar = self.render_toolbar(&tokens, window, cx);
        // Viewport overlays are mounted inside render_viewport so their
        // offsets anchor to the page area, wrapped in overlay_layer so
        // layer splitting keeps them on the overlay surface. The palette
        // keeps its own window-level layer so its backdrop covers the
        // toolbar too.
        let overlays = div()
            .absolute()
            .inset_0()
            .child(compositor::overlay_layer(
                window,
                self.render_overlays(&tokens, window, cx),
            ))
            .into_any_element();
        let viewport = self.render_viewport(&tokens, window, cx, overlays);
        let palette_layer = self.render_palette_layer(&tokens, cx);
        let content = div()
            .size_full()
            .relative()
            .flex()
            .flex_col()
            .font(materials::ui_font(cx))
            .text_color(materials::to_rgba(tokens.colors.ink))
            .p(px(WINDOW_INSET))
            .gap(px(8.))
            .on_modifiers_changed(cx.listener(|_, _, _, cx| cx.notify()))
            .capture_key_down(cx.listener(Self::capture_switcher))
            .on_key_down(cx.listener(Self::handle_global_keydown))
            .on_key_up(cx.listener(Self::handle_global_keyup))
            .child(toolbar)
            // Tabs fuse to the viewport below them (ear + sheet), so the
            // page fits the tab content area with matching rounded corners.
            .child(self.render_tabs_folder(&tokens, window, cx, viewport))
            .when_some(palette_layer, |this, layer| {
                this.child(
                    div()
                        .absolute()
                        .inset_0()
                        .child(compositor::overlay_layer(window, layer)),
                )
            });
        panel::window_shell("rweb-shell", content, &tokens).into_any_element()
    }
}

fn build_render_image(frame: FrameBuffer) -> Option<Arc<RenderImage>> {
    let rgba = RgbaImage::from_raw(frame.width, frame.height, frame.rgba)?;
    let frame = gpui::ImageFrame::from_rgba(rgba, Duration::ZERO).ok()?;
    Some(Arc::new(RenderImage::from_frames([frame])))
}

pub(super) fn truncate_label(text: &str, max_chars: usize) -> String {
    if text.chars().count() <= max_chars {
        text.to_owned()
    } else {
        let mut out: String = text.chars().take(max_chars.saturating_sub(1)).collect();
        out.push('…');
        out
    }
}

// A slider drag can enqueue many snapshots. Only one writer may use the store's temporary file.
fn save_queue(store: DataStore) -> Option<async_channel::Sender<BrowserData>> {
    let (tx, rx) = async_channel::bounded(1);
    match thread::Builder::new()
        .name("rweb-save-data".into())
        .spawn(move || {
            while let Ok(snapshot) = rx.recv_blocking() {
                if let Err(err) = store.save(&snapshot) {
                    log::warn!("failed to save browser data: {err}");
                }
            }
        }) {
        Ok(_) => Some(tx),
        Err(err) => {
            log::warn!("failed to start persistence worker: {err}");
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ui_browser_view_converts_rgba_to_gpui_bgra() {
        let frame = FrameBuffer {
            width: 2,
            height: 1,
            rgba: vec![53, 132, 228, 255, 240, 128, 16, 64],
        };
        let image = build_render_image(frame);
        assert_eq!(
            image.as_ref().and_then(|image| image.as_bytes(0)),
            Some([228, 132, 53, 255, 16, 128, 240, 64].as_slice())
        );
    }
}
