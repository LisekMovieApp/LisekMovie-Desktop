//! Linux: the keyboard libraries the window needs, loaded from the system or
//! from the copies in `lib/` next to the executable.
//!
//! winit opens `libxkbcommon.so.0` and, on X11, `libxkbcommon-x11.so.0` at
//! run time and panics when one is missing. Many desktops have no
//! `libxkbcommon-x11` (it is not part of a minimal X11 install), so the
//! packages carry copies of it and of `libxcb-xkb.so.1`, which it needs.
//!
//! The system library always wins. A bundled copy is loaded by its full path
//! only when the system has none; it then stays loaded, and winit's later
//! `dlopen` by name finds it, because the loader matches libraries that are
//! already loaded by their soname.

use std::path::{Path, PathBuf};

use libloading::Library;

/// Loaded in this order: each one needs the ones before it.
const XKBCOMMON: &str = "libxkbcommon.so.0";
const XCB_XKB: &str = "libxcb-xkb.so.1";
const XKBCOMMON_X11: &str = "libxkbcommon-x11.so.0";

/// Where one library came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    System,
    Bundled(PathBuf),
}

/// Loads the keyboard libraries for the window. On failure the message says
/// which library is missing and how to get it, for a readable error instead
/// of winit's panic.
pub fn load_keyboard_libraries() -> Result<Vec<(&'static str, Source)>, String> {
    let bundled = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(|dir| dir.join("lib")));
    let mut loaded = Vec::new();

    let source = load(XKBCOMMON, bundled.as_deref()).ok_or_else(|| missing(XKBCOMMON))?;
    loaded.push((XKBCOMMON, source));

    // X11 only; a Wayland session needs neither. Missing here is fatal only
    // when the window will use X11.
    let x11 = load(XCB_XKB, bundled.as_deref())
        .and_then(|xcb| Some((xcb, load(XKBCOMMON_X11, bundled.as_deref())?)));
    match x11 {
        Some((xcb, xkb_x11)) => {
            loaded.push((XCB_XKB, xcb));
            loaded.push((XKBCOMMON_X11, xkb_x11));
        }
        None if uses_x11() => return Err(missing(XKBCOMMON_X11)),
        None => {}
    }
    Ok(loaded)
}

/// Whether winit will open an X11 window: no Wayland session, or X11 asked
/// for with `WINIT_UNIX_BACKEND`.
fn uses_x11() -> bool {
    let set = |name| std::env::var_os(name).is_some_and(|v| !v.is_empty());
    let forced_x11 = std::env::var("WINIT_UNIX_BACKEND").is_ok_and(|v| v == "x11");
    forced_x11 || !set("WAYLAND_DISPLAY")
}

/// Loads `name` from the system, else from `bundled/<name>`. The library
/// stays loaded for the life of the process.
fn load(name: &str, bundled: Option<&Path>) -> Option<Source> {
    // SAFETY: these libraries run no code with side effects when loaded.
    #[allow(unsafe_code)]
    if let Ok(library) = unsafe { Library::new(name) } {
        std::mem::forget(library);
        return Some(Source::System);
    }
    let path = bundled?.join(name);
    if !path.is_file() {
        return None;
    }
    // SAFETY: as above; the file is part of our own package.
    #[allow(unsafe_code)]
    match unsafe { Library::new(&path) } {
        Ok(library) => {
            std::mem::forget(library);
            Some(Source::Bundled(path))
        }
        Err(error) => {
            eprintln!("cannot load {}: {error}", path.display());
            None
        }
    }
}

fn missing(name: &str) -> String {
    let package = match name {
        XKBCOMMON => "libxkbcommon0",
        _ => "libxkbcommon-x11-0",
    };
    format!(
        "LisekMovie cannot open its window: the system library {name} is missing \
         and the copy in the package's lib/ folder could not be loaded.\n\
         Install it with your package manager (Debian/Ubuntu: `sudo apt install {package}`, \
         Fedora: `sudo dnf install libxkbcommon-x11`, Arch: `sudo pacman -S libxkbcommon-x11`), \
         or use the AppImage or .deb package."
    )
}
