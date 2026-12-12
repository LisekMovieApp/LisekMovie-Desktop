//! Offline downloads of films and episodes (the original file, as the web
//! panel's "Download" gives it).
//!
//! Files go to `Videos/LisekMovie` (portable copies and tests: `downloads`
//! in the data folder). Next to them, `.lisek/<item id>.json` keeps what the
//! downloads page shows (title, server, size, where playback stopped) and
//! `.lisek/<item id>.jpg` the poster, so the page works without a server. A
//! download writes to `<file>.part` and is renamed when complete; a stopped
//! or broken one goes on from where it was (HTTP Range).

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use iced::widget::{Column, Space, button, column, container, image, row, text};
use iced::{Alignment, ContentFit, Element, Length, Padding, Task};
use serde::{Deserialize, Serialize};

use lisek_core::{ApiClient, DownloadEnd};
use lisek_ui::theme::tokens::{color, space as gap, text as font};
use lisek_ui::{Icon, style, widget};

use crate::i18n::{Lang, tr};

/// Folder with the metadata and posters, inside the download folder.
const META_DIR: &str = ".lisek";
/// Suffix of a file still being downloaded.
const PART: &str = "part";

/// What the browser asks to download.
#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub item_id: String,
    /// Film title, or "Series · S1E2 · Episode title".
    pub title: String,
    /// Server-relative poster or still, shown in the list.
    pub poster: Option<String>,
}

/// One download, saved as `.lisek/<item id>.json`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Entry {
    pub item_id: String,
    pub server_id: String,
    pub server_name: String,
    pub title: String,
    /// Name of the file in the download folder.
    pub file_name: String,
    pub size_bytes: u64,
    pub complete: bool,
    /// Where offline playback stopped (seconds).
    pub position_seconds: f64,
    /// Unix seconds; newest first in the list.
    pub added_at: u64,
}

impl Default for Entry {
    fn default() -> Self {
        Self {
            item_id: String::new(),
            server_id: String::new(),
            server_name: String::new(),
            title: String::new(),
            file_name: String::new(),
            size_bytes: 0,
            complete: false,
            position_seconds: 0.0,
            added_at: 0,
        }
    }
}

/// A download that is running now.
#[derive(Debug)]
struct Running {
    cancel: Arc<AtomicBool>,
    done: u64,
    total: u64,
    /// For the speed shown: bytes and time at the last sample.
    sample: (u64, Instant),
    speed: f64,
}

/// Messages of the downloads page and the download tasks.
#[derive(Debug, Clone)]
pub enum Message {
    /// A download got its file name and was saved to the list.
    Prepared(Box<Entry>),
    Progress(String, u64, u64),
    Finished(String, Result<DownloadEnd, String>),
    Pause(String),
    /// Go on with a stopped or broken download (needs its server signed in).
    Resume(String),
    Delete(String),
    /// To the app: play the downloaded file.
    Play(String),
    OpenFolder,
    /// To the app: leave the page.
    Close,
}

/// The downloads and the folder they are in.
#[derive(Debug, Default)]
pub struct Downloads {
    root: Option<PathBuf>,
    entries: Vec<Entry>,
    running: HashMap<String, Running>,
    errors: HashMap<String, String>,
}

/// The download folder: `LISEK_CONFIG_DIR/downloads` (tests), the data
/// folder of a portable copy, else `Videos/LisekMovie`.
pub fn default_root() -> Option<PathBuf> {
    if let Some(dir) = std::env::var_os("LISEK_CONFIG_DIR") {
        return Some(PathBuf::from(dir).join("downloads"));
    }
    let dirs = lisek_storage::AppDirs::resolve().ok();
    if let Some(dirs) = &dirs
        && lisek_storage::is_portable()
    {
        return Some(dirs.data.join("downloads"));
    }
    directories::UserDirs::new()
        .and_then(|u| u.video_dir().map(|v| v.join("LisekMovie")))
        .or_else(|| dirs.map(|d| d.data.join("downloads")))
}

impl Downloads {
    /// Reads the saved downloads from `root`.
    pub fn load(root: Option<PathBuf>) -> Self {
        let mut entries = Vec::new();
        if let Some(meta) = root.as_ref().map(|r| r.join(META_DIR))
            && let Ok(dir) = std::fs::read_dir(&meta)
        {
            for file in dir.flatten() {
                let path = file.path();
                if path.extension().and_then(|e| e.to_str()) != Some("json") {
                    continue;
                }
                match std::fs::read(&path)
                    .ok()
                    .and_then(|b| serde_json::from_slice::<Entry>(&b).ok())
                {
                    Some(entry) if !entry.item_id.is_empty() => entries.push(entry),
                    _ => tracing::warn!(?path, "unreadable download entry"),
                }
            }
        }
        entries.sort_by_key(|e| std::cmp::Reverse(e.added_at));
        Self {
            root,
            entries,
            ..Self::default()
        }
    }

    /// The entry of an item, if it was downloaded (or is downloading).
    pub fn entry(&self, item_id: &str) -> Option<&Entry> {
        self.entries.iter().find(|e| e.item_id == item_id)
    }

    /// Items with a download: `true` when complete.
    pub fn states(&self) -> HashMap<String, bool> {
        let mut states: HashMap<String, bool> = self
            .entries
            .iter()
            .map(|e| (e.item_id.clone(), e.complete))
            .collect();
        for id in self.running.keys() {
            states.entry(id.clone()).or_insert(false);
        }
        states
    }

    /// Path of a complete download.
    pub fn file(&self, item_id: &str) -> Option<PathBuf> {
        let entry = self.entry(item_id).filter(|e| e.complete)?;
        Some(self.root.as_ref()?.join(&entry.file_name))
    }

    /// Remembers where offline playback stopped.
    pub fn set_position(&mut self, item_id: &str, seconds: f64, duration: Option<f64>) {
        let Some(entry) = self.entries.iter_mut().find(|e| e.item_id == item_id) else {
            return;
        };
        // Near the end counts as watched: start over next time.
        entry.position_seconds = match duration {
            Some(d) if d > 0.0 && seconds > d - 30.0 => 0.0,
            _ => seconds.max(0.0),
        };
        let entry = entry.clone();
        self.save(&entry);
    }

    /// Stops every running download (the app is closing); part files stay.
    pub fn stop_all(&self) {
        for running in self.running.values() {
            running.cancel.store(true, Ordering::Relaxed);
        }
    }

    fn meta_path(&self, item_id: &str, ext: &str) -> Option<PathBuf> {
        Some(
            self.root
                .as_ref()?
                .join(META_DIR)
                .join(format!("{}.{ext}", safe_file_name(item_id))),
        )
    }

    fn save(&self, entry: &Entry) {
        let Some(path) = self.meta_path(&entry.item_id, "json") else {
            return;
        };
        if let Err(error) = write_json(&path, entry) {
            tracing::warn!(%error, "cannot save download entry");
        }
    }

    /// Starts downloading an item of the signed-in server.
    pub fn start(
        &mut self,
        client: ApiClient,
        server_id: String,
        server_name: String,
        request: Request,
    ) -> Task<Message> {
        if let Some(entry) = self.entry(&request.item_id) {
            // Already here: go on with it if it stopped.
            return if entry.complete || self.running.contains_key(&entry.item_id) {
                Task::none()
            } else {
                let id = entry.item_id.clone();
                self.resume(client, &id)
            };
        }
        let Some(root) = self.root.clone() else {
            self.errors
                .insert(request.item_id.clone(), "no download folder".to_owned());
            return Task::none();
        };
        let entry = Entry {
            item_id: request.item_id.clone(),
            server_id,
            server_name,
            title: request.title.clone(),
            added_at: now(),
            ..Entry::default()
        };
        self.run(client, root, entry, request.poster, true)
    }

    /// Goes on with a stopped download, with a new ticket.
    pub fn resume(&mut self, client: ApiClient, item_id: &str) -> Task<Message> {
        let (Some(root), Some(entry)) = (self.root.clone(), self.entry(item_id).cloned()) else {
            return Task::none();
        };
        if entry.complete || self.running.contains_key(item_id) {
            return Task::none();
        }
        self.run(client, root, entry, None, false)
    }

    /// The download task: ticket, file name and poster (new downloads), then
    /// the file with progress, then the result.
    fn run(
        &mut self,
        client: ApiClient,
        root: PathBuf,
        entry: Entry,
        poster: Option<String>,
        new: bool,
    ) -> Task<Message> {
        let id = entry.item_id.clone();
        let cancel = Arc::new(AtomicBool::new(false));
        self.errors.remove(&id);
        self.running.insert(
            id.clone(),
            Running {
                cancel: cancel.clone(),
                done: 0,
                total: entry.size_bytes,
                sample: (0, Instant::now()),
                speed: 0.0,
            },
        );
        let taken: Vec<String> = self.entries.iter().map(|e| e.file_name.clone()).collect();
        let stream = iced::stream::channel(16, async move |mut out| {
            use iced::futures::SinkExt;
            let result = async {
                let ticket = client
                    .download_ticket(&entry.item_id)
                    .await
                    .map_err(|e| e.to_string())?;
                let mut entry = entry;
                if new {
                    std::fs::create_dir_all(root.join(META_DIR)).map_err(|e| e.to_string())?;
                    entry.file_name = free_name(&root, &ticket.file_name, &taken);
                    entry.size_bytes = ticket.size_bytes;
                    if let Some(poster) = poster {
                        save_poster(&client, &poster, &root, &entry.item_id).await;
                    }
                    let _ = out.send(Message::Prepared(Box::new(entry.clone()))).await;
                }
                let part = root.join(format!("{}.{PART}", entry.file_name));
                let (tx, mut rx) = iced::futures::channel::mpsc::unbounded();
                let work = client.download_to(&ticket, &part, &cancel, move |done, total| {
                    let _ = tx.unbounded_send((done, total));
                });
                let mut work = std::pin::pin!(work);
                let mut last = Instant::now() - Duration::from_secs(1);
                let end = loop {
                    use iced::futures::{FutureExt, StreamExt};
                    iced::futures::select! {
                        end = work.as_mut().fuse() => break end,
                        progress = rx.next() => {
                            // At most four updates a second reach the screen.
                            if let Some((done, total)) = progress
                                && last.elapsed() >= Duration::from_millis(250)
                            {
                                last = Instant::now();
                                let _ = out
                                    .send(Message::Progress(entry.item_id.clone(), done, total))
                                    .await;
                            }
                        }
                    }
                }
                .map_err(|e| e.to_string())?;
                if end == DownloadEnd::Complete {
                    std::fs::rename(&part, root.join(&entry.file_name))
                        .map_err(|e| e.to_string())?;
                }
                Ok(end)
            }
            .await;
            let _ = out.send(Message::Finished(id, result)).await;
        });
        Task::run(stream, |m| m)
    }

    /// Handles a message. `Play` and `Close` are the app's; `Resume` needs a
    /// client, so the app calls [`Downloads::resume`] for it.
    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Prepared(entry) => {
                // Deleted while it asked for the ticket: it stops by itself.
                let Some(running) = self.running.get_mut(&entry.item_id) else {
                    return Task::none();
                };
                running.total = entry.size_bytes;
                self.save(&entry);
                self.entries.retain(|e| e.item_id != entry.item_id);
                self.entries.insert(0, *entry);
            }
            Message::Progress(id, done, total) => {
                if let Some(running) = self.running.get_mut(&id) {
                    let (bytes, at) = running.sample;
                    let elapsed = at.elapsed().as_secs_f64();
                    if elapsed >= 1.0 {
                        running.speed = done.saturating_sub(bytes) as f64 / elapsed;
                        running.sample = (done, Instant::now());
                    }
                    running.done = done;
                    running.total = total;
                }
            }
            Message::Finished(id, result) => {
                self.running.remove(&id);
                match result {
                    Ok(DownloadEnd::Complete) => {
                        if let Some(entry) = self.entries.iter_mut().find(|e| e.item_id == id) {
                            entry.complete = true;
                            let entry = entry.clone();
                            self.save(&entry);
                        }
                    }
                    Ok(DownloadEnd::Stopped) => {}
                    Err(error) => {
                        tracing::warn!(%error, "download failed");
                        self.errors.insert(id, error);
                    }
                }
            }
            Message::Pause(id) => {
                if let Some(running) = self.running.get(&id) {
                    running.cancel.store(true, Ordering::Relaxed);
                }
            }
            Message::Delete(id) => {
                if let Some(running) = self.running.remove(&id) {
                    running.cancel.store(true, Ordering::Relaxed);
                }
                self.errors.remove(&id);
                if let Some(pos) = self.entries.iter().position(|e| e.item_id == id) {
                    let entry = self.entries.remove(pos);
                    if let Some(root) = &self.root {
                        let _ = std::fs::remove_file(root.join(&entry.file_name));
                        let _ =
                            std::fs::remove_file(root.join(format!("{}.{PART}", entry.file_name)));
                    }
                    for ext in ["json", "jpg"] {
                        if let Some(path) = self.meta_path(&id, ext) {
                            let _ = std::fs::remove_file(path);
                        }
                    }
                }
            }
            Message::OpenFolder => {
                if let Some(root) = &self.root {
                    let _ = std::fs::create_dir_all(root);
                    if let Err(error) = open::that_detached(root) {
                        tracing::warn!(%error, "cannot open the download folder");
                    }
                }
            }
            Message::Resume(_) | Message::Play(_) | Message::Close => {}
        }
        Task::none()
    }

    /// Bytes on disk of a stopped download.
    fn part_size(&self, entry: &Entry) -> u64 {
        self.root
            .as_ref()
            .and_then(|r| std::fs::metadata(r.join(format!("{}.{PART}", entry.file_name))).ok())
            .map_or(0, |m| m.len())
    }

    // ---- view --------------------------------------------------------------

    /// The downloads page. `signed_in`: the server of the open browser, whose
    /// stopped downloads can go on.
    pub fn view<'a>(&'a self, lang: Lang, signed_in: Option<&str>) -> Element<'a, Message> {
        let t = |key| tr(lang, key);
        let mut header = row![
            widget::page_title(t("downloads.title")),
            Space::new().width(Length::Fill),
            widget::secondary_button(t("downloads.open_folder")).on_press(Message::OpenFolder),
            widget::secondary_button(t("common.back")).on_press(Message::Close),
        ]
        .spacing(gap::S3)
        .align_y(Alignment::Center);
        header = header.width(Length::Fill);
        let mut page = column![header].spacing(gap::S4);
        if let Some(root) = &self.root {
            page = page.push(widget::muted(format!(
                "{} {}",
                t("downloads.folder"),
                root.display()
            )));
        }
        if self.entries.is_empty() {
            page = page.push(widget::muted(t("downloads.empty")));
        }
        for entry in &self.entries {
            page = page.push(self.entry_view(lang, entry, signed_in));
        }
        container(page.max_width(960))
            .padding(Padding::from([gap::S6, gap::S8]))
            .center_x(Length::Fill)
            .into()
    }

    fn entry_view<'a>(
        &'a self,
        lang: Lang,
        entry: &'a Entry,
        signed_in: Option<&str>,
    ) -> Element<'a, Message> {
        let t = |key| tr(lang, key);
        let poster: Element<'a, Message> = match self.meta_path(&entry.item_id, "jpg") {
            Some(path) if path.exists() => image(image::Handle::from_path(path))
                .content_fit(ContentFit::Cover)
                .width(Length::Fixed(64.0))
                .height(Length::Fixed(96.0))
                .border_radius(4.0)
                .into(),
            _ => container(widget::icon(Icon::Film, 24.0, color::TEXT_DISABLED))
                .center_x(Length::Fixed(64.0))
                .center_y(Length::Fixed(96.0))
                .style(style::container_placeholder)
                .into(),
        };
        let running = self.running.get(&entry.item_id);
        let error = self.errors.get(&entry.item_id);
        let (status, progress): (String, Option<f32>) = if entry.complete {
            (
                format!("{} · {}", size_text(entry.size_bytes), entry.server_name),
                None,
            )
        } else if let Some(r) = running {
            let total = r.total.max(entry.size_bytes);
            let mut status = format!("{} / {}", size_text(r.done), size_text(total));
            if r.speed > 0.0 {
                status.push_str(&format!(" · {}/s", size_text(r.speed as u64)));
            }
            (status, Some(fraction(r.done, total)))
        } else {
            let done = self.part_size(entry);
            let label = if error.is_some() {
                t("downloads.failed")
            } else {
                t("downloads.paused")
            };
            (
                format!(
                    "{label} · {} / {}",
                    size_text(done),
                    size_text(entry.size_bytes)
                ),
                Some(fraction(done, entry.size_bytes)),
            )
        };
        let mut info = Column::new()
            .spacing(gap::S1)
            .push(
                text(entry.title.as_str())
                    .size(font::BASE)
                    .font(widget::semibold()),
            )
            .push(text(status).size(font::SM).color(color::TEXT_MUTED));
        if let Some(fraction) = progress {
            info = info.push(progress_bar(fraction));
        }
        if let Some(error) = error {
            info = info.push(text(error.as_str()).size(font::XS).color(color::ERROR));
        }
        if !entry.complete && running.is_none() && signed_in != Some(entry.server_id.as_str()) {
            info = info.push(widget::muted(format!(
                "{} {}",
                t("downloads.sign_in_to_resume"),
                entry.server_name
            )));
        }
        let mut actions = row![].spacing(gap::S2).align_y(Alignment::Center);
        if entry.complete {
            actions = actions.push(
                widget::primary_button(t("home.play"))
                    .on_press(Message::Play(entry.item_id.clone())),
            );
        } else if running.is_some() {
            actions = actions.push(
                widget::secondary_button(t("downloads.pause"))
                    .on_press(Message::Pause(entry.item_id.clone())),
            );
        } else {
            actions = actions.push(
                widget::secondary_button(t("downloads.resume")).on_press_maybe(
                    (signed_in == Some(entry.server_id.as_str()))
                        .then(|| Message::Resume(entry.item_id.clone())),
                ),
            );
        }
        actions = actions.push(
            button(widget::icon(Icon::Trash, 18.0, color::TEXT_BODY))
                .padding(gap::S2)
                .style(style::button_icon)
                .on_press(Message::Delete(entry.item_id.clone())),
        );
        container(
            row![poster, container(info).width(Length::Fill), actions]
                .spacing(gap::S4)
                .align_y(Alignment::Center),
        )
        .padding(gap::S3)
        .width(Length::Fill)
        .style(style::container_card)
        .into()
    }
}

fn progress_bar<'a>(fraction: f32) -> Element<'a, Message> {
    let width = 360.0;
    container(
        container(Space::new().height(Length::Fixed(4.0)))
            .width(Length::Fixed(width * fraction.clamp(0.0, 1.0)))
            .style(style::container_progress_fill),
    )
    .width(Length::Fixed(width))
    .style(style::container_progress_track)
    .into()
}

fn fraction(done: u64, total: u64) -> f32 {
    if total == 0 {
        0.0
    } else {
        (done as f64 / total as f64).min(1.0) as f32
    }
}

/// `1.4 GB`, `350 MB`, `12 KB`.
pub fn size_text(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1000.0 && unit + 1 < UNITS.len() {
        value /= 1000.0;
        unit += 1;
    }
    if unit >= 3 {
        format!("{value:.1} {}", UNITS[unit])
    } else {
        format!("{value:.0} {}", UNITS[unit])
    }
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

fn write_json(path: &Path, entry: &Entry) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    let tmp = path.with_extension("json.tmp");
    let bytes = serde_json::to_vec_pretty(entry).map_err(|e| e.to_string())?;
    std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, path).map_err(|e| e.to_string())
}

async fn save_poster(client: &ApiClient, poster: &str, root: &Path, item_id: &str) {
    if let Ok(lisek_core::ImageResponse::Fresh { bytes, .. }) =
        client.image(poster, None, None).await
    {
        let path = root
            .join(META_DIR)
            .join(format!("{}.jpg", safe_file_name(item_id)));
        let _ = std::fs::write(path, bytes);
    }
}

/// A file name without path separators or characters Windows refuses.
pub fn safe_file_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    let cleaned = cleaned.trim().trim_matches('.').to_owned();
    if cleaned.is_empty() {
        "download".to_owned()
    } else {
        cleaned
    }
}

/// A name in `root` that no file and no other download uses:
/// `Film.mkv`, else `Film (2).mkv`, ...
fn free_name(root: &Path, wanted: &str, taken: &[String]) -> String {
    let wanted = safe_file_name(wanted);
    let (stem, ext) = match wanted.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() => (stem.to_owned(), format!(".{ext}")),
        _ => (wanted.clone(), String::new()),
    };
    let used = |name: &str| {
        taken.iter().any(|t| t == name)
            || root.join(name).exists()
            || root.join(format!("{name}.{PART}")).exists()
    };
    if !used(&wanted) {
        return wanted;
    }
    (2..)
        .map(|n| format!("{stem} ({n}){ext}"))
        .find(|name| !used(name))
        .unwrap_or(wanted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_sizes() {
        assert_eq!(safe_file_name("a/b:c?.mkv"), "a_b_c_.mkv");
        assert_eq!(safe_file_name(" .. "), "download");
        let dir = std::env::temp_dir().join(format!("lisek-dl-names-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("Film.mkv"), b"x").unwrap();
        assert_eq!(free_name(&dir, "Film.mkv", &[]), "Film (2).mkv");
        assert_eq!(
            free_name(&dir, "Film.mkv", &["Film (2).mkv".to_owned()]),
            "Film (3).mkv"
        );
        assert_eq!(free_name(&dir, "Other.mkv", &[]), "Other.mkv");
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(size_text(999), "999 B");
        assert_eq!(size_text(350_000_000), "350 MB");
        assert_eq!(size_text(1_400_000_000), "1.4 GB");
    }

    #[test]
    fn entries_round_trip() {
        let dir = std::env::temp_dir().join(format!("lisek-dl-meta-{}", std::process::id()));
        let mut downloads = Downloads::load(Some(dir.clone()));
        let entry = Entry {
            item_id: "film-1".into(),
            title: "Film".into(),
            file_name: "Film.mkv".into(),
            size_bytes: 10,
            added_at: 5,
            ..Entry::default()
        };
        // Prepared only counts for a download that is running.
        downloads.running.insert(
            "film-1".into(),
            Running {
                cancel: Arc::new(AtomicBool::new(false)),
                done: 0,
                total: 0,
                sample: (0, Instant::now()),
                speed: 0.0,
            },
        );
        let mut gone = Downloads::load(Some(dir.clone()));
        let _ = gone.update(Message::Prepared(Box::new(entry.clone())));
        assert!(gone.entry("film-1").is_none(), "deleted before the ticket");
        let _ = downloads.update(Message::Prepared(Box::new(entry)));
        downloads.set_position("film-1", 42.0, Some(600.0));
        let loaded = Downloads::load(Some(dir.clone()));
        assert_eq!(
            loaded.entry("film-1").map(|e| e.position_seconds),
            Some(42.0)
        );
        assert!(loaded.file("film-1").is_none(), "not complete yet");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
