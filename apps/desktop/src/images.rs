//! Image cache for posters, backdrops, logos and thumbnails.
//!
//! Images are fetched with the session in the `Authorization` header (never a
//! `?token=` URL). Each one is kept in memory as an Iced handle and on disk
//! under the cache directory, one folder per saved server:
//!
//! - a copy younger than [`FRESH_FOR`] is used as it is;
//! - an older copy is revalidated with `If-None-Match` / `If-Modified-Since`
//!   (the server answers `304`), and used as it is when the server is
//!   unreachable.
//!
//! Images are decoded, cropped to the shape they are shown in and scaled
//! down on a worker thread, so the UI thread never decodes a JPEG and memory
//! holds display-sized pixels only. Cropping here is also what makes `Cover`
//! work on the software renderer: Iced's tiny-skia backend draws an image
//! past its bounds and ignores `crop`, so every image handed to it already
//! has the aspect ratio of its box.

use std::collections::{HashMap, HashSet, VecDeque};
use std::hash::{Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant, SystemTime};

use iced::Task;
use iced::widget::image::Handle;
use lisek_core::{ApiClient, ErrorKind, ImageResponse};

/// How long a cached image is used without asking the server.
pub const FRESH_FOR: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// How long an image that failed for a passing reason is left alone before
/// it may be asked for again.
const RETRY_AFTER: Duration = Duration::from_secs(30);

/// Decoded pixels kept in memory at most, in bytes; the images loaded
/// longest ago are dropped first (they stay on disk). Counted in bytes, not
/// images: a backdrop (1920x800) takes as much as 15 posters (260x390).
/// 160 MiB holds about 400 posters, the count this limit replaced.
const MEMORY_LIMIT: usize = 160 * 1024 * 1024;

fn artwork_budget(ram: Option<u64>) -> usize {
    match ram {
        Some(bytes) if bytes <= 4 << 30 => 96 * 1024 * 1024,
        Some(bytes) if bytes <= 8 << 30 => 128 * 1024 * 1024,
        _ => MEMORY_LIMIT,
    }
}

// Bound compressed buffers as well as decoded pixels. A permit is held
// until the decoder finishes, even for fresh files read from disk.
const IN_FLIGHT: usize = 8;
static LOADS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(IN_FLIGHT);

/// Size of the disk cache of all servers together, at most. When it grows
/// past this, the copies downloaded or revalidated longest ago go first,
/// down to [`DISK_TRIM_TO`]. 3000 full-size posters alone take 0.6-1.5 GB.
const DISK_LIMIT: u64 = 500 * 1024 * 1024;

/// Size the disk cache is trimmed down to (some room, so it is not trimmed
/// again at the next start).
const DISK_TRIM_TO: u64 = 400 * 1024 * 1024;

/// How an image is shown: the aspect ratio it is cropped to and the largest
/// size it is kept at (about 1.5x the box, for HiDPI screens).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// 2:3 poster.
    Poster,
    /// 16:9 still or thumbnail.
    Wide,
    /// Wide backdrop behind a hero or detail header.
    Backdrop,
    /// Transparent title logo: not cropped, only scaled down.
    Logo,
    /// 1:1 album cover.
    Square,
}

/// Widest backdrop kept (5120: 5K2K ultrawide at 100 %).
const BACKDROP_MAX_W: u32 = 5120;

/// Width / height of a backdrop box.
pub const BACKDROP_ASPECT: f32 = 2.4;

/// Display scale factor (Windows "Scale", HiDPI) in thousandths. Kept sizes
/// grow with it: a 160 px card on a 200 % screen is 320 pixels wide, and a
/// picture kept for 100 % would be stretched and look blurry there.
static SCALE_MILLI: AtomicU32 = AtomicU32::new(1000);

/// Largest scale factor sizes follow (memory grows with its square).
const MAX_SCALE: f32 = 3.0;

/// Records the window's scale factor; pictures loaded from now on are kept
/// at that density.
pub fn set_scale_factor(scale: f32) {
    let scale = if scale.is_finite() {
        scale.clamp(1.0, MAX_SCALE)
    } else {
        1.0
    };
    let milli = (scale * 1000.0).round() as u32;
    if SCALE_MILLI.swap(milli, Ordering::Relaxed) != milli {
        tracing::debug!(scale, "image density");
    }
}

/// Window width in physical pixels (0 until known). A backdrop fills the
/// window's width: on a 21:9 screen (3440 px) a 1920 px copy is stretched.
static WINDOW_PX: AtomicU32 = AtomicU32::new(0);

/// Records the window's width in logical pixels (times the scale factor
/// gives the pixels a backdrop needs).
pub fn set_window_width(logical: f32) {
    if logical.is_finite() && logical > 0.0 {
        let px = (logical * scale_factor()).round() as u32;
        WINDOW_PX.fetch_max(px, Ordering::Relaxed);
    }
}

fn window_px() -> u32 {
    WINDOW_PX.load(Ordering::Relaxed)
}

fn scale_factor() -> f32 {
    SCALE_MILLI.load(Ordering::Relaxed) as f32 / 1000.0
}

impl Shape {
    /// The width of the server's copy to ask for (`?w=`): the kept size;
    /// `None` for backdrops, shown nearly full screen (the original).
    fn copy_width(self) -> Option<u32> {
        self.copy_width_at(scale_factor())
    }

    fn copy_width_at(self, scale: f32) -> Option<u32> {
        match self {
            Shape::Backdrop => None,
            other => Some(other.target_at(scale).1),
        }
    }

    /// (aspect ratio, maximum width, maximum height) at the current scale.
    fn target(self) -> (Option<f32>, u32, u32) {
        let (aspect, w, h) = self.target_at(scale_factor());
        if self != Shape::Backdrop {
            return (aspect, w, h);
        }
        // As wide as the window (ultrawide screens), never past 4K + some.
        let wide = window_px().clamp(w, BACKDROP_MAX_W);
        if wide > w {
            let grown = (wide as f32 / BACKDROP_ASPECT).round() as u32;
            return (aspect, wide, grown);
        }
        (aspect, w, h)
    }

    /// (aspect ratio, maximum width, maximum height) for a screen with the
    /// given scale factor. The sizes at 1.0 are about 1.5x the box.
    fn target_at(self, scale: f32) -> (Option<f32>, u32, u32) {
        let (aspect, w, h) = match self {
            Shape::Poster => (Some(2.0 / 3.0), 260, 390),
            Shape::Wide => (Some(16.0 / 9.0), 440, 248),
            Shape::Backdrop => (Some(BACKDROP_ASPECT), 1920, 800),
            Shape::Logo => (None, 720, 280),
            Shape::Square => (Some(1.0), 360, 360),
        };
        let scale = scale.clamp(1.0, MAX_SCALE);
        // A backdrop is never kept wider than BACKDROP_MAX_W.
        let cap = if self == Shape::Backdrop {
            BACKDROP_MAX_W as f32 / w as f32
        } else {
            MAX_SCALE
        };
        let scale = scale.min(cap);
        let grow = |v: u32| (v as f32 * scale).round() as u32;
        (aspect, grow(w), grow(h))
    }
}

/// A decoded image, ready to draw.
#[derive(Debug, Clone)]
pub struct Picture {
    pub handle: Handle,
    /// Size in pixels after cropping and scaling (checked by the tests).
    #[allow(dead_code)]
    pub width: u32,
    #[allow(dead_code)]
    pub height: u32,
}

impl Picture {
    /// Memory its RGBA pixels take.
    fn bytes(&self) -> usize {
        self.width as usize * self.height as usize * 4
    }
}

/// Decodes, crops (centred) and scales down. `None` if the bytes are not an
/// image this build can read.
fn decode(bytes: &[u8], shape: Shape) -> Option<Picture> {
    let decoded = image::load_from_memory(bytes)
        .map_err(|error| tracing::debug!(%error, "cannot decode image"))
        .ok()?;
    let (aspect, max_w, max_h) = shape.target();
    let (w, h) = (decoded.width().max(1), decoded.height().max(1));
    let cropped = match aspect {
        Some(aspect) => {
            let (x, y, cw, ch) = crop_box(w, h, aspect);
            // A correctly sized server variant already has the desired
            // aspect ratio. crop_imm would copy the entire decoded image.
            if (cw, ch) == (w, h) {
                decoded
            } else {
                decoded.crop_imm(x, y, cw, ch)
            }
        }
        None => decoded,
    };
    let scaled = if cropped.width() > max_w || cropped.height() > max_h {
        cropped.resize(max_w, max_h, image::imageops::FilterType::Triangle)
    } else {
        cropped
    };
    let rgba = scaled.into_rgba8();
    let (width, height) = rgba.dimensions();
    Some(Picture {
        handle: Handle::from_rgba(width, height, rgba.into_raw()),
        width,
        height,
    })
}

/// Largest centred region of a `w` x `h` image with the given aspect ratio.
/// Tall images keep more of their top, where faces and titles usually are.
fn crop_box(w: u32, h: u32, aspect: f32) -> (u32, u32, u32, u32) {
    let source = w as f32 / h as f32;
    if source > aspect {
        let cw = ((h as f32 * aspect).round() as u32).clamp(1, w);
        ((w - cw) / 2, 0, cw, h)
    } else {
        let ch = ((w as f32 / aspect).round() as u32).clamp(1, h);
        (0, (h - ch) / 4, w, ch)
    }
}

/// Images decoded at the same time, at most.
///
/// A full-size poster or a 4K backdrop needs tens of MB while it is decoded
/// and scaled. A home page asks for ~90 images at once; decoding them all in
/// parallel took the app past 1.5 GB (docs/PERF.md, "Image decoding").
const DECODE_THREADS: usize = 2;

/// One image to decode and the channel its result goes back on.
type DecodeJob = (
    Vec<u8>,
    Shape,
    iced::futures::channel::oneshot::Sender<Option<Picture>>,
);

/// Queue of the decoding threads, started on first use.
fn decode_queue() -> &'static std::sync::mpsc::Sender<DecodeJob> {
    static QUEUE: std::sync::OnceLock<std::sync::mpsc::Sender<DecodeJob>> =
        std::sync::OnceLock::new();
    QUEUE.get_or_init(|| {
        let (tx, rx) = std::sync::mpsc::channel::<DecodeJob>();
        let rx = std::sync::Arc::new(std::sync::Mutex::new(rx));
        let threads = std::thread::available_parallelism()
            .map_or(1, usize::from)
            .min(DECODE_THREADS);
        for n in 0..threads {
            let rx = rx.clone();
            let spawned = std::thread::Builder::new()
                .name(format!("image-decode-{n}"))
                .spawn(move || {
                    loop {
                        // The lock is held only while taking the next job.
                        let job = rx.lock().map(|rx| rx.recv());
                        let Ok(Ok((bytes, shape, done))) = job else {
                            return;
                        };
                        if !done.is_canceled() {
                            let _ = done.send(decode(&bytes, shape));
                        }
                    }
                });
            if let Err(error) = spawned {
                tracing::warn!(%error, "cannot start an image decoding thread");
            }
        }
        tx
    })
}

/// Decodes on one of the decoding threads, so the async executor is never
/// blocked and only [`DECODE_THREADS`] images are decoded at a time.
async fn decode_off_thread(bytes: Vec<u8>, shape: Shape) -> Option<Picture> {
    let (tx, rx) = iced::futures::channel::oneshot::channel();
    if decode_queue().send((bytes, shape, tx)).is_err() {
        return None;
    }
    rx.await.ok().flatten()
}

/// Why an image was not loaded.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    /// The server has no such picture, or its bytes are not a readable image:
    /// asking again in this session is pointless.
    Permanent,
    /// Network problem, timeout or server error: worth another try later.
    Temporary,
}

impl Failure {
    fn from_kind(kind: ErrorKind) -> Self {
        match kind {
            ErrorKind::NotFound => Failure::Permanent,
            _ => Failure::Temporary,
        }
    }

    /// Whether an image that failed this way `ago` may be asked for again.
    fn may_retry(self, ago: Duration) -> bool {
        self == Failure::Temporary && ago >= RETRY_AFTER
    }
}

/// Result of loading one image.
#[derive(Debug, Clone)]
pub struct Loaded {
    pub path: String,
    pub picture: Result<Picture, Failure>,
}

/// In-memory handles and the disk folder of one server.
#[derive(Debug)]
pub struct Images {
    dir: Option<PathBuf>,
    handles: HashMap<String, Picture>,
    /// Loaded paths, oldest first.
    order: VecDeque<String>,
    /// Pixel bytes of all `handles` together.
    bytes: usize,
    limit: usize,
    pending: HashSet<String>,
    failed: HashMap<String, (Failure, Instant)>,
}

impl Images {
    /// `dir` is the server's cache folder; `None` keeps images in memory only.
    pub fn new(dir: Option<PathBuf>) -> Self {
        // Trimmed in the background: listing a big cache must not hold up the UI.
        if let Some(root) = dir.as_deref().and_then(Path::parent).map(Path::to_path_buf) {
            let spawned = std::thread::Builder::new()
                .name("image-cache-trim".into())
                .spawn(move || trim_disk_cache(&root, DISK_LIMIT, DISK_TRIM_TO));
            if let Err(error) = spawned {
                tracing::debug!(%error, "cannot start the image cache trim");
            }
        }
        Self {
            dir,
            handles: HashMap::new(),
            order: VecDeque::new(),
            bytes: 0,
            limit: artwork_budget(crate::system::total_memory()),
            pending: HashSet::new(),
            failed: HashMap::new(),
        }
    }

    /// Memory budget: denser screens keep larger pictures, so the same
    /// number of them takes more bytes (up to twice the base budget).
    fn limit(&self) -> usize {
        (self.limit as f32 * scale_factor().min(2.0)) as usize
    }

    /// The image, when it is loaded.
    pub fn get(&self, path: &str) -> Option<&Picture> {
        self.handles.get(path)
    }

    /// Whether loading `path` failed and it is not time to try again.
    pub fn failed(&self, path: &str) -> bool {
        self.failed.contains_key(path) && !self.retry_due(path)
    }

    /// Whether `path` failed for a passing reason long enough ago to be
    /// asked for again.
    pub fn retry_due(&self, path: &str) -> bool {
        self.failed
            .get(path)
            .is_some_and(|(failure, at)| failure.may_retry(at.elapsed()))
    }

    /// Starts loading the images that are not loaded or loading yet. Failed
    /// ones are skipped until [`Self::retry_due`].
    pub fn request<'a, M: Send + 'static>(
        &mut self,
        client: &ApiClient,
        paths: impl IntoIterator<Item = (&'a str, Shape)>,
        done: fn(Loaded) -> M,
    ) -> Task<M> {
        let mut tasks = Vec::new();
        for (path, shape) in paths {
            if path.is_empty()
                || self.handles.contains_key(path)
                || self.pending.contains(path)
                || self.failed(path)
            {
                continue;
            }
            self.failed.remove(path);
            self.pending.insert(path.to_owned());
            let client = client.clone();
            let path = path.to_owned();
            let width = shape.copy_width();
            let file = self
                .dir
                .as_ref()
                .map(|d| d.join(disk_name(source(&path), width)));
            tasks.push(Task::perform(load(client, path, shape, width, file), done));
        }
        Task::batch(tasks)
    }

    /// Stores a finished load.
    pub fn finish(&mut self, loaded: Loaded) {
        self.pending.remove(&loaded.path);
        match loaded.picture {
            Ok(picture) => {
                self.bytes += picture.bytes();
                if let Some(old) = self.handles.insert(loaded.path.clone(), picture) {
                    self.bytes -= old.bytes();
                    self.order.retain(|path| *path != loaded.path);
                }
                self.order.push_back(loaded.path);
                // The newest image always stays, even if it alone is over.
                while self.bytes > self.limit() && self.order.len() > 1 {
                    let Some(oldest) = self.order.pop_front() else {
                        break;
                    };
                    if let Some(old) = self.handles.remove(&oldest) {
                        self.bytes -= old.bytes();
                    }
                }
            }
            Err(failure) => {
                self.failed.insert(loaded.path, (failure, Instant::now()));
            }
        }
    }
}

/// The server path of a cache key. A key may end in `#<shape>` when one
/// image is shown in two shapes (a backdrop in a hero and on a 16:9 card):
/// each shape is a picture of its own, the download and disk copy are shared.
pub fn source(key: &str) -> &str {
    key.split_once('#').map_or(key, |(path, _)| path)
}

/// Key of `path` cropped to a 16:9 card (see [`source`]).
pub fn wide_key(path: &str) -> String {
    if path.is_empty() {
        String::new()
    } else {
        format!("{path}#wide")
    }
}

/// Cache file name for a server-relative image path.
fn file_name(path: &str) -> String {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    path.hash(&mut hasher);
    format!("{:016x}", hasher.finish())
}

/// Cache file name of the copy of `path` kept at `width` (`None`: the
/// original). Each size has its own file: a 440 px copy saved for a 16:9
/// card must not be used for the same picture as a full-width backdrop, or
/// for a larger kept size after the scale factor changes.
fn disk_name(path: &str, width: Option<u32>) -> String {
    match width {
        Some(width) => file_name(&format!("{path}?keep={width}")),
        None => file_name(path),
    }
}

/// Validators saved next to a cached image.
#[derive(Debug, Default, PartialEq, Eq)]
struct Meta {
    etag: Option<String>,
    last_modified: Option<String>,
}

impl Meta {
    fn read(file: &Path) -> Self {
        let text = std::fs::read_to_string(file.with_extension("meta")).unwrap_or_default();
        let mut lines = text.lines();
        let field = |line: Option<&str>| line.map(str::to_owned).filter(|v| !v.is_empty());
        Meta {
            etag: field(lines.next()),
            last_modified: field(lines.next()),
        }
    }

    fn write(&self, file: &Path) {
        let text = format!(
            "{}\n{}\n",
            self.etag.as_deref().unwrap_or_default(),
            self.last_modified.as_deref().unwrap_or_default()
        );
        if let Err(error) = std::fs::write(file.with_extension("meta"), text) {
            tracing::debug!(%error, "cannot write image metadata");
        }
    }
}

async fn load(
    client: ApiClient,
    path: String,
    shape: Shape,
    width: Option<u32>,
    file: Option<PathBuf>,
) -> Loaded {
    let Ok(_permit) = LOADS.acquire().await else {
        return Loaded {
            path,
            picture: Err(Failure::Temporary),
        };
    };
    let picture = match fetch(&client, source(&path), width, file.as_deref()).await {
        Ok(bytes) => decode_off_thread(bytes, shape)
            .await
            .ok_or(Failure::Permanent),
        Err(failure) => Err(failure),
    };
    Loaded { path, picture }
}

/// Run filesystem probes and warm-cache reads off the async executor.
fn lookup_cached(file: &Path) -> Result<Vec<u8>, Meta> {
    let age = std::fs::metadata(file)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| SystemTime::now().duration_since(t).ok())
        .ok_or_else(Meta::default)?;
    if age < FRESH_FOR
        && let Ok(bytes) = std::fs::read(file)
    {
        return Ok(bytes);
    }
    Err(Meta::read(file))
}

/// The image bytes: from the disk cache, revalidated, or downloaded.
async fn fetch(
    client: &ApiClient,
    path: &str,
    width: Option<u32>,
    file: Option<&Path>,
) -> Result<Vec<u8>, Failure> {
    let disk_path = file.map(Path::to_owned);
    let lookup = match disk_path {
        None => Err(Meta::default()),
        Some(path) => tokio::task::spawn_blocking(move || lookup_cached(&path))
            .await
            .unwrap_or_else(|_| Err(Meta::default())),
    };
    let meta = match lookup {
        Ok(bytes) => return Ok(bytes),
        Err(meta) => meta,
    };
    // A server with picture copies (Faza 41) sends one near the shown size.
    let response = match width {
        Some(width) => {
            client
                .image_sized(
                    path,
                    width,
                    meta.etag.as_deref(),
                    meta.last_modified.as_deref(),
                )
                .await
        }
        None => {
            client
                .image(path, meta.etag.as_deref(), meta.last_modified.as_deref())
                .await
        }
    };
    match response {
        Ok(ImageResponse::Fresh {
            bytes,
            etag,
            last_modified,
        }) => {
            let Some(path) = file.map(Path::to_owned) else {
                return Ok(bytes);
            };
            tokio::task::spawn_blocking(move || {
                save(
                    &path,
                    &bytes,
                    &Meta {
                        etag,
                        last_modified,
                    },
                );
                bytes
            })
            .await
            .map_err(|_| Failure::Temporary)
        }
        Ok(ImageResponse::NotModified) => read_previous(file, true).await.ok_or(Failure::Temporary),
        Err(error) => {
            tracing::debug!(?error, "image not loaded");
            // Offline: an old copy is better than nothing.
            read_previous(file, false)
                .await
                .ok_or(Failure::from_kind(error.kind()))
        }
    }
}

async fn read_previous(file: Option<&Path>, validated: bool) -> Option<Vec<u8>> {
    let path = file?.to_owned();
    tokio::task::spawn_blocking(move || {
        let bytes = std::fs::read(&path).ok()?;
        if validated {
            touch(&path);
        }
        Some(bytes)
    })
    .await
    .ok()
    .flatten()
}

fn save(file: &Path, bytes: &[u8], meta: &Meta) {
    if let Some(dir) = file.parent()
        && let Err(error) = std::fs::create_dir_all(dir)
    {
        tracing::debug!(%error, "cannot create the image cache");
        return;
    }
    if let Err(error) = std::fs::write(file, bytes) {
        tracing::debug!(%error, "cannot cache image");
        return;
    }
    meta.write(file);
}

/// Deletes the oldest cached images under `root` (one folder per server)
/// when they take more than `limit` bytes, until `target` bytes are left.
/// "Oldest" is the file time, which is set when an image is downloaded or
/// revalidated, so images still in use are the last to go. Returns the
/// number of images deleted.
fn trim_disk_cache(root: &Path, limit: u64, target: u64) -> usize {
    let mut files = Vec::new();
    let mut total = 0u64;
    for server in std::fs::read_dir(root).into_iter().flatten().flatten() {
        for entry in std::fs::read_dir(server.path())
            .into_iter()
            .flatten()
            .flatten()
        {
            let path = entry.path();
            if path.extension().is_some_and(|e| e == "meta") {
                continue;
            }
            let Ok(meta) = entry.metadata() else { continue };
            if !meta.is_file() {
                continue;
            }
            let modified = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            total += meta.len();
            files.push((modified, meta.len(), path));
        }
    }
    if total <= limit {
        return 0;
    }
    files.sort_by_key(|(modified, _, _)| *modified);
    let mut deleted = 0;
    for (_, len, path) in files {
        if total <= target {
            break;
        }
        if std::fs::remove_file(&path).is_ok() {
            let _ = std::fs::remove_file(path.with_extension("meta"));
            total = total.saturating_sub(len);
            deleted += 1;
        }
    }
    tracing::info!(deleted, "image cache trimmed");
    deleted
}

/// Marks a revalidated copy as fresh again.
fn touch(file: &Path) {
    if let Ok(f) = std::fs::File::options().append(true).open(file) {
        let _ = f.set_modified(SystemTime::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn file_names_are_stable_and_distinct() {
        assert_eq!(
            file_name("/api/media/1/poster"),
            file_name("/api/media/1/poster")
        );
        assert_ne!(
            file_name("/api/media/1/poster"),
            file_name("/api/media/2/poster")
        );
        assert_eq!(file_name("x").len(), 16);
    }

    #[test]
    fn crop_boxes() {
        // 16:9 into a 2:3 poster: cut the sides.
        assert_eq!(crop_box(1920, 1080, 2.0 / 3.0), (600, 0, 720, 1080));
        // Square into 16:9: cut top and bottom, keep more of the top.
        assert_eq!(crop_box(900, 900, 16.0 / 9.0), (0, 98, 900, 506));
        // Already the right shape.
        assert_eq!(crop_box(400, 600, 2.0 / 3.0), (0, 0, 400, 600));
    }

    #[test]
    fn decode_crops_and_scales() {
        let source = image::RgbaImage::from_pixel(1000, 1000, image::Rgba([10, 20, 30, 255]));
        let mut png = Vec::new();
        image::DynamicImage::ImageRgba8(source)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let poster = decode(&png, Shape::Poster).unwrap();
        assert_eq!((poster.width, poster.height), (260, 390));
        let logo = decode(&png, Shape::Logo).unwrap();
        assert_eq!((logo.width, logo.height), (280, 280));
        assert!(decode(b"not an image", Shape::Poster).is_none());
    }

    #[test]
    fn only_temporary_failures_are_retried() {
        assert_eq!(Failure::from_kind(ErrorKind::NotFound), Failure::Permanent);
        for kind in [ErrorKind::Connection, ErrorKind::ServerFailure] {
            assert_eq!(Failure::from_kind(kind), Failure::Temporary);
        }

        let mut images = Images::new(None);
        let mut fail = |path: &str, failure, ago| {
            images.finish(Loaded {
                path: path.into(),
                picture: Err(failure),
            });
            images.failed.get_mut(path).unwrap().1 = Instant::now().checked_sub(ago).unwrap();
            (images.failed(path), images.retry_due(path))
        };
        let soon = Duration::from_secs(1);
        assert_eq!(fail("/a", Failure::Temporary, soon), (true, false));
        assert_eq!(fail("/a", Failure::Temporary, RETRY_AFTER), (false, true));
        assert_eq!(fail("/b", Failure::Permanent, RETRY_AFTER), (true, false));
    }

    #[test]
    fn budget_keeps_headroom_on_small_machines() {
        assert_eq!(artwork_budget(Some(4 << 30)), 96 << 20);
        assert_eq!(artwork_budget(Some(8 << 30)), 128 << 20);
        assert_eq!(artwork_budget(Some(16 << 30)), MEMORY_LIMIT);
        assert_eq!(artwork_budget(None), MEMORY_LIMIT);
    }

    #[test]
    fn memory_limit_counts_bytes() {
        let picture = |width, height| Picture {
            handle: Handle::from_rgba(width, height, vec![0; (width * height * 4) as usize]),
            width,
            height,
        };
        let load = |images: &mut Images, path: &str, width, height| {
            images.finish(Loaded {
                path: path.into(),
                picture: Ok(picture(width, height)),
            });
        };
        let mut images = Images::new(None);
        // Room for three 10x10 images.
        images.limit = 3 * 400;
        for path in ["/a", "/b", "/c"] {
            load(&mut images, path, 10, 10);
        }
        assert_eq!(images.bytes, 1200);
        // A fourth drops the oldest.
        load(&mut images, "/d", 10, 10);
        assert!(images.get("/a").is_none() && images.get("/b").is_some());
        // One twice as big drops two.
        load(&mut images, "/e", 20, 10);
        assert!(images.get("/b").is_none() && images.get("/c").is_none());
        assert!(images.get("/d").is_some() && images.get("/e").is_some());
        assert_eq!(images.bytes, 1200);
        // Reloading a path replaces it instead of counting it twice.
        load(&mut images, "/d", 10, 10);
        assert_eq!((images.bytes, images.order.len()), (1200, 2));
        // One bigger than the whole limit still stays, alone.
        load(&mut images, "/huge", 40, 40);
        assert_eq!(images.order, ["/huge"]);
        assert_eq!(images.bytes, 6400);
    }

    #[test]
    fn disk_cache_is_trimmed_oldest_first() {
        let root = std::env::temp_dir().join(format!("lisek-trim-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let server = root.join("server-a");
        std::fs::create_dir_all(&server).unwrap();
        let now = SystemTime::now();
        for (n, age_days) in [(0u64, 3u64), (1, 1), (2, 2)] {
            let file = server.join(format!("img{n}"));
            std::fs::write(&file, vec![0u8; 100]).unwrap();
            std::fs::write(file.with_extension("meta"), "etag\n\n").unwrap();
            let f = std::fs::File::options().append(true).open(&file).unwrap();
            f.set_modified(now - Duration::from_secs(age_days * 86_400))
                .unwrap();
        }
        // Under the limit: nothing goes.
        assert_eq!(trim_disk_cache(&root, 300, 100), 0);
        // Over it: the two oldest go (with their .meta), the newest stays.
        assert_eq!(trim_disk_cache(&root, 250, 100), 2);
        assert!(!server.join("img0").exists() && !server.join("img0.meta").exists());
        assert!(!server.join("img2").exists());
        assert!(server.join("img1").exists() && server.join("img1.meta").exists());
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn meta_round_trip() {
        let dir = std::env::temp_dir().join(format!("lisek-img-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("abc");
        let meta = Meta {
            etag: Some("\"v1\"".into()),
            last_modified: None,
        };
        assert_eq!(lookup_cached(&file), Err(Meta::default()));
        save(&file, b"poster", &meta);
        assert_eq!(lookup_cached(&file), Ok(b"poster".to_vec()));
        std::fs::OpenOptions::new()
            .write(true)
            .open(&file)
            .unwrap()
            .set_modified(SystemTime::now() - FRESH_FOR - Duration::from_secs(5))
            .unwrap();
        assert_eq!(Meta::read(&file), meta);
        assert_eq!(lookup_cached(&file), Err(meta));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn copies_are_asked_for_at_the_kept_size_backdrops_whole() {
        assert_eq!(Shape::Poster.copy_width(), Some(260));
        assert_eq!(Shape::Square.copy_width(), Some(360));
        assert_eq!(Shape::Backdrop.copy_width(), None);
        // A 200 % screen keeps twice the pixels; backdrops stop at 4K.
        assert_eq!(Shape::Poster.copy_width_at(2.0), Some(520));
        assert_eq!(Shape::Wide.target_at(1.5), (Some(16.0 / 9.0), 660, 372));
        assert_eq!(Shape::Backdrop.target_at(3.0).1, 5120);
        assert_eq!(Shape::Poster.copy_width_at(0.5), Some(260));
        // Sizes and the original are separate files.
        assert_ne!(disk_name("/a", Some(440)), disk_name("/a", None));
        assert_ne!(disk_name("/a", Some(440)), disk_name("/a", Some(880)));
        // With the server's steps: a 342 px poster copy, the backdrop as it is.
        let steps = [342, 500, 780, 1280];
        assert_eq!(
            lisek_core::client::sized_path("/api/media/1/poster", 260, &steps),
            "/api/media/1/poster?w=342"
        );
    }
}
