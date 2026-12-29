mod smoke;
use gpui::{AppContext, Bounds, WindowBounds, WindowOptions, px, size};
use rweb::{
    backend::EngineHandle,
    cli::{self, CliOutcome},
    store::DataStore,
    theme,
    ui::BrowserView,
};
use std::{process::ExitCode, sync::Arc};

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
        CliOutcome::SmokeTest { url } => return smoke::run_smoke_test(url),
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
                app_owns_titlebar_drag: true,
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
