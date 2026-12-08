//! Run-time loading of the libmpv shared library.
//!
//! libmpv is never linked at build time. The app starts without it, and the
//! player reports a readable error when the library or one of its own
//! dependencies (for example `vulkan-1.dll` on Windows) is missing.
//! See docs/ADR-002-libmpv-distribution.md.

use std::ffi::c_ulong;
use std::fmt;
use std::path::{Path, PathBuf};

/// File name of the libmpv library on the current platform.
#[cfg(windows)]
pub const LIBRARY_NAME: &str = "libmpv-2.dll";
/// File name of the libmpv library on the current platform.
#[cfg(target_os = "macos")]
pub const LIBRARY_NAME: &str = "libmpv.2.dylib";
/// File name of the libmpv library on the current platform.
#[cfg(all(unix, not(target_os = "macos")))]
pub const LIBRARY_NAME: &str = "libmpv.so.2";

/// libmpv client API version, as returned by `mpv_client_api_version`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ApiVersion {
    /// Major version (2 for libmpv 2.x).
    pub major: u16,
    /// Minor version.
    pub minor: u16,
}

impl fmt::Display for ApiVersion {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}", self.major, self.minor)
    }
}

/// Why libmpv could not be used.
#[derive(Debug, thiserror::Error)]
pub enum LoadError {
    /// The library or one of its dependencies could not be loaded.
    #[error("cannot load {library}: {detail}")]
    Load {
        /// Library that was tried (path or bare name).
        library: String,
        /// Message from the operating system loader.
        detail: String,
    },
    /// The library loaded but does not export the libmpv client API.
    #[error("{library} is not a usable libmpv: {detail}")]
    Symbol {
        /// Library that was loaded.
        library: String,
        /// Missing symbol or other detail.
        detail: String,
    },
    /// libmpv is older than the 2.x API this client needs.
    #[error("libmpv API {found} is too old (need 2.x)")]
    TooOld {
        /// Version that was found.
        found: ApiVersion,
    },
}

/// A loaded libmpv library. Kept alive for as long as the player uses it.
pub struct MpvLibrary {
    library: libloading::Library,
    source: String,
    version: ApiVersion,
}

impl fmt::Debug for MpvLibrary {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MpvLibrary")
            .field("source", &self.source)
            .field("version", &self.version)
            .finish_non_exhaustive()
    }
}

impl MpvLibrary {
    /// Loads libmpv, trying `candidates` in order and returning the first that
    /// works. On failure the error of the first candidate file that exists is
    /// returned (the bundled copy and why it did not load, e.g. a missing
    /// system library), else the error of the first candidate.
    pub fn load_first(candidates: &[PathBuf]) -> Result<Self, LoadError> {
        let mut first_error = None;
        let mut existing_error = None;
        for candidate in candidates {
            match Self::load(candidate) {
                Ok(library) => return Ok(library),
                Err(error) => {
                    if candidate.is_absolute() && candidate.exists() && existing_error.is_none() {
                        existing_error = Some(error);
                    } else {
                        first_error.get_or_insert(error);
                    }
                }
            }
        }
        let first_error = existing_error.or(first_error);
        Err(first_error.unwrap_or_else(|| LoadError::Load {
            library: LIBRARY_NAME.to_owned(),
            detail: "no candidate paths".to_owned(),
        }))
    }

    /// Loads libmpv from `path` (a full path or a bare library name that the
    /// system loader resolves) and checks its client API version.
    pub fn load(path: &Path) -> Result<Self, LoadError> {
        let source = path.display().to_string();
        #[cfg(windows)]
        preload_vulkan_loader(path);

        // SAFETY: loading a shared library runs its initializers. libmpv's
        // initializers are side-effect free; the path comes from our own
        // package layout or the system library search, not from user input.
        #[allow(unsafe_code)]
        let library = unsafe { libloading::Library::new(path) }.map_err(|e| LoadError::Load {
            library: source.clone(),
            detail: describe_load_error(path, &e),
        })?;

        // SAFETY: `mpv_client_api_version` has had this exact signature since
        // libmpv 0.x: `unsigned long mpv_client_api_version(void)`.
        #[allow(unsafe_code)]
        let raw = unsafe {
            let api_version: libloading::Symbol<'_, unsafe extern "C" fn() -> c_ulong> = library
                .get(b"mpv_client_api_version\0")
                .map_err(|e| LoadError::Symbol {
                    library: source.clone(),
                    detail: e.to_string(),
                })?;
            api_version()
        };
        let version = ApiVersion {
            major: ((raw >> 16) & 0xffff) as u16,
            minor: (raw & 0xffff) as u16,
        };
        if version.major < 2 {
            return Err(LoadError::TooOld { found: version });
        }
        Ok(Self {
            library,
            source,
            version,
        })
    }

    /// Client API version of the loaded library.
    pub fn version(&self) -> ApiVersion {
        self.version
    }

    /// Where the library was loaded from.
    pub fn source(&self) -> &str {
        &self.source
    }

    /// The underlying library handle, for the player backend.
    pub fn raw(&self) -> &libloading::Library {
        &self.library
    }
}

/// Turns a loader error into a message a user can act on.
fn describe_load_error(path: &Path, error: &libloading::Error) -> String {
    let mut detail = error.to_string();
    let mut source = std::error::Error::source(error);
    while let Some(cause) = source {
        detail.push_str(": ");
        detail.push_str(&cause.to_string());
        source = cause.source();
    }
    if path.is_absolute() && !path.exists() {
        "file not found".to_owned()
    } else if path.exists() {
        #[cfg(windows)]
        let hint = "a library it needs is missing (often vulkan-1.dll)";
        #[cfg(not(windows))]
        let hint = "a library it needs is missing";
        format!("{hint} ({detail})")
    } else {
        detail
    }
}

/// Default places to look for libmpv: next to the executable first (the
/// packaged layout), then the bare name so the system loader can find it.
pub fn default_candidates() -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
    {
        candidates.push(dir.join(LIBRARY_NAME));
        #[cfg(all(unix, not(target_os = "macos")))]
        candidates.push(dir.join("lib").join(LIBRARY_NAME));
        #[cfg(target_os = "macos")]
        candidates.push(dir.join("../Frameworks").join(LIBRARY_NAME));
    }
    candidates.push(PathBuf::from(LIBRARY_NAME));
    // Development fallback: Homebrew's libmpv (GPL build, never bundled).
    #[cfg(target_os = "macos")]
    for prefix in ["/opt/homebrew/lib", "/usr/local/lib"] {
        candidates.push(Path::new(prefix).join(LIBRARY_NAME));
    }
    candidates
}

/// `libmpv-2.dll` imports `vulkan-1.dll`, which GPU drivers install but which
/// may be missing on VMs and old machines. If the system has no Vulkan loader,
/// load the copy bundled in `vulkan/` next to libmpv first, so the import
/// resolves to it. The system loader always wins when present.
#[cfg(windows)]
fn preload_vulkan_loader(libmpv: &Path) {
    use std::sync::OnceLock;
    static PRELOADED: OnceLock<Option<libloading::Library>> = OnceLock::new();
    PRELOADED.get_or_init(|| {
        // SAFETY: the Khronos loader has no side effects on load.
        #[allow(unsafe_code)]
        let system = unsafe {
            libloading::os::windows::Library::load_with_flags(
                "vulkan-1.dll",
                libloading::os::windows::LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
        };
        if let Ok(library) = system {
            return Some(library.into());
        }
        let bundled = libmpv.parent()?.join("vulkan").join("vulkan-1.dll");
        if !bundled.is_file() {
            return None;
        }
        // SAFETY: as above; the path is inside our own package.
        #[allow(unsafe_code)]
        unsafe { libloading::Library::new(bundled) }.ok()
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_library_is_a_load_error() {
        let path = std::env::temp_dir()
            .join("lisek-no-such-dir")
            .join(LIBRARY_NAME);
        let error = MpvLibrary::load(&path).unwrap_err();
        assert!(matches!(error, LoadError::Load { .. }), "{error}");
    }

    #[test]
    fn default_candidates_include_bare_name() {
        let candidates = default_candidates();
        assert!(candidates.contains(&PathBuf::from(LIBRARY_NAME)));
    }
}
