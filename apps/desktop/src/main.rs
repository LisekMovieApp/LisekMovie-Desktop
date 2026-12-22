//! LisekMovie desktop client.

// No console window for release builds on Windows.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod app;
mod audio;
mod audiobook;
mod books;
mod browse;
mod discovery;
mod downloads;
mod i18n;
mod images;
mod live;
mod log_buffer;
mod media;
mod music;
mod names;
mod reader;
mod services;
mod settings;
mod stats;
mod system;
#[cfg(all(unix, not(target_os = "macos")))]
mod system_libs;
mod together;
mod updater;
mod watch;

use std::time::Duration;

use tracing_subscriber::EnvFilter;

fn main() -> iced::Result {
    let options = Options::parse();
    if options.version {
        println!("lisekmovie {}", lisek_core::VERSION);
        return Ok(());
    }

    // Must run before any other thread exists (see `select_renderer`).
    let renderer = select_renderer(options.renderer.as_deref());

    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_env("LISEK_LOG")
                .unwrap_or_else(|_| EnvFilter::new("warn,lisekmovie=info")),
        )
        // Also kept in memory for bug reports (`log_buffer`).
        .with_writer(log_buffer::Tee)
        .init();
    if let Some(reason) = renderer {
        tracing::info!("software renderer chosen: {reason}");
    }

    if options.smoke_test {
        return smoke_test();
    }
    if options.check_player {
        return check_player();
    }
    if options.check_libraries {
        return check_libraries();
    }

    // winit panics when a keyboard library is missing; say what is missing.
    #[cfg(all(unix, not(target_os = "macos")))]
    if let Err(message) = keyboard_libraries() {
        eprintln!("{message}");
        std::process::exit(1);
    }

    let result = app::run(options.launch);
    // A downloaded update goes in place once the window is gone.
    updater::finish();
    result
}

/// Picks the Iced renderer by setting `ICED_BACKEND`, the only knob Iced 0.14
/// offers. Order: `--renderer`, then `LISEK_RENDERER`, then an explicit
/// `ICED_BACKEND`, then the saved setting, then the default.
///
/// The default ("automatic") is the GPU renderer (wgpu) with the software
/// renderer (tiny-skia) as fallback: tiny-skia uses ~140 MB less memory but
/// cannot scroll a page of posters as smoothly. Automatic picks tiny-skia
/// first when the machine has no GPU (wgpu would draw on the CPU anyway) or
/// little memory; see [`software_reason`] and docs/PERF.md.
///
/// Returns why tiny-skia was picked automatically, for the log.
fn select_renderer(cli: Option<&str>) -> Option<&'static str> {
    let mut auto = None;
    let choice = cli
        .map(str::to_owned)
        .or_else(|| std::env::var("LISEK_RENDERER").ok());
    let backends = match choice.as_deref() {
        Some("gpu" | "wgpu") => "wgpu,tiny-skia",
        Some("software" | "tiny-skia") => "tiny-skia,wgpu",
        Some(other) => {
            eprintln!("unknown renderer {other:?}, expected `software` or `gpu`");
            "wgpu,tiny-skia"
        }
        None if std::env::var_os("ICED_BACKEND").is_some() => return None,
        None => match saved_renderer() {
            Some("software") => "tiny-skia,wgpu",
            Some(_) => "wgpu,tiny-skia",
            None => match software_reason(system::total_memory(), system::has_gpu()) {
                Some(reason) => {
                    auto = Some(reason);
                    "tiny-skia,wgpu"
                }
                None => "wgpu,tiny-skia",
            },
        },
    };
    // SAFETY: called at the very start of `main`, before logging, Iced or any
    // other code could have spawned a thread that reads the environment.
    #[allow(unsafe_code)]
    unsafe {
        std::env::set_var("ICED_BACKEND", backends);
    }
    auto
}

/// Why the automatic choice is the software renderer, `None` for the GPU
/// one. `memory`: physical memory in bytes.
fn software_reason(memory: Option<u64>, has_gpu: bool) -> Option<&'static str> {
    // "4 GB" machines report a little less; 4.5 GiB leaves room for that.
    const LOW_MEMORY: u64 = 4 * 1024 * 1024 * 1024 + 512 * 1024 * 1024;
    if !has_gpu {
        Some("no GPU")
    } else if memory.is_some_and(|bytes| bytes <= LOW_MEMORY) {
        Some("4 GB of memory or less")
    } else {
        None
    }
}

/// Renderer chosen in the settings screen, if any.
fn saved_renderer() -> Option<&'static str> {
    let dir = services::config_dir().ok()?;
    lisek_storage::Settings::load(&dir).renderer.as_arg()
}

/// Loads the keyboard libraries the window needs (Linux), logging the ones
/// taken from the package's `lib/` folder.
#[cfg(all(unix, not(target_os = "macos")))]
fn keyboard_libraries() -> Result<(), String> {
    for (name, source) in system_libs::load_keyboard_libraries()? {
        if let system_libs::Source::Bundled(path) = source {
            tracing::info!(%name, path = %path.display(), "bundled library loaded");
        }
    }
    Ok(())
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

/// Loads libmpv the way the player will and reports the result. Exit code 2
/// means the player is unavailable; the app itself still works without it.
fn check_player() -> iced::Result {
    match lisek_player::mpv_lib::MpvLibrary::load_first(&lisek_player::mpv_lib::default_candidates())
    {
        Ok(library) => {
            println!(
                "libmpv API {} loaded from {}",
                library.version(),
                library.source()
            );
            Ok(())
        }
        Err(error) => {
            println!("player unavailable: {error}");
            std::process::exit(2);
        }
    }
}

/// Loads the libraries the window needs and says where each came from, without
/// opening a window. Used by CI on the Linux packages.
fn check_libraries() -> iced::Result {
    #[cfg(all(unix, not(target_os = "macos")))]
    match system_libs::load_keyboard_libraries() {
        Ok(loaded) => {
            for (name, source) in loaded {
                match source {
                    system_libs::Source::System => println!("{name}: system"),
                    system_libs::Source::Bundled(path) => {
                        println!("{name}: bundled ({})", path.display());
                    }
                }
            }
        }
        Err(message) => {
            println!("{message}");
            std::process::exit(1);
        }
    }
    Ok(())
}

/// Command-line options. Kept tiny on purpose; no argument-parser dependency.
#[derive(Debug, Default)]
struct Options {
    version: bool,
    smoke_test: bool,
    check_player: bool,
    check_libraries: bool,
    renderer: Option<String>,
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
                "--check-player" => options.check_player = true,
                "--check-libraries" => options.check_libraries = true,
                "--exit-after-ms" => {
                    options.launch.exit_after = args
                        .next()
                        .and_then(|v| v.parse().ok())
                        .map(Duration::from_millis);
                }
                "--screenshot" => options.launch.screenshot = args.next().map(Into::into),
                "--renderer" => options.renderer = args.next(),
                "--screen" => options.launch.screen = args.next(),
                _ => {}
            }
        }
        options
    }
}

#[cfg(test)]
mod tests {
    use super::software_reason;

    #[test]
    fn automatic_renderer() {
        const GIB: u64 = 1024 * 1024 * 1024;
        assert_eq!(software_reason(Some(16 * GIB), true), None);
        assert_eq!(software_reason(None, true), None);
        assert!(software_reason(Some(16 * GIB), false).is_some());
        assert!(software_reason(Some(4 * GIB - (300 << 20)), true).is_some());
        assert_eq!(software_reason(Some(8 * GIB), true), None);
    }
}
