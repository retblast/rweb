use crate::{
    backend::{
        EngineHandle, FrameBuffer, MouseButton as LMouseButton, MouseEventType, ViewCommand,
        ViewEvent, ViewId,
    },
    startpage::{self, NEWTAB_URL},
    store::{BrowserData, DataStore},
    theme::Theme,
    ui::keys,
};
use gpui::{
    AnyElement, Context, Entity, FocusHandle, Focusable, InteractiveElement, IntoElement,
    KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, Render, RenderImage,
    ScrollDelta, ScrollEvent, SharedString, Window, canvas, div, img, prelude::*, px,
};
use image::{Frame, RgbaImage};
use meniscus_core::theme::{SurfaceTag, Tokens};
use meniscus_ui::{
    button, compositor, controls,
    icons::{self, IconName},
    materials,
    text_input::{Input, InputState},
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
    is_loading: bool,
    zoom: f64,
    hover_link: Option<String>,
    bg_rgb: [u8; 3],
    frame: Option<Arc<RenderImage>>,
    frame_size: (u32, u32),
}

impl TabState {
    fn new(id: ViewId, url: String) -> Self {
        let title = if url == NEWTAB_URL {
            "New Tab".to_owned()
        } else {
            url.clone()
        };
        Self {
            id,
            url,
            title,
            is_loading: false,
            zoom: 1.0,
            hover_link: None,
            bg_rgb: [15, 22, 28],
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
    next_view_id: ViewId,
    omnibox: Entity<InputState>,
    find_input: Entity<InputState>,
    viewport_focus: FocusHandle,
    viewport_origin: Rc<Cell<(f32, f32)>>,
    viewport_size: Rc<Cell<(u32, u32)>>,
    last_sent_size: (u32, u32),
    find_open: bool,
    find_status: String,
    drawer_open: bool,
    drawer_tab: DrawerTab,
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

        let mut view = Self {
            engine: engine.clone(),
            store: store.map(Arc::new),
            data,
            tabs: Vec::new(),
            active_tab: 0,
            next_view_id: 1,
            omnibox,
            find_input,
            viewport_focus: cx.focus_handle(),
            viewport_origin: Rc::new(Cell::new((0., 116.))),
            viewport_size: Rc::new(Cell::new((1256, 680))),
            last_sent_size: (1256, 680),
            find_open: false,
            find_status: String::new(),
            drawer_open: false,
            drawer_tab: DrawerTab::Bookmarks,
            toast: None,
        };

        let urls = if initial_urls.is_empty() {
            vec![NEWTAB_URL.to_owned()]
        } else {
            initial_urls
        };
        for url in urls {
            let resolved = startpage::resolve_input(&url);
            view.create_tab_internal(resolved, false, window, cx);
        }
        view.active_tab = 0;
        view.sync_omnibox_from_active(window, cx);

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

    fn persist_data(&self) {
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

    fn create_tab_internal(
        &mut self,
        url: String,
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
        }) {
            self.show_toast("Engine Error", err.to_string(), cx);
            return;
        }

        let tab = TabState::new(view_id, url.clone());
        self.tabs.push(tab);
        if switch_to {
            self.active_tab = self.tabs.len().saturating_sub(1);
        }
        self.load_in_view(view_id, &url, cx);
        self.sync_omnibox_from_active(window, cx);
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
        if self.tabs.is_empty() {
            self.create_tab_internal(NEWTAB_URL.to_owned(), true, window, cx);
        } else if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len() - 1;
        } else if index < self.active_tab {
            self.active_tab = self.active_tab.saturating_sub(1);
        }
        self.sync_omnibox_from_active(window, cx);
        cx.notify();
    }

    fn switch_tab(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        if index < self.tabs.len() && self.active_tab != index {
            self.active_tab = index;
            self.sync_omnibox_from_active(window, cx);
            cx.notify();
        }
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
        let Some(tab) = self.active_tab_mut() else {
            return;
        };
        let view_id = tab.id;
        tab.url = resolved.clone();
        if resolved == NEWTAB_URL {
            tab.title = "New Tab".to_owned();
        }
        self.load_in_view(view_id, &resolved, cx);
        self.omnibox.update(cx, |input, cx| {
            input.set_value(resolved, window, cx);
        });
        window.focus(&self.viewport_focus, cx);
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
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == view_id) {
                    tab.title = title;
                    cx.notify();
                }
            }
            ViewEvent::UrlChanged { view_id, url } => {
                let is_active = self.active_tab_ref().is_some_and(|t| t.id == view_id);
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == view_id) {
                    if !url.starts_with("data:") && !url.is_empty() {
                        tab.url = url;
                    }
                    if is_active {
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
                if let Some(tab) = self.tabs.iter_mut().find(|t| t.id == view_id) {
                    tab.is_loading = false;
                    let title = tab.display_title();
                    if !url.starts_with("data:") && !url.is_empty() {
                        tab.url = url.clone();
                        self.data.record_visit(url, title);
                        self.persist_data();
                    }
                    cx.notify();
                }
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

        if mods.control && key.eq_ignore_ascii_case("l")
            || mods.alt && key.eq_ignore_ascii_case("d")
        {
            let focus = self.omnibox.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
            cx.stop_propagation();
            return;
        }
        if mods.control && key.eq_ignore_ascii_case("t") {
            self.create_tab_internal(NEWTAB_URL.to_owned(), true, window, cx);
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
            if let Some(tab) = self.active_tab_ref() {
                let _ = self.engine.send(ViewCommand::GoBack { view_id: tab.id });
            }
            cx.stop_propagation();
            return;
        }
        if mods.alt && key.eq_ignore_ascii_case("right") {
            if let Some(tab) = self.active_tab_ref() {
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
            let engine = self.engine.clone();
            if let Some(tab) = self.active_tab_mut() {
                tab.zoom = (tab.zoom + 0.1).min(3.0);
                let _ = engine.send(ViewCommand::SetZoom {
                    view_id: tab.id,
                    zoom: tab.zoom,
                });
                cx.notify();
            }
            cx.stop_propagation();
            return;
        }
        if mods.control && key == "-" {
            let engine = self.engine.clone();
            if let Some(tab) = self.active_tab_mut() {
                tab.zoom = (tab.zoom - 0.1).max(0.5);
                let _ = engine.send(ViewCommand::SetZoom {
                    view_id: tab.id,
                    zoom: tab.zoom,
                });
                cx.notify();
            }
            cx.stop_propagation();
            return;
        }
        if mods.control && key == "0" {
            let engine = self.engine.clone();
            if let Some(tab) = self.active_tab_mut() {
                tab.zoom = 1.0;
                let _ = engine.send(ViewCommand::ResetZoom { view_id: tab.id });
                cx.notify();
            }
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
            if self.find_open {
                self.find_open = false;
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

        if !omnibox_focused
            && !find_focused
            && let Some(tab) = self.active_tab_ref()
        {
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

    fn forward_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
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
        let omnibox_focused = self.omnibox.read(cx).focus_handle(cx).is_focused(window);
        let active_url = self
            .active_tab_ref()
            .map(|t| t.url.clone())
            .unwrap_or_default();
        let is_loading = self.active_tab_ref().is_some_and(|t| t.is_loading);
        let is_secure = self.active_tab_ref().is_some_and(TabState::is_secure);
        let is_bookmarked = self.data.is_bookmarked(&active_url);

        let mut tab_strip = div()
            .id("rweb-tab-strip")
            .flex()
            .items_center()
            .gap(px(6.))
            .overflow_hidden();

        for (index, tab) in self.tabs.iter().enumerate() {
            let selected = index == self.active_tab;
            let title = tab.display_title();
            let short_title = truncate_label(&title, 24);
            let loading_dot = tab.is_loading;

            let label_el = div()
                .flex()
                .items_center()
                .gap(px(6.))
                .when(loading_dot, |el| {
                    el.child(div().w(px(6.)).h(px(6.)).rounded_full().bg(accent))
                })
                .child(div().text_xs().text_color(ink).child(short_title));

            tab_strip = tab_strip.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(2.))
                    .child(button::button(
                        SharedString::from(format!("rweb-tab-{index}")),
                        SharedString::from(title),
                        label_el,
                        Some(selected),
                        true,
                        tokens,
                        cx.listener(move |this, _, window, cx| {
                            this.switch_tab(index, window, cx);
                        }),
                    ))
                    .when(self.tabs.len() > 1, |el| {
                        el.child(button::icon_button(
                            SharedString::from(format!("rweb-tab-close-{index}")),
                            "Close tab",
                            icons::sized_icon(IconName::X, 12., muted),
                            None,
                            true,
                            tokens,
                            cx.listener(move |this, _, window, cx| {
                                this.close_tab(index, window, cx);
                            }),
                        ))
                    }),
            );
        }

        tab_strip = tab_strip.child(button::icon_button(
            "rweb-new-tab",
            "New tab",
            div().text_sm().text_color(ink).child("+"),
            None,
            true,
            tokens,
            cx.listener(|this, _, window, cx| {
                this.create_tab_internal(NEWTAB_URL.to_owned(), true, window, cx);
                let focus = this.omnibox.read(cx).focus_handle(cx);
                window.focus(&focus, cx);
            }),
        ));

        let lock_icon = if is_secure {
            icons::sized_icon(IconName::Lock, 13., accent)
        } else {
            icons::sized_icon(IconName::Info, 13., muted)
        };

        let omnibox_field = controls::field("rweb-omnibox".into(), omnibox_focused, tokens)
            .flex_1()
            .flex()
            .items_center()
            .gap(px(8.))
            .px(px(12.))
            .h(px(36.))
            .child(lock_icon)
            .child(div().flex_1().child(Input::new(&self.omnibox)));

        let reload_label = if is_loading { "x" } else { "↻" };
        let toolbar = div()
            .id("rweb-toolbar")
            .flex()
            .items_center()
            .gap(px(6.))
            .child(button::icon_button(
                "rweb-nav-back",
                "Back",
                icons::sized_icon(IconName::ArrowLeft, 15., ink),
                None,
                true,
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
                icons::sized_icon(IconName::ChevronRight, 15., ink),
                None,
                true,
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
                div().text_sm().text_color(ink).child(reload_label),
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
                "rweb-bookmark-btn",
                "Bookmark",
                div()
                    .text_sm()
                    .text_color(if is_bookmarked { accent } else { muted })
                    .child(if is_bookmarked { "★" } else { "☆" }),
                Some(is_bookmarked),
                true,
                tokens,
                cx.listener(|this, _, _, cx| {
                    this.toggle_bookmark(cx);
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
        div()
            .id("rweb-chrome")
            .relative()
            .flex()
            .flex_col()
            .gap(px(8.))
            .p(px(10.))
            .rounded(px(tokens.radii.container))
            .bg(frost_bg)
            .child(compositor::surface_hint(
                tokens.radii.container,
                SurfaceTag::Frost,
                prefs,
            ))
            .child(tab_strip)
            .child(toolbar)
            .when(is_loading, |el| {
                el.child(div().h(px(2.)).w_full().rounded_full().bg(accent))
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

        let frame_el = self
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

        let mut container = div()
            .id("rweb-viewport")
            .relative()
            .flex_1()
            .overflow_hidden()
            .rounded(px(tokens.radii.container))
            .bg(bg_color)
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
            .child(frame_el);

        if let Some(link) = self.active_tab_ref().and_then(|t| t.hover_link.clone()) {
            let short = truncate_label(&link, 72);
            container = container.child(div().absolute().left(px(12.)).bottom(px(12.)).child(
                widget::pill("rweb-status-pill", link, IconName::Info, short, tokens),
            ));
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

    fn render_drawer(&self, tokens: &Tokens, cx: &mut Context<Self>) -> AnyElement {
        let (frost_bg, ink, muted) = materials::frost_palette(tokens);
        let zoom_pct = self
            .active_tab_ref()
            .map_or(100, |t| (t.zoom * 100.0).round() as i32);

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

        let zoom_row = div()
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
                            let engine = this.engine.clone();
                            if let Some(tab) = this.active_tab_mut() {
                                tab.zoom = (tab.zoom - 0.1).max(0.5);
                                let _ = engine.send(ViewCommand::SetZoom {
                                    view_id: tab.id,
                                    zoom: tab.zoom,
                                });
                                cx.notify();
                            }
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
                            let engine = this.engine.clone();
                            if let Some(tab) = this.active_tab_mut() {
                                tab.zoom = (tab.zoom + 0.1).min(3.0);
                                let _ = engine.send(ViewCommand::SetZoom {
                                    view_id: tab.id,
                                    zoom: tab.zoom,
                                });
                                cx.notify();
                            }
                        }),
                    )),
            );

        let mut list = div().flex().flex_col().gap(px(4.)).overflow_hidden();
        match self.drawer_tab {
            DrawerTab::Bookmarks => {
                if self.data.bookmarks.is_empty() {
                    list = list.child(div().text_xs().text_color(muted).child("No bookmarks yet."));
                } else {
                    for (i, item) in self.data.bookmarks.iter().take(20).enumerate() {
                        let url = item.url.clone();
                        let label = truncate_label(&item.title, 34);
                        list = list.child(button::button(
                            SharedString::from(format!("rweb-bm-{i}")),
                            SharedString::from(item.url.clone()),
                            div().text_xs().text_color(ink).child(label),
                            None,
                            true,
                            tokens,
                            cx.listener(move |this, _, window, cx| {
                                this.drawer_open = false;
                                this.navigate_active(&url, window, cx);
                            }),
                        ));
                    }
                }
            }
            DrawerTab::History => {
                if self.data.history.is_empty() {
                    list = list.child(div().text_xs().text_color(muted).child("No history yet."));
                } else {
                    for (i, item) in self.data.history.iter().take(25).enumerate() {
                        let url = item.url.clone();
                        let label = truncate_label(&item.title, 34);
                        list = list.child(button::button(
                            SharedString::from(format!("rweb-hist-{i}")),
                            SharedString::from(item.url.clone()),
                            div().text_xs().text_color(ink).child(label),
                            None,
                            true,
                            tokens,
                            cx.listener(move |this, _, window, cx| {
                                this.drawer_open = false;
                                this.navigate_active(&url, window, cx);
                            }),
                        ));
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
            .w(px(300.))
            .p(px(12.))
            .flex()
            .flex_col()
            .gap(px(10.))
            .rounded(px(tokens.radii.container))
            .bg(frost_bg)
            .child(header)
            .child(zoom_row)
            .child(list)
            .into_any_element()
    }
}

impl Render for BrowserView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let tokens = self.tokens(window, cx);
        compositor::configure_window(window, &tokens, true);
        self.last_sent_size = self.viewport_size.get();

        let (shell_bg, _, _) = materials::frost_palette(&tokens);
        div()
            .id("rweb-shell")
            .size_full()
            .p(px(10.))
            .flex()
            .flex_col()
            .gap(px(8.))
            .bg(shell_bg)
            .on_key_down(cx.listener(Self::handle_global_keydown))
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
