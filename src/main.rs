use gpui::{AppContext, Bounds, WindowBounds, WindowOptions, px, size};
use rweb::{
    backend::{EngineHandle, ViewCommand, ViewEvent},
    cli::{self, CliOutcome},
    startpage,
    store::DataStore,
    theme,
    ui::BrowserView,
};
use std::{
    process::ExitCode,
    sync::Arc,
    time::{Duration, Instant},
};

fn run_smoke_test(url: Option<String>) -> ExitCode {
    let engine = match EngineHandle::start() {
        Ok(engine) => engine,
        Err(err) => {
            eprintln!("rweb smoke-test: engine start failed: {err}");
            return ExitCode::FAILURE;
        }
    };
    let rx = engine.events();
    let view_id = 1;
    if let Err(err) = engine.send(ViewCommand::CreateView {
        view_id,
        width: 800,
        height: 600,
        dpr: 1.0,
        is_private: false,
    }) {
        eprintln!("rweb smoke-test: create view failed: {err}");
        return ExitCode::FAILURE;
    }

    let load_cmd = match url {
        Some(target) => ViewCommand::LoadUrl {
            view_id,
            url: startpage::resolve_input(&target),
        },
        None => ViewCommand::LoadHtml {
            view_id,
            html: startpage::newtab_html("#3584e4"),
        },
    };
    if let Err(err) = engine.send(load_cmd) {
        eprintln!("rweb smoke-test: load failed: {err}");
        return ExitCode::FAILURE;
    }

    let deadline = Instant::now() + Duration::from_secs(15);
    let mut got_frame = false;
    let mut title = String::new();
    while Instant::now() < deadline {
        match rx.try_recv() {
            Ok(ViewEvent::Frame { frame, .. }) => {
                let non_zero_pixels = frame
                    .rgba
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .filter(|px| px[0] != 0 || px[1] != 0 || px[2] != 0)
                    .count();
                println!(
                    "rweb smoke-test: received frame {}x{} ({} bytes, {} lit pixels)",
                    frame.width,
                    frame.height,
                    frame.rgba.len(),
                    non_zero_pixels
                );
                if non_zero_pixels > 0 {
                    got_frame = true;
                    break;
                }
            }
            Ok(ViewEvent::TitleChanged { title: t, .. }) => {
                println!("rweb smoke-test: title={t}");
                title = t;
            }
            Ok(ViewEvent::UrlChanged { url: u, .. }) => {
                println!("rweb smoke-test: url={u}");
            }
            Ok(ViewEvent::LoadingChanged { is_loading, .. }) => {
                println!("rweb smoke-test: loading={is_loading}");
            }
            Ok(ViewEvent::LoadFinished { url: u, .. }) => {
                println!("rweb smoke-test: load_finished={u}");
            }
            Ok(ViewEvent::EngineError(msg)) => {
                eprintln!("rweb smoke-test: engine error: {msg}");
                return ExitCode::FAILURE;
            }
            Ok(_) => {}
            Err(_) => {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
    }

    if got_frame {
        if !title.is_empty() {
            println!("rweb smoke-test: title={title}");
        }
        ExitCode::SUCCESS
    } else {
        eprintln!("rweb smoke-test: timed out waiting for Ladybird frame");
        ExitCode::FAILURE
    }
}

fn main() -> ExitCode {
    let outcome = match cli::parse_from_env() {
        Ok(outcome) => outcome,
        Err(err) => {
            eprintln!("rweb: {err}");
            eprintln!("Try 'rweb --help' for usage.");
            return ExitCode::from(2);
        }
    };

    let initial_urls = match outcome {
        CliOutcome::Help => {
            print!("{}", cli::USAGE);
            return ExitCode::SUCCESS;
        }
        CliOutcome::Version => {
            println!("rweb {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        CliOutcome::SmokeTest { url } => return run_smoke_test(url),
        CliOutcome::Launch { urls } => urls,
    };

    let engine = match EngineHandle::start() {
        Ok(engine) => Arc::new(engine),
        Err(err) => {
            eprintln!("rweb: {err}");
            return ExitCode::FAILURE;
        }
    };

    let store = DataStore::default_store();
    let initial_data = store
        .as_ref()
        .and_then(|s| s.load().ok())
        .unwrap_or_default();

    gpui_platform::application()
        .with_assets(meniscus_ui::icons::Assets)
        .run(move |cx| {
            theme::install(cx);

            cx.on_window_closed(|cx, _| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();

            let bounds = Bounds::centered(None, size(px(1280.), px(820.)), cx);
            let options = WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: None,
                app_id: Some("rweb".into()),
                ..Default::default()
            };

            let engine = engine.clone();
            let urls = initial_urls.clone();
            let data = initial_data.clone();
            let task = cx.open_window(options, move |window, cx| {
                cx.new(|cx| BrowserView::new(engine, store, data, urls, window, cx))
            });
            cx.spawn(async move |cx| {
                if let Err(err) = task.await {
                    log::error!("failed to open rweb window: {err}");
                    cx.update(|cx| cx.quit());
                }
            })
            .detach();
        });

    ExitCode::SUCCESS
}
