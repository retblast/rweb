use gpui::{App, Global};
use meniscus_client::AppearanceClient;
use meniscus_core::{
    appearance::AppearanceSnapshot,
    theme::{BlurCapability, Color, Meniscus, Preferences, Tokens},
};
use std::thread;

const DEFAULT_ACCENT: u32 = 0x3584e4;

pub struct Theme {
    pub accent: u32,
    pub blur: bool,
    pub reduced_motion: bool,
    pub reduced_transparency: bool,
    pub high_contrast: bool,
}

impl Global for Theme {}

impl Default for Theme {
    fn default() -> Self {
        Self {
            accent: DEFAULT_ACCENT,
            blur: false,
            reduced_motion: false,
            reduced_transparency: false,
            high_contrast: false,
        }
    }
}

impl Theme {
    pub fn accent_hex(&self) -> String {
        format!("#{:06x}", self.accent & 0x00ff_ffff)
    }

    pub fn tokens(&self, sys_reduce_motion: bool) -> Tokens {
        meniscus_tokens(
            self.accent,
            self.reduced_motion || sys_reduce_motion,
            self.high_contrast,
            self.reduced_transparency,
            self.blur,
        )
    }

    fn apply_snapshot(&mut self, snapshot: &AppearanceSnapshot) -> bool {
        let mut changed = false;
        if let Some(color) = snapshot.accent {
            let rgb = (u32::from(color.red) << 16)
                | (u32::from(color.green) << 8)
                | u32::from(color.blue);
            if self.accent != rgb {
                self.accent = rgb;
                changed = true;
            }
        }
        if self.reduced_motion != snapshot.reduced_motion {
            self.reduced_motion = snapshot.reduced_motion;
            changed = true;
        }
        if self.reduced_transparency != snapshot.reduced_transparency {
            self.reduced_transparency = snapshot.reduced_transparency;
            changed = true;
        }
        if self.high_contrast != snapshot.high_contrast {
            self.high_contrast = snapshot.high_contrast;
            changed = true;
        }
        changed
    }
}

pub fn meniscus_tokens(
    accent: u32,
    reduced_motion: bool,
    high_contrast: bool,
    reduced_transparency: bool,
    compositor_blur: bool,
) -> Tokens {
    let color = Color::from_rgb(
        ((accent >> 16) & 0xff) as u8,
        ((accent >> 8) & 0xff) as u8,
        (accent & 0xff) as u8,
    );
    let prefs = Preferences {
        accent: Some(color),
        reduced_motion,
        high_contrast,
        reduced_transparency,
        compositor_blur: if compositor_blur {
            BlurCapability::Supported
        } else {
            BlurCapability::Unsupported
        },
        ..Default::default()
    };
    Tokens::new(Meniscus::default(), prefs)
}

pub fn install(cx: &mut App) {
    cx.set_global(Theme::default());

    let (blur_tx, blur_rx) = async_channel::bounded(1);
    if let Err(err) = thread::Builder::new()
        .name("rweb-blur".into())
        .spawn(move || crate::blur::monitor(blur_tx))
    {
        log::warn!("failed to start Wayland blur monitor: {err}");
    }

    cx.spawn(async move |cx| {
        while let Ok(blur) = blur_rx.recv().await {
            cx.update(|cx| {
                if cx.global::<Theme>().blur != blur {
                    cx.global_mut::<Theme>().blur = blur;
                    cx.refresh_windows();
                }
            });
        }
    })
    .detach();

    let (snap_tx, snap_rx) = async_channel::bounded::<AppearanceSnapshot>(4);
    if let Ok(client) = AppearanceClient::spawn()
        && let Err(err) = thread::Builder::new()
            .name("rweb-appearance".into())
            .spawn(move || {
                while let Some(snapshot) = client.recv_blocking() {
                    if snap_tx.force_send(snapshot).is_err() {
                        return;
                    }
                }
            })
    {
        log::warn!("failed to start appearance bridge: {err}");
    }

    cx.spawn(async move |cx| {
        while let Ok(snapshot) = snap_rx.recv().await {
            cx.update(|cx| {
                if cx.global_mut::<Theme>().apply_snapshot(&snapshot) {
                    cx.refresh_windows();
                }
            });
        }
    })
    .detach();
}
