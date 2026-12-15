//! Facts about the machine that size caches and pick the renderer.

/// Physical memory of the machine in bytes, `None` if unknown.
pub fn total_memory() -> Option<u64> {
    imp::total_memory()
}

/// Whether the machine has a GPU the window can use. `false` only when it
/// clearly has none (Linux without a DRM render node: wgpu would draw with a
/// software GPU, which is slower than tiny-skia and takes ~140 MB more).
/// `true` when unknown.
pub fn has_gpu() -> bool {
    imp::has_gpu()
}

#[cfg(target_os = "linux")]
mod imp {
    pub fn total_memory() -> Option<u64> {
        let meminfo = std::fs::read_to_string("/proc/meminfo").ok()?;
        parse_meminfo(&meminfo)
    }

    /// `MemTotal:  16303648 kB` in bytes.
    pub fn parse_meminfo(text: &str) -> Option<u64> {
        let line = text.lines().find(|l| l.starts_with("MemTotal:"))?;
        let kib: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
        Some(kib * 1024)
    }

    pub fn has_gpu() -> bool {
        // GPU drivers (Mesa, NVIDIA) open render nodes; no node, no GPU.
        // `LIBGL_ALWAYS_SOFTWARE` says the user wants software drawing.
        if std::env::var_os("LIBGL_ALWAYS_SOFTWARE").is_some_and(|v| v != "0") {
            return false;
        }
        match std::fs::read_dir("/dev/dri") {
            Ok(entries) => entries
                .flatten()
                .any(|e| e.file_name().to_string_lossy().starts_with("renderD")),
            Err(_) => false,
        }
    }
}

#[cfg(target_os = "macos")]
mod imp {
    pub fn total_memory() -> Option<u64> {
        let mut bytes: u64 = 0;
        let mut size = std::mem::size_of::<u64>();
        // SAFETY: `hw.memsize` is a u64; the pointers are valid for its size.
        #[allow(unsafe_code)]
        let code = unsafe {
            libc::sysctlbyname(
                c"hw.memsize".as_ptr(),
                (&raw mut bytes).cast(),
                &raw mut size,
                std::ptr::null_mut(),
                0,
            )
        };
        (code == 0 && bytes > 0).then_some(bytes)
    }

    /// Every Mac has a GPU Metal can use.
    pub fn has_gpu() -> bool {
        true
    }
}

#[cfg(windows)]
mod imp {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

    pub fn total_memory() -> Option<u64> {
        // SAFETY: MEMORYSTATUSEX is plain data; zeroed is a valid value.
        #[allow(unsafe_code)]
        let mut status: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
        status.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
        // SAFETY: `status` is valid and its `dwLength` is set, as required.
        #[allow(unsafe_code)]
        let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
        (ok != 0 && status.ullTotalPhys > 0).then_some(status.ullTotalPhys)
    }

    /// Unknown without starting a graphics API; wgpu's own fallback stays.
    pub fn has_gpu() -> bool {
        true
    }
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
mod imp {
    pub fn total_memory() -> Option<u64> {
        None
    }

    pub fn has_gpu() -> bool {
        true
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn total_memory_is_plausible() {
        // CI machines have between 1 GiB and 1 TiB.
        if let Some(bytes) = super::total_memory() {
            assert!((1 << 30..1 << 40).contains(&bytes), "{bytes}");
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn meminfo_is_parsed() {
        let text = "MemTotal:       16303648 kB\nMemFree:        1 kB\n";
        assert_eq!(super::imp::parse_meminfo(text), Some(16_303_648 * 1024));
        assert_eq!(super::imp::parse_meminfo("nothing"), None);
    }
}
