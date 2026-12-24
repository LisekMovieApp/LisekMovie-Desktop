//! Installing a new version from GitHub Releases.
//!
//! How the app was installed decides what is downloaded and how it is put in
//! place:
//!
//! | Installation | Package | Applied |
//! |---|---|---|
//! | Windows portable (marker file) | `…-windows-<arch>-portable.zip` | files swapped in place |
//! | Windows installer | `…-windows-<arch>-setup.msi` | `msiexec /passive` after the app exits |
//! | Linux AppImage (`$APPIMAGE`) | `…-linux-<arch>.AppImage` | file swapped in place |
//! | Linux `.deb` (`/opt/lisekmovie`) | `lisekmovie_<v>_<debarch>.deb` | `pkexec apt-get install` after the app exits |
//! | Linux tar.gz folder | `…-linux-<arch>.tar.gz` | files swapped in place |
//! | macOS `.app` | `…-macos-<arch>.dmg` | bundle swapped in place |
//!
//! Every download is checked first: the release's `SHA256SUMS` must be signed
//! by one of [`PUBLIC_KEYS`], and the package must match it.
//! Packages are downloaded and unpacked while the app runs; the swap happens
//! when the app closes (or restarts for the update), and the next start
//! removes what the swap left behind.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use lisek_core::ClientInfo;
use lisek_core::updates::{self, ChecksumError, Release, SignatureError, UpdateKeys};

/// Suffix of a file or bundle replaced by an update; removed at the next start.
const OLD: &str = ".lisek-old";
/// Folder (in the installation) where an update is unpacked.
const STAGING: &str = ".lisek-update";

/// The keys that may sign releases: main and spare. The owner makes them and
/// keeps the private halves; see `docs/RELEASE_SIGNING.md`.
const PUBLIC_KEYS: [&str; 2] = [
    include_str!("../../../assets/update-keys/main.pub"),
    include_str!("../../../assets/update-keys/spare.pub"),
];

/// Why an update was not prepared.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum PrepareError {
    #[error(transparent)]
    Signature(#[from] SignatureError),
    #[error("{0}")]
    Other(String),
}

impl From<String> for PrepareError {
    fn from(text: String) -> Self {
        Self::Other(text)
    }
}

impl From<&str> for PrepareError {
    fn from(text: &str) -> Self {
        Self::Other(text.to_owned())
    }
}

/// How this copy of the app is installed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Install {
    /// A folder the app may rewrite: Windows portable zip or Linux tar.gz.
    Folder(PathBuf),
    /// A Linux AppImage file.
    AppImage(PathBuf),
    /// A macOS application bundle.
    MacApp(PathBuf),
    /// The Windows installer (MSI).
    Msi,
    /// The Debian package.
    Deb,
    /// A development build or an unknown layout: updates are manual.
    Manual,
}

impl Install {
    /// Detects the installation of the running executable.
    pub fn detect() -> Self {
        let Ok(exe) = std::env::current_exe().and_then(|p| p.canonicalize()) else {
            return Self::Manual;
        };
        let Some(dir) = exe.parent().map(Path::to_path_buf) else {
            return Self::Manual;
        };
        if cfg!(target_os = "windows") {
            if dir.join(lisek_storage::PORTABLE_MARKER).is_file() {
                return Self::Folder(dir);
            }
            if dir.join("libmpv-2.dll").is_file() {
                return Self::Msi;
            }
            return Self::Manual;
        }
        if cfg!(target_os = "macos") {
            // …/LisekMovie.app/Contents/MacOS/lisekmovie
            let bundle = dir.parent().and_then(Path::parent);
            return match bundle {
                Some(b) if b.extension().is_some_and(|e| e == "app") => {
                    Self::MacApp(b.to_path_buf())
                }
                _ => Self::Manual,
            };
        }
        if let Some(image) = std::env::var_os("APPIMAGE").map(PathBuf::from)
            && image.is_file()
        {
            return Self::AppImage(image);
        }
        if dir == Path::new("/opt/lisekmovie") {
            return Self::Deb;
        }
        if dir.join("lib/libmpv.so.2").is_file() && dir.join("THIRD_PARTY_LICENSES.md").is_file() {
            return Self::Folder(dir);
        }
        Self::Manual
    }

    /// File name of the package that updates this installation to `version`.
    pub fn package(&self, version: &str) -> Option<String> {
        let arch = std::env::consts::ARCH;
        let windows = cfg!(target_os = "windows");
        Some(match self {
            Self::Folder(_) if windows => {
                format!("lisekmovie-{version}-windows-{arch}-portable.zip")
            }
            Self::Folder(_) => format!("lisekmovie-{version}-linux-{arch}.tar.gz"),
            Self::AppImage(_) => format!("lisekmovie-{version}-linux-{arch}.AppImage"),
            Self::MacApp(_) => format!("lisekmovie-{version}-macos-{arch}.dmg"),
            Self::Msi => format!("lisekmovie-{version}-windows-{arch}-setup.msi"),
            Self::Deb => {
                let debarch = match arch {
                    "x86_64" => "amd64",
                    "aarch64" => "arm64",
                    _ => return None,
                };
                format!("lisekmovie_{version}_{debarch}.deb")
            }
            Self::Manual => return None,
        })
    }
}

/// A downloaded, checked and unpacked update waiting to be put in place.
#[derive(Debug, Clone)]
pub struct Staged {
    pub version: String,
    plan: Plan,
}

#[derive(Debug, Clone)]
enum Plan {
    /// Move every file of `staging` into `dir`.
    Folder {
        dir: PathBuf,
        staging: PathBuf,
    },
    /// Rename `new` over `image`.
    AppImage {
        image: PathBuf,
        new: PathBuf,
    },
    /// Rename `new` over `bundle`.
    MacApp {
        bundle: PathBuf,
        new: PathBuf,
    },
    /// Run the installer once the app has exited.
    Msi {
        file: PathBuf,
    },
    Deb {
        file: PathBuf,
    },
}

/// Whether `release` can be installed here without the browser.
pub fn installable(install: &Install, release: &Release) -> bool {
    install
        .package(&release.version)
        .is_some_and(|name| release.asset(&name).is_some())
        && release.asset(updates::CHECKSUMS).is_some()
}

/// Downloads, checks and unpacks the update. `progress` gets
/// `(received, total)` in bytes. `allow_unsigned` is the user's setting.
pub async fn prepare(
    install: Install,
    release: Release,
    info: ClientInfo,
    allow_unsigned: bool,
    mut progress: impl FnMut(u64, u64),
) -> Result<Staged, PrepareError> {
    let name = install
        .package(&release.version)
        .ok_or("no package for this installation")?;
    let asset = release
        .asset(&name)
        .ok_or_else(|| format!("the release has no {name}"))?
        .clone();
    let keys = UpdateKeys::parse(&PUBLIC_KEYS)?;
    let sums = updates::checksums(&release, &info, &keys, allow_unsigned)
        .await
        .map_err(|e| match e {
            ChecksumError::Signature(e) => PrepareError::Signature(e),
            ChecksumError::Api(e) => PrepareError::Other(e.to_string()),
        })?;
    let expected = sums
        .get(&name)
        .ok_or_else(|| format!("{name} is missing from SHA256SUMS"))?
        .clone();
    let total = asset.size;
    let work = work_dir(&install)?;
    std::fs::create_dir_all(&work).map_err(|e| format!("{}: {e}", work.display()))?;
    let file = work.join(&name);
    updates::download(&asset, &expected, &file, &info, |got| progress(got, total))
        .await
        .map_err(|e| e.to_string())?;
    let version = release.version.clone();
    // Unpacking is plain blocking file work.
    let plan = blocking(move || unpack(&install, &file, &work)).await?;
    Ok(Staged { version, plan })
}

/// Where the download goes: inside the installation when files are swapped
/// there (a rename never crosses file systems), else a temporary folder.
fn work_dir(install: &Install) -> Result<PathBuf, String> {
    Ok(match install {
        Install::Folder(dir) => dir.join(STAGING),
        Install::AppImage(image) => image
            .parent()
            .ok_or("the AppImage has no folder")?
            .join(STAGING),
        Install::MacApp(bundle) => bundle
            .parent()
            .ok_or("the app has no folder")?
            .join(STAGING),
        Install::Msi | Install::Deb => std::env::temp_dir().join("lisekmovie-update"),
        Install::Manual => return Err("updates are manual for this build".into()),
    })
}

fn unpack(install: &Install, file: &Path, work: &Path) -> Result<Plan, String> {
    match install {
        Install::Folder(dir) => {
            let staging = work.join("files");
            let _ = std::fs::remove_dir_all(&staging);
            std::fs::create_dir_all(&staging).map_err(|e| e.to_string())?;
            if file.extension().is_some_and(|e| e == "zip") {
                unzip(file, &staging)?;
            } else {
                untar(file, &staging)?;
            }
            let _ = std::fs::remove_file(file);
            let exe = std::env::current_exe().map_err(|e| e.to_string())?;
            let exe_name = exe.file_name().ok_or("no executable name")?;
            if !staging.join(exe_name).is_file() {
                return Err("the package has no program file".into());
            }
            Ok(Plan::Folder {
                dir: dir.clone(),
                staging,
            })
        }
        Install::AppImage(image) => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o755))
                    .map_err(|e| e.to_string())?;
            }
            Ok(Plan::AppImage {
                image: image.clone(),
                new: file.to_path_buf(),
            })
        }
        Install::MacApp(bundle) => {
            let new = work.join("LisekMovie.app");
            let _ = std::fs::remove_dir_all(&new);
            copy_from_dmg(file, &new)?;
            let _ = std::fs::remove_file(file);
            Ok(Plan::MacApp {
                bundle: bundle.clone(),
                new,
            })
        }
        Install::Msi => Ok(Plan::Msi {
            file: file.to_path_buf(),
        }),
        Install::Deb => Ok(Plan::Deb {
            file: file.to_path_buf(),
        }),
        Install::Manual => Err("updates are manual for this build".into()),
    }
}

/// Unpacks a zip into `dest`; entries that would leave `dest` are refused.
fn unzip(file: &Path, dest: &Path) -> Result<(), String> {
    let reader = std::fs::File::open(file).map_err(|e| e.to_string())?;
    let mut archive = zip::ZipArchive::new(reader).map_err(|e| e.to_string())?;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        let Some(relative) = entry.enclosed_name() else {
            return Err(format!("unsafe path in the package: {:?}", entry.name()));
        };
        let target = dest.join(relative);
        if entry.is_dir() {
            std::fs::create_dir_all(&target).map_err(|e| e.to_string())?;
            continue;
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        let mut out = std::fs::File::create(&target).map_err(|e| e.to_string())?;
        std::io::copy(&mut entry, &mut out).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Unpacks a tar.gz into `dest`, without its single top folder
/// (`lisekmovie-<version>-linux-<arch>/`). Modes are kept.
fn untar(file: &Path, dest: &Path) -> Result<(), String> {
    let reader = std::fs::File::open(file).map_err(|e| e.to_string())?;
    let mut archive = tar::Archive::new(flate2::read::GzDecoder::new(reader));
    archive.set_preserve_permissions(true);
    for entry in archive.entries().map_err(|e| e.to_string())? {
        let mut entry = entry.map_err(|e| e.to_string())?;
        let path = entry.path().map_err(|e| e.to_string())?.into_owned();
        let mut parts = path.components();
        parts.next(); // the top folder
        let relative = parts.as_path();
        if relative.as_os_str().is_empty() {
            continue;
        }
        let safe = relative
            .components()
            .all(|c| matches!(c, std::path::Component::Normal(_)));
        if !safe {
            return Err(format!("unsafe path in the package: {}", path.display()));
        }
        let kind = entry.header().entry_type();
        if !(kind.is_file() || kind.is_dir()) {
            continue; // no links or devices
        }
        let target = dest.join(relative);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        entry.unpack(&target).map_err(|e| e.to_string())?;
    }
    Ok(())
}

/// Copies LisekMovie.app out of a disk image (macOS tools).
fn copy_from_dmg(dmg: &Path, dest: &Path) -> Result<(), String> {
    let mount = std::env::temp_dir().join(format!("lisekmovie-dmg-{}", std::process::id()));
    std::fs::create_dir_all(&mount).map_err(|e| e.to_string())?;
    let status = std::process::Command::new("hdiutil")
        .args([
            "attach",
            "-nobrowse",
            "-readonly",
            "-noautoopen",
            "-mountpoint",
        ])
        .arg(&mount)
        .arg(dmg)
        .status()
        .map_err(|e| format!("hdiutil: {e}"))?;
    if !status.success() {
        return Err("cannot open the disk image".into());
    }
    let copied = std::process::Command::new("ditto")
        .arg(mount.join("LisekMovie.app"))
        .arg(dest)
        .status();
    let _ = std::process::Command::new("hdiutil")
        .args(["detach", "-quiet"])
        .arg(&mount)
        .status();
    let _ = std::fs::remove_dir(&mount);
    match copied {
        Ok(s) if s.success() => Ok(()),
        Ok(_) => Err("cannot copy the app from the disk image".into()),
        Err(e) => Err(format!("ditto: {e}")),
    }
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    let (tx, rx) = iced::futures::channel::oneshot::channel();
    std::thread::spawn(move || {
        let _ = tx.send(work());
    });
    rx.await.expect("the unpack thread ended early")
}

/// The update to put in place when the app exits, and whether to start the
/// new version then.
static PENDING: Mutex<Option<(Staged, bool)>> = Mutex::new(None);

/// Applies `staged` when the app exits.
pub fn apply_on_exit(staged: Staged, restart: bool) {
    *PENDING.lock().unwrap_or_else(|e| e.into_inner()) = Some((staged, restart));
}

/// Starts the new version after the update is in place.
pub fn restart_after_exit() {
    if let Some((_, restart)) = PENDING.lock().unwrap_or_else(|e| e.into_inner()).as_mut() {
        *restart = true;
    }
}

/// Called by `main` after the window has closed.
pub fn finish() {
    let pending = PENDING.lock().unwrap_or_else(|e| e.into_inner()).take();
    let Some((staged, restart)) = pending else {
        return;
    };
    match apply(&staged, restart) {
        Ok(()) => tracing::info!(version = %staged.version, "update applied"),
        Err(error) => tracing::error!(%error, "update failed; the old version stays"),
    }
}

fn apply(staged: &Staged, restart: bool) -> Result<(), String> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let args: Vec<OsString> = std::env::args_os().skip(1).collect();
    match &staged.plan {
        Plan::Folder { dir, staging } => {
            swap_folder(dir, staging)?;
            let _ = std::fs::remove_dir_all(dir.join(STAGING));
            if restart {
                let exe_name = exe.file_name().ok_or("no executable name")?;
                spawn(&dir.join(exe_name), &args);
            }
        }
        Plan::AppImage { image, new } => {
            std::fs::rename(new, image).map_err(|e| e.to_string())?;
            let _ = std::fs::remove_dir_all(
                image.parent().map(|p| p.join(STAGING)).unwrap_or_default(),
            );
            if restart {
                spawn(image, &args);
            }
        }
        Plan::MacApp { bundle, new } => {
            let old = old_path(bundle);
            let _ = std::fs::remove_dir_all(&old);
            std::fs::rename(bundle, &old).map_err(|e| e.to_string())?;
            if let Err(e) = std::fs::rename(new, bundle) {
                let _ = std::fs::rename(&old, bundle);
                return Err(e.to_string());
            }
            if restart {
                let _ = std::process::Command::new("open")
                    .arg("-n")
                    .arg(bundle)
                    .spawn();
            }
        }
        Plan::Msi { file } => run_after_exit_windows(file, &exe, restart)?,
        Plan::Deb { file } => run_after_exit_deb(file, restart)?,
    }
    Ok(())
}

/// `name` → `name.lisek-old` (bundles: `LisekMovie.lisek-old.app`).
fn old_path(path: &Path) -> PathBuf {
    match path.extension() {
        Some(ext) if ext == "app" => {
            let stem = path.file_stem().unwrap_or_default().to_string_lossy();
            path.with_file_name(format!("{stem}{OLD}.app"))
        }
        _ => {
            let mut name = path.file_name().unwrap_or_default().to_os_string();
            name.push(OLD);
            path.with_file_name(name)
        }
    }
}

/// Moves every file of `staging` to the same place in `dir`. A file it
/// replaces is renamed to `….lisek-old` first (Windows lets a running
/// program and its libraries be renamed, not overwritten). On an error every
/// step so far is undone.
fn swap_folder(dir: &Path, staging: &Path) -> Result<(), String> {
    let mut files = Vec::new();
    collect_files(staging, staging, &mut files).map_err(|e| e.to_string())?;
    let mut done: Vec<(PathBuf, Option<PathBuf>)> = Vec::new();
    let result = (|| {
        for relative in &files {
            // The user's choice of portable mode and their data stay.
            if relative == Path::new(lisek_storage::PORTABLE_MARKER) || relative.starts_with("data")
            {
                continue;
            }
            let target = dir.join(relative);
            if let Some(parent) = target.parent() {
                std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            let old = if target.exists() {
                let old = old_path(&target);
                let _ = std::fs::remove_file(&old);
                std::fs::rename(&target, &old).map_err(|e| format!("{}: {e}", target.display()))?;
                Some(old)
            } else {
                None
            };
            if let Err(e) = std::fs::rename(staging.join(relative), &target) {
                if let Some(old) = &old {
                    let _ = std::fs::rename(old, &target);
                }
                return Err(format!("{}: {e}", target.display()));
            }
            done.push((target, old));
        }
        Ok(())
    })();
    if result.is_err() {
        for (target, old) in done.into_iter().rev() {
            let _ = std::fs::remove_file(&target);
            if let Some(old) = old {
                let _ = std::fs::rename(old, &target);
            }
        }
    }
    result
}

fn collect_files(root: &Path, dir: &Path, out: &mut Vec<PathBuf>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            collect_files(root, &path, out)?;
        } else if let Ok(relative) = path.strip_prefix(root) {
            out.push(relative.to_path_buf());
        }
    }
    Ok(())
}

fn spawn(program: &Path, args: &[OsString]) {
    if let Err(error) = std::process::Command::new(program).args(args).spawn() {
        tracing::error!(%error, "cannot start the new version");
    }
}

/// Windows: a hidden PowerShell waits for this process to end, runs the
/// installer with a progress window and starts the app again.
fn run_after_exit_windows(file: &Path, exe: &Path, restart: bool) -> Result<(), String> {
    let log = std::env::temp_dir().join("lisekmovie-update.log");
    let script = msi_script(std::process::id(), file, &log, restart.then_some(exe));
    let mut command = std::process::Command::new("powershell.exe");
    command.args([
        "-NoProfile",
        "-NonInteractive",
        "-WindowStyle",
        "Hidden",
        "-EncodedCommand",
        &encode_command(&script),
    ]);
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        command.creation_flags(CREATE_NO_WINDOW);
    }
    command
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("powershell: {e}"))
}

/// `-EncodedCommand` form of a PowerShell script: base64 of its UTF-16LE
/// text, so no quote in it is touched by command line parsing.
fn encode_command(script: &str) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let bytes: Vec<u8> = script.encode_utf16().flat_map(u16::to_le_bytes).collect();
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let n = chunk
            .iter()
            .enumerate()
            .fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(ALPHABET[(n >> (18 - 6 * i) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// The PowerShell script behind [`run_after_exit_windows`]. msiexec gets its
/// arguments as one string: in a PowerShell array `'a', 'b' + 'c'` the comma
/// binds first, which once split the quoted path into `" path "` and made
/// msiexec fail to open the package. The installer writes a verbose log to
/// `log`. 3010 and 1641 mean installed, reboot pending.
fn msi_script(pid: u32, file: &Path, log: &Path, start: Option<&Path>) -> String {
    let quote = |p: &Path| format!("'{}'", p.display().to_string().replace('\'', "''"));
    let mut script = format!(
        "Wait-Process -Id {pid} -ErrorAction SilentlyContinue; \
         $msi = {file}; \
         $arguments = '/i \"' + $msi + '\" /passive /norestart /l*v \"' + {log} + '\"'; \
         $p = Start-Process -FilePath msiexec.exe -ArgumentList $arguments -Wait -PassThru; \
         Remove-Item -LiteralPath $msi -ErrorAction SilentlyContinue",
        file = quote(file),
        log = quote(log),
    );
    if let Some(exe) = start {
        script.push_str(&format!(
            "; if (@(0, 1641, 3010) -contains $p.ExitCode) {{ Start-Process -FilePath {} }}",
            quote(exe)
        ));
    }
    script
}

/// Debian package: `pkexec` asks for the password in a system window, then
/// apt installs the package; without `pkexec` the file opens in the
/// system's software installer.
fn run_after_exit_deb(file: &Path, restart: bool) -> Result<(), String> {
    let has_pkexec = std::env::var_os("PATH")
        .is_some_and(|paths| std::env::split_paths(&paths).any(|p| p.join("pkexec").is_file()));
    if !has_pkexec {
        return open::that_detached(file).map_err(|e| e.to_string());
    }
    let then = if restart {
        " && (setsid /usr/bin/lisekmovie >/dev/null 2>&1 &)"
    } else {
        ""
    };
    let script = format!(
        "while kill -0 {pid} 2>/dev/null; do sleep 0.3; done; \
         pkexec apt-get install -y \"$1\"{then}; rm -f \"$1\"",
        pid = std::process::id()
    );
    std::process::Command::new("sh")
        .args(["-c", &script, "lisekmovie-update"])
        .arg(file)
        .spawn()
        .map(|_| ())
        .map_err(|e| format!("sh: {e}"))
}

/// Removes what an earlier update left: replaced files and unfinished
/// downloads. Runs once at start.
pub fn cleanup(install: &Install) {
    match install {
        Install::Folder(dir) => {
            let _ = std::fs::remove_dir_all(dir.join(STAGING));
            remove_old(dir);
        }
        Install::AppImage(image) => {
            if let Some(dir) = image.parent() {
                let _ = std::fs::remove_dir_all(dir.join(STAGING));
            }
        }
        Install::MacApp(bundle) => {
            let _ = std::fs::remove_dir_all(old_path(bundle));
            if let Some(dir) = bundle.parent() {
                let _ = std::fs::remove_dir_all(dir.join(STAGING));
            }
        }
        Install::Msi | Install::Deb => {
            let _ = std::fs::remove_dir_all(std::env::temp_dir().join("lisekmovie-update"));
        }
        Install::Manual => {}
    }
}

fn remove_old(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let name = entry.file_name();
        if name == "data" {
            continue;
        }
        if entry.file_type().is_ok_and(|t| t.is_dir()) {
            remove_old(&path);
        } else if name.to_string_lossy().ends_with(OLD) {
            // A file still in use (Windows) goes at a later start.
            let _ = std::fs::remove_file(&path);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn package_names_follow_the_release_workflow() {
        let arch = std::env::consts::ARCH;
        let folder = Install::Folder(PathBuf::from("/x"));
        let name = folder.package("0.3.0").unwrap();
        if cfg!(target_os = "windows") {
            assert_eq!(
                name,
                format!("lisekmovie-0.3.0-windows-{arch}-portable.zip")
            );
        } else {
            assert_eq!(name, format!("lisekmovie-0.3.0-linux-{arch}.tar.gz"));
        }
        assert!(Install::Manual.package("0.3.0").is_none());
        if arch == "x86_64" {
            assert_eq!(
                Install::Deb.package("0.3.0").unwrap(),
                "lisekmovie_0.3.0_amd64.deb"
            );
        }
    }

    #[test]
    fn msi_arguments_are_one_string() {
        let script = msi_script(
            42,
            Path::new(r"C:\Users\Jan Kowalski\Temp\it's.msi"),
            Path::new(r"C:\Temp\lisekmovie-update.log"),
            Some(Path::new(r"C:\Program Files\LisekMovie\lisekmovie.exe")),
        );
        assert!(script.starts_with("Wait-Process -Id 42 "));
        assert!(script.contains(r"$msi = 'C:\Users\Jan Kowalski\Temp\it''s.msi';"));
        assert!(script.contains("-ArgumentList $arguments "));
        assert!(!script.contains("@('/i'"));
        assert!(
            script
                .contains(r"Start-Process -FilePath 'C:\Program Files\LisekMovie\lisekmovie.exe'")
        );
        let quiet = msi_script(42, Path::new("a.msi"), Path::new("b.log"), None);
        assert!(!quiet.contains("ExitCode"));
    }

    #[test]
    fn encoded_command_is_utf16_base64() {
        // "ab" in UTF-16LE is 61 00 62 00.
        assert_eq!(encode_command("ab"), "YQBiAA==");
        assert_eq!(encode_command("a"), "YQA=");
        assert_eq!(encode_command("ł"), "QgE=");
    }

    #[test]
    fn old_names() {
        assert_eq!(
            old_path(Path::new("/a/lisekmovie")),
            PathBuf::from("/a/lisekmovie.lisek-old")
        );
        assert_eq!(
            old_path(Path::new("/Applications/LisekMovie.app")),
            PathBuf::from("/Applications/LisekMovie.lisek-old.app")
        );
    }

    /// The files in `assets/update-keys`: placeholders, or public keys only.
    #[test]
    fn the_built_in_keys_are_public_and_readable() {
        UpdateKeys::parse(&PUBLIC_KEYS).expect("a key in assets/update-keys is broken");
        let keys = PUBLIC_KEYS.map(|file| {
            assert!(!file.contains("secret"), "this is a private key");
            let lines = file.lines().map(str::trim);
            lines
                .filter(|l| !l.is_empty() && !l.starts_with('#') && !l.starts_with("untrusted "))
                .collect::<Vec<_>>()
        });
        assert!(keys.iter().all(|k| k.len() <= 1), "one key per file");
        if !keys[0].is_empty() {
            assert_ne!(keys[0], keys[1], "the spare key must be another key");
        }
    }

    #[test]
    fn swaps_a_folder_and_keeps_data() {
        let root = std::env::temp_dir().join(format!("lisek-swap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let dir = root.join("app");
        let staging = root.join("new");
        for (path, text) in [
            (dir.join("lisekmovie"), "old"),
            (dir.join("data/settings.toml"), "mine"),
            (dir.join(lisek_storage::PORTABLE_MARKER), "kept"),
            (staging.join("lisekmovie"), "new"),
            (staging.join("lib/libmpv.so.2"), "lib"),
            (staging.join("data/settings.toml"), "theirs"),
            (staging.join(lisek_storage::PORTABLE_MARKER), "theirs"),
        ] {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        swap_folder(&dir, &staging).unwrap();
        let read = |p: &str| std::fs::read_to_string(dir.join(p)).unwrap();
        assert_eq!(read("lisekmovie"), "new");
        assert_eq!(read("lib/libmpv.so.2"), "lib");
        assert_eq!(read("data/settings.toml"), "mine");
        assert_eq!(read(lisek_storage::PORTABLE_MARKER), "kept");
        assert_eq!(read("lisekmovie.lisek-old"), "old");
        remove_old(&dir);
        assert!(!dir.join("lisekmovie.lisek-old").exists());
        let _ = std::fs::remove_dir_all(&root);
    }
}
