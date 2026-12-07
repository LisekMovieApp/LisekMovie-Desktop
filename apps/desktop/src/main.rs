//! LisekMovie desktop client.

// No console window for release builds on Windows.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod i18n;

use std::time::Duration;

use tracing_subscriber::EnvFilter;

fn main() -> iced::Result {
    let options = Options::parse();
    if options.version {
        println!("lisekmovie {}", lisek_core::VERSION);
        return Ok(());
    }

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_env("LISEK_LOG")
                .unwrap_or_else(|_| EnvFilter::new("warn,lisekmovie=info")),
        )
        .init();

    if options.smoke_test {
        return smoke_test();
    }

    app::run(options.launch)
}

/// Checks that start-up work (assets, theme, storage paths) succeeds without
/// opening a window. Used by CI on every package.
fn smoke_test() -> iced::Result {
    let checks: [(&str, bool); 3] = [
        (
            "window icon",
            iced::window::icon::from_file_data(lisek_ui::brand::APP_ICON_PNG, None).is_ok(),
        ),
        (
            "ui icons",
            lisek_ui::Icon::Play.bytes().starts_with(b"<svg"),
        ),
        ("app dirs", lisek_storage::AppDirs::resolve().is_ok()),
    ];
    let mut ok = true;
    for (name, passed) in checks {
        println!("{name}: {}", if passed { "ok" } else { "FAILED" });
        ok &= passed;
    }
    if !ok {
        std::process::exit(1);
    }
    println!("smoke test passed");
    Ok(())
}

/// Command-line options. Kept tiny on purpose; no argument-parser dependency.
#[derive(Debug, Default)]
struct Options {
    version: bool,
    smoke_test: bool,
    launch: app::Launch,
}

impl Options {
    fn parse() -> Self {
        let mut options = Options::default();
        let mut args = std::env::args().skip(1);
        while let Some(arg) = args.next() {
            match arg.as_str() {
                "--version" | "-V" => options.version = true,
                "--smoke-test" => options.smoke_test = true,
                "--exit-after-ms" => {
                    options.launch.exit_after = args
                        .next()
                        .and_then(|v| v.parse().ok())
                        .map(Duration::from_millis);
                }
                "--screenshot" => options.launch.screenshot = args.next().map(Into::into),
                "--screen" => options.launch.screen = args.next(),
                _ => {}
            }
        }
        options
    }
}
