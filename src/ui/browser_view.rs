use crate::{
    backend::{CursorKind, EngineHandle, FrameBuffer, ViewCommand, ViewEvent, ViewId},
    startpage::{self, NEWTAB_URL},
    store::{BrowserData, DataStore, SavedTab},
    theme::Theme,
    ui::palette::{self, PaletteAction},
};
use gpui::{
    AnyElement, ClipboardItem, Context, CursorStyle, Entity, FocusHandle, Focusable,
    InteractiveElement, IntoElement, MouseButton, Render, RenderImage, SharedString, Window,
    canvas, div, img, prelude::*, px,
};
use image::{Frame, RgbaImage};
use meniscus_core::theme::Tokens;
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

pub(super) struct TabState {
    pub(super) id: ViewId,
    pub(super) url: String,
    pub(super) title: String,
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
    pub(super) frame_size: (u32, u32),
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
            frame_size: (0, 0),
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
    pub(super) palette_input: Entity<InputState>,
    pub(super) pressed_keys: std::collections::HashMap<String, ViewId>,
    pub(super) viewport_focus: FocusHandle,
    pub(super) viewport_origin: Rc<Cell<(f32, f32)>>,
    pub(super) viewport_size: Rc<Cell<(u32, u32)>>,
    pub(super) last_sent_size: (u32, u32),
    pub(super) find_open: bool,
    pub(super) find_status: String,
    pub(super) drawer_open: bool,
    pub(super) drawer_tab: DrawerTab,
    pub(super) palette_open: bool,
    pub(super) site_info_open: bool,
    pub(super) context_menu_pos: Option<(f32, f32)>,
    pending_window_title: Option<String>,
    pub(super) toast: Option<ToastBanner>,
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
            saves: store.and_then(save_queue),
            data,
            tabs: Vec::new(),
            tab_reveal: tab::GroupedTabReveal::default(),
            active_tab: 0,
            split_tab: None,
            next_view_id: 1,
            omnibox,
            find_input: find_input.clone(),
            library_filter: library_filter.clone(),
            palette_input: palette_input.clone(),
            pressed_keys: Default::default(),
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

    pub(super) fn execute_palette_action(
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

        div()
            .id("rweb-shell")
            .size_full()
            .flex()
            .flex_col()
            .on_modifiers_changed(cx.listener(|_, _, _, cx| cx.notify()))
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
