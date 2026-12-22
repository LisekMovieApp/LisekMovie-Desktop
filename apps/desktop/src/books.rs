//! Book libraries (M7): audiobooks and e-books, as a cover grid with
//! filters, and the page of one book.
//!
//! The page only browses. Listening goes to the app's audiobook player
//! through [`Message::Listen`], reading to the reader screen through
//! [`Message::Read`]; the app intercepts both.

use std::path::PathBuf;
use std::time::Duration;

use iced::widget::{
    Column, Row, Space, button, column, container, image, pick_list, row, text, text_input,
};
use iced::{Alignment, ContentFit, Element, Length, Padding, Task};

use lisek_core::{
    ApiClient, ApiError, Audiobook, AudiobookDetail, AudiobookProgress, BooksQuery, Ebook,
    EbookDetail, EbookFile, EbookProgress, Library, ReaderKind,
};
use lisek_ui::theme::tokens::{color, space as gap, text as font};
use lisek_ui::{Icon, style, widget};

use crate::i18n::{Lang, tr};
use crate::images::{Images, Shape};

const CARD: f32 = 160.0;
const FILTER_DELAY: Duration = Duration::from_millis(300);
/// Largest file the desktop downloads for reading or saving.
pub const MAX_BOOK_BYTES: u64 = 512 * 1024 * 1024;

/// Which kind of book library.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Audio,
    Ebook,
}

impl Kind {
    pub fn of(library_type: &str) -> Option<Self> {
        match library_type {
            "audiobooks" => Some(Self::Audio),
            "ebooks" => Some(Self::Ebook),
            _ => None,
        }
    }

    fn filters(self) -> [(&'static str, &'static str); 4] {
        match self {
            Kind::Audio => [
                ("", "books.filter_all"),
                ("in_progress", "books.filter_in_progress"),
                ("unheard", "books.filter_unheard"),
                ("finished", "books.filter_heard"),
            ],
            Kind::Ebook => [
                ("", "books.filter_all"),
                ("in_progress", "books.filter_in_progress"),
                ("unread", "books.filter_unread"),
                ("finished", "books.filter_read"),
            ],
        }
    }

    fn sorts(self) -> [(&'static str, &'static str); 5] {
        [
            ("title", "books.sort_title"),
            ("author", "books.sort_author"),
            ("series", "books.sort_series"),
            ("recent", "books.sort_recent"),
            match self {
                Kind::Audio => ("listened", "books.sort_listened"),
                Kind::Ebook => ("read", "books.sort_read"),
            },
        ]
    }
}

#[derive(Debug, Clone)]
pub enum Load<T> {
    Loading,
    Ready(T),
    Failed(String),
}

#[derive(Debug, Clone)]
pub enum List {
    Audio(Vec<Audiobook>),
    Ebook(Vec<Ebook>),
}

#[derive(Debug, Clone)]
enum Detail {
    Audio(Load<AudiobookDetail>),
    Ebook(Load<EbookDetail>),
}

/// An entry of the sort or group list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pick {
    value: &'static str,
    label: &'static str,
}

impl std::fmt::Display for Pick {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.label)
    }
}

/// Grouping of the list (web: none, by author, by series).
const GROUPS: [(&str, &str); 3] = [
    ("none", "books.group_none"),
    ("author", "books.group_author"),
    ("series", "books.group_series"),
];

/// Messages of the book pages.
#[derive(Debug, Clone)]
pub enum Message {
    Filter(&'static str),
    Sort(&'static str),
    SortPicked(Pick),
    Group(Pick),
    Query(String),
    QueryFire(u64),
    ListLoaded(u64, Box<Result<List, ApiError>>),
    Open(String),
    AudioLoaded(String, Box<Result<AudiobookDetail, ApiError>>),
    EbookLoaded(String, Box<Result<EbookDetail, ApiError>>),
    CloseDetail,
    /// Listen from this second of the shown audiobook.
    ListenAt(f64),
    /// Read this file of the shown e-book.
    ReadFile(String),
    /// Save this file of the shown e-book to the Downloads folder.
    Download(String),
    Downloaded(Box<Result<PathBuf, String>>),
    /// Mark the shown book finished (or not).
    Mark(bool),
    Marked(Box<Result<(), ApiError>>),
    DeleteBookmark(String),
    BookmarkDeleted(String, Box<Result<(), ApiError>>),
    /// To the app: play this audiobook from this second.
    Listen(Box<AudiobookDetail>, f64),
    /// To the app: open the reader on this file of the book.
    Read(Box<EbookDetail>, String),
}

/// One book library, or one book opened from elsewhere (home rows).
#[derive(Debug, Clone)]
pub struct BooksPage {
    client: ApiClient,
    library: Library,
    kind: Kind,
    filter: &'static str,
    sort: &'static str,
    /// "none", "author" or "series"; grouping is done here, on the list.
    group: &'static str,
    query: String,
    seq: u64,
    list: Load<List>,
    detail: Option<Detail>,
    detail_id: String,
    /// The book was opened directly: "back" leaves the page.
    direct: bool,
    pub notice: Option<String>,
    lang: Lang,
}

impl BooksPage {
    /// Changes the interface language.
    pub fn set_lang(&mut self, lang: Lang) {
        self.lang = lang;
    }

    pub fn open(
        lang: Lang,
        client: ApiClient,
        library: Library,
        kind: Kind,
    ) -> (Self, Task<Message>) {
        let mut page = Self::new(lang, client, library, kind);
        let task = page.load_list();
        (page, task)
    }

    /// The page of one book, without loading its library's list.
    pub fn open_book(
        lang: Lang,
        client: ApiClient,
        library: Library,
        kind: Kind,
        id: String,
    ) -> (Self, Task<Message>) {
        let mut page = Self::new(lang, client, library, kind);
        page.direct = true;
        let task = page.open_detail(id);
        (page, task)
    }

    fn new(lang: Lang, client: ApiClient, library: Library, kind: Kind) -> Self {
        Self {
            client,
            library,
            kind,
            filter: "",
            sort: "title",
            group: "none",
            query: String::new(),
            seq: 0,
            list: Load::Loading,
            detail: None,
            detail_id: String::new(),
            direct: false,
            notice: None,
            lang,
        }
    }

    pub fn library_id(&self) -> &str {
        &self.library.id
    }

    pub fn has_detail(&self) -> bool {
        self.detail.is_some()
    }

    /// Whether "back" should leave this page (a book opened directly).
    pub fn leaves_on_back(&self) -> bool {
        self.direct && self.detail.is_some()
    }

    pub fn reload(&mut self) -> Task<Message> {
        match self.detail.is_some() {
            true => {
                let id = self.detail_id.clone();
                self.open_detail(id)
            }
            false => self.load_list(),
        }
    }

    fn query(&self) -> BooksQuery {
        BooksQuery {
            q: Some(self.query.clone()),
            filter: Some(self.filter.to_owned()),
            sort: Some(self.sort.to_owned()),
        }
    }

    fn load_list(&mut self) -> Task<Message> {
        self.seq += 1;
        self.list = Load::Loading;
        let seq = self.seq;
        let client = self.client.clone();
        let library = self.library.id.clone();
        let query = self.query();
        let kind = self.kind;
        Task::perform(
            async move {
                Ok(match kind {
                    Kind::Audio => List::Audio(client.audiobooks(&library, &query).await?),
                    Kind::Ebook => List::Ebook(client.ebooks(&library, &query).await?),
                })
            },
            move |r| Message::ListLoaded(seq, Box::new(r)),
        )
    }

    fn open_detail(&mut self, id: String) -> Task<Message> {
        self.detail_id = id.clone();
        let client = self.client.clone();
        match self.kind {
            Kind::Audio => {
                self.detail = Some(Detail::Audio(Load::Loading));
                Task::perform(
                    {
                        let id = id.clone();
                        async move { client.audiobook(&id).await }
                    },
                    move |r| Message::AudioLoaded(id.clone(), Box::new(r)),
                )
            }
            Kind::Ebook => {
                self.detail = Some(Detail::Ebook(Load::Loading));
                Task::perform(
                    {
                        let id = id.clone();
                        async move { client.ebook(&id).await }
                    },
                    move |r| Message::EbookLoaded(id.clone(), Box::new(r)),
                )
            }
        }
    }

    /// Handles a message; returns a task and the images to fetch.
    /// `Listen` and `Read` are handled by the app.
    pub fn update(&mut self, message: Message) -> (Task<Message>, Vec<(String, Shape)>) {
        let none = (Task::none(), Vec::new());
        match message {
            Message::Listen(..) | Message::Read(..) => none,
            Message::Filter(filter) => {
                self.filter = filter;
                (self.load_list(), Vec::new())
            }
            Message::Sort(sort) => {
                self.sort = sort;
                (self.load_list(), Vec::new())
            }
            Message::SortPicked(pick) => self.update(Message::Sort(pick.value)),
            Message::Group(pick) => {
                self.group = pick.value;
                none
            }
            Message::Query(value) => {
                self.query = value;
                self.seq += 1;
                let seq = self.seq;
                (
                    Task::perform(crate::app::sleep(FILTER_DELAY), move |()| {
                        Message::QueryFire(seq)
                    }),
                    Vec::new(),
                )
            }
            Message::QueryFire(seq) if seq == self.seq => (self.load_list(), Vec::new()),
            Message::QueryFire(_) => none,
            Message::ListLoaded(seq, result) => {
                if seq != self.seq {
                    return none;
                }
                match *result {
                    Ok(list) => {
                        let images = list_images(&list);
                        self.list = Load::Ready(list);
                        (Task::none(), images)
                    }
                    Err(e) => {
                        self.list = Load::Failed(e.to_string());
                        none
                    }
                }
            }
            Message::Open(id) => (self.open_detail(id), Vec::new()),
            Message::AudioLoaded(id, result) => {
                if id != self.detail_id {
                    return none;
                }
                let Some(Detail::Audio(load)) = &mut self.detail else {
                    return none;
                };
                match *result {
                    Ok(book) => {
                        let images = book
                            .book
                            .cover_url()
                            .map(|c| vec![(c, Shape::Square)])
                            .unwrap_or_default();
                        *load = Load::Ready(book);
                        (Task::none(), images)
                    }
                    Err(e) => {
                        *load = Load::Failed(e.to_string());
                        none
                    }
                }
            }
            Message::EbookLoaded(id, result) => {
                if id != self.detail_id {
                    return none;
                }
                let Some(Detail::Ebook(load)) = &mut self.detail else {
                    return none;
                };
                match *result {
                    Ok(book) => {
                        let images = book
                            .book
                            .cover_url()
                            .map(|c| vec![(c, Shape::Poster)])
                            .unwrap_or_default();
                        *load = Load::Ready(book);
                        (Task::none(), images)
                    }
                    Err(e) => {
                        *load = Load::Failed(e.to_string());
                        none
                    }
                }
            }
            Message::CloseDetail => {
                self.detail = None;
                self.notice = None;
                if matches!(self.list, Load::Loading) || self.direct {
                    self.direct = false;
                    return (self.load_list(), Vec::new());
                }
                none
            }
            Message::ListenAt(at) => match &mut self.detail {
                Some(Detail::Audio(Load::Ready(book))) => {
                    // Mark the picked chapter at once (gold), as on the web.
                    book.book.position_seconds = Some(at);
                    book.book.finished = false;
                    (
                        Task::done(Message::Listen(Box::new(book.clone()), at)),
                        Vec::new(),
                    )
                }
                _ => none,
            },
            Message::ReadFile(file) => match &self.detail {
                Some(Detail::Ebook(Load::Ready(book))) => {
                    let Some(f) = book.files.iter().find(|f| f.id == file) else {
                        return none;
                    };
                    match f.kind() {
                        // No PDF engine in the app: the system viewer opens it.
                        ReaderKind::Pdf => (self.open_external(f.clone()), Vec::new()),
                        ReaderKind::Download => (self.download(f.clone()), Vec::new()),
                        _ => (
                            Task::done(Message::Read(Box::new(book.clone()), file)),
                            Vec::new(),
                        ),
                    }
                }
                _ => none,
            },
            Message::Download(file) => match &self.detail {
                Some(Detail::Ebook(Load::Ready(book))) => {
                    match book.files.iter().find(|f| f.id == file) {
                        Some(f) => (self.download(f.clone()), Vec::new()),
                        None => none,
                    }
                }
                _ => none,
            },
            Message::Downloaded(result) => {
                self.notice = Some(match *result {
                    Ok(path) => format!("{} {}", tr(self.lang, "books.saved"), path.display()),
                    Err(e) => format!("{} {e}", tr(self.lang, "books.download_failed")),
                });
                none
            }
            Message::Mark(finished) => {
                let client = self.client.clone();
                let id = self.detail_id.clone();
                let task = match &self.detail {
                    Some(Detail::Audio(Load::Ready(book))) => {
                        let progress = AudiobookProgress::mark(
                            finished,
                            book.book.position_seconds.unwrap_or(0.0),
                        );
                        Task::perform(
                            async move { client.audiobook_progress(&id, &progress).await },
                            |r| Message::Marked(Box::new(r)),
                        )
                    }
                    Some(Detail::Ebook(Load::Ready(book))) => {
                        let (file, locator) = match &book.progress {
                            Some(p) => (p.file_id.clone(), p.locator.clone()),
                            None => (book.preferred_file().map(|f| f.id.clone()), String::new()),
                        };
                        let progress = EbookProgress {
                            file_id: file,
                            locator: if finished { locator } else { String::new() },
                            fraction: if finished { 1.0 } else { 0.0 },
                            finished: Some(finished),
                        };
                        Task::perform(
                            async move { client.ebook_progress(&id, &progress).await },
                            |r| Message::Marked(Box::new(r)),
                        )
                    }
                    _ => return none,
                };
                (task, Vec::new())
            }
            Message::Marked(result) => match *result {
                Ok(()) => {
                    let id = self.detail_id.clone();
                    (self.open_detail(id), Vec::new())
                }
                Err(e) => {
                    self.notice = Some(e.to_string());
                    none
                }
            },
            Message::DeleteBookmark(id) => {
                let client = self.client.clone();
                (
                    Task::perform(
                        {
                            let id = id.clone();
                            async move { client.delete_bookmark(&id).await }
                        },
                        move |r| Message::BookmarkDeleted(id.clone(), Box::new(r)),
                    ),
                    Vec::new(),
                )
            }
            Message::BookmarkDeleted(id, result) => {
                match *result {
                    Ok(()) => {
                        if let Some(Detail::Audio(Load::Ready(book))) = &mut self.detail {
                            book.bookmarks.retain(|b| b.id != id);
                        }
                    }
                    Err(e) => self.notice = Some(e.to_string()),
                }
                none
            }
        }
    }

    /// Saves a file to the user's Downloads folder (else the home folder).
    fn download(&self, file: EbookFile) -> Task<Message> {
        let client = self.client.clone();
        Task::perform(
            async move {
                let bytes = client
                    .file_bytes(&file.download_path(), MAX_BOOK_BYTES)
                    .await
                    .map_err(|e| e.to_string())?;
                let dir = directories::UserDirs::new()
                    .and_then(|d| d.download_dir().map(PathBuf::from))
                    .or_else(|| directories::UserDirs::new().map(|d| d.home_dir().to_path_buf()))
                    .ok_or_else(|| "no Downloads folder".to_owned())?;
                let path = free_path(&dir, &safe_name(&file.name, &file.format));
                std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
                Ok(path)
            },
            |r| Message::Downloaded(Box::new(r)),
        )
    }

    /// Downloads a file to the cache and opens it in the system viewer.
    fn open_external(&self, file: EbookFile) -> Task<Message> {
        let client = self.client.clone();
        Task::perform(
            async move {
                let bytes = client
                    .file_bytes(&file.content_path(), MAX_BOOK_BYTES)
                    .await
                    .map_err(|e| e.to_string())?;
                let dir = std::env::temp_dir().join("lisekmovie-books");
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                let path = dir.join(safe_name(&file.name, &file.format));
                std::fs::write(&path, bytes).map_err(|e| e.to_string())?;
                open::that_detached(&path).map_err(|e| e.to_string())?;
                Ok(path)
            },
            |r| Message::Downloaded(Box::new(r)),
        )
    }

    // ---- view --------------------------------------------------------------

    pub fn view<'a>(&'a self, images: &'a Images) -> Element<'a, Message> {
        let lang = self.lang;
        let t = |key| tr(lang, key);
        let mut page = Column::new().spacing(gap::S6);
        if let Some(notice) = &self.notice {
            page = page.push(text(notice.as_str()).size(font::SM).color(color::TEXT_BODY));
        }
        if let Some(detail) = &self.detail {
            page = page.push(back_button(t("common.back")));
            page = page.push(match detail {
                Detail::Audio(Load::Ready(book)) => audiobook_view(lang, images, book),
                Detail::Ebook(Load::Ready(book)) => ebook_view(lang, images, book),
                Detail::Audio(other) => status(lang, other),
                Detail::Ebook(other) => status(lang, other),
            });
            return page.into();
        }

        // One row, as on the web: filters, search, sort and group lists.
        let filters = Row::with_children(self.kind.filters().iter().map(|(value, key)| {
            let value = *value;
            button(text(t(key)).size(font::SM))
                .padding(Padding::from([gap::S1, gap::S3]))
                .style(style::button_pill(value == self.filter))
                .on_press(Message::Filter(value))
                .into()
        }))
        .spacing(gap::S2);
        let sorts: Vec<Pick> = self
            .kind
            .sorts()
            .iter()
            .map(|(value, key)| Pick {
                value,
                label: t(key),
            })
            .collect();
        let sort = sorts.iter().find(|p| p.value == self.sort).cloned();
        let groups: Vec<Pick> = GROUPS
            .iter()
            .map(|(value, key)| Pick {
                value,
                label: t(key),
            })
            .collect();
        let group = groups.iter().find(|p| p.value == self.group).cloned();
        let labelled = |key, list: Element<'a, Message>| -> Element<'a, Message> {
            row![widget::muted(t(key)), list]
                .spacing(gap::S2)
                .align_y(Alignment::Center)
                .into()
        };
        let controls = row![
            filters,
            text_input(
                t(match self.kind {
                    Kind::Audio => "books.search_audio",
                    Kind::Ebook => "books.search_ebook",
                }),
                &self.query
            )
            .on_input(Message::Query)
            .style(style::input)
            .padding(Padding::from([6.0, gap::S2]))
            .size(font::SM)
            .width(Length::Fixed(200.0)),
            labelled(
                "books.sort",
                pick_list(sorts, sort, Message::SortPicked)
                    .text_size(font::SM)
                    .padding(Padding::from([6.0, gap::S2]))
                    .style(style::pick_list)
                    .into()
            ),
            labelled(
                "books.group",
                pick_list(groups, group, Message::Group)
                    .text_size(font::SM)
                    .padding(Padding::from([6.0, gap::S2]))
                    .style(style::pick_list)
                    .into()
            ),
        ]
        .spacing(gap::S3)
        .align_y(Alignment::Center)
        .wrap()
        .vertical_spacing(gap::S2);
        page = page
            .push(widget::page_title(self.library.name.as_str()))
            .push(controls);
        page = page.push(match &self.list {
            Load::Ready(list) => self.grid(images, list),
            other => status(lang, other),
        });
        page.into()
    }

    fn grid<'a>(&'a self, images: &'a Images, list: &'a List) -> Element<'a, Message> {
        let t = |key| tr(self.lang, key);
        // (group name, author, series, series index, card)
        let entries: Vec<Entry<'a>> = match list {
            List::Audio(books) => books
                .iter()
                .map(|b| {
                    let card = book_card_full(
                        images,
                        b.cover_url(),
                        Shape::Square,
                        &b.title,
                        &[],
                        byline(&b.author, &b.series, b.series_index),
                        b.fraction(),
                        Message::Open(b.id.clone()),
                    );
                    (b.author.clone(), b.series.clone(), b.series_index, card)
                })
                .collect(),
            List::Ebook(books) => books
                .iter()
                .map(|b| {
                    let card = book_card_full(
                        images,
                        b.cover_url(),
                        Shape::Poster,
                        &b.title,
                        &b.formats,
                        byline(&b.author, &b.series, b.series_index),
                        b.progress(),
                        Message::Open(b.id.clone()),
                    );
                    (b.author.clone(), b.series.clone(), b.series_index, card)
                })
                .collect(),
        };
        if entries.is_empty() {
            let key = if self.query.is_empty() && self.filter.is_empty() {
                match self.kind {
                    Kind::Audio => "books.empty_audio",
                    Kind::Ebook => "books.empty_ebook",
                }
            } else {
                "books.no_results"
            };
            return widget::muted(t(key)).into();
        }
        let wall = |cards: Vec<Element<'a, Message>>| -> Element<'a, Message> {
            Row::with_children(cards)
                .spacing(gap::S4)
                .wrap()
                .vertical_spacing(gap::S4)
                .into()
        };
        if self.group == "none" {
            return wall(entries.into_iter().map(|e| e.3).collect());
        }
        // Web `groupBy`: named groups A–Z, the unnamed one last; a series
        // in its reading order.
        let by_series = self.group == "series";
        let mut groups: Vec<Group<'a>> = Vec::new();
        for (author, series, index, card) in entries {
            let name = if by_series { series } else { author }
                .map(|n| n.trim().to_owned())
                .unwrap_or_default();
            match groups.iter_mut().find(|(n, _)| *n == name) {
                Some((_, cards)) => cards.push((index, card)),
                None => groups.push((name, vec![(index, card)])),
            }
        }
        groups.sort_by(|(a, _), (b, _)| match (a.is_empty(), b.is_empty()) {
            (true, false) => std::cmp::Ordering::Greater,
            (false, true) => std::cmp::Ordering::Less,
            _ => a.to_lowercase().cmp(&b.to_lowercase()),
        });
        let mut column = Column::new().spacing(gap::S6);
        for (name, mut cards) in groups {
            if by_series {
                cards.sort_by(|a, b| {
                    a.0.unwrap_or(1e9)
                        .partial_cmp(&b.0.unwrap_or(1e9))
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
            }
            let title = if !name.is_empty() {
                name
            } else if by_series {
                t("books.no_series").to_owned()
            } else {
                t("books.no_author").to_owned()
            };
            column = column.push(
                column![
                    widget::section_title(title),
                    wall(cards.into_iter().map(|c| c.1).collect())
                ]
                .spacing(gap::S3),
            );
        }
        column.into()
    }
}

/// A card of the list with what grouping needs: author, series, index.
type Entry<'a> = (
    Option<String>,
    Option<String>,
    Option<f64>,
    Element<'a, Message>,
);

/// A named group of cards, each with its series index.
type Group<'a> = (String, Vec<(Option<f64>, Element<'a, Message>)>);

/// "Author · Series #2" under a book card.
fn byline(author: &Option<String>, series: &Option<String>, index: Option<f64>) -> String {
    let mut parts: Vec<String> = Vec::new();
    if let Some(author) = author.as_deref().filter(|a| !a.is_empty()) {
        parts.push(author.to_owned());
    }
    if let Some(series) = series_text(series, index) {
        parts.push(series);
    }
    parts.join(" · ")
}

fn back_button<'a>(label: &'a str) -> Element<'a, Message> {
    button(
        row![
            widget::icon(Icon::Back, 16.0, color::TEXT_BODY),
            text(label).size(font::SM)
        ]
        .spacing(gap::S2)
        .align_y(Alignment::Center),
    )
    .padding(Padding::from([gap::S1, gap::S2]))
    .style(style::button_nav(false))
    .on_press(Message::CloseDetail)
    .into()
}

fn status<'a, T>(lang: Lang, load: &Load<T>) -> Element<'a, Message> {
    match load {
        Load::Failed(e) => text(e.clone()).size(font::SM).color(color::ERROR).into(),
        _ => widget::muted(tr(lang, "common.loading")).into(),
    }
}

fn list_images(list: &List) -> Vec<(String, Shape)> {
    match list {
        List::Audio(books) => books
            .iter()
            .filter_map(Audiobook::cover_url)
            .map(|c| (c, Shape::Square))
            .collect(),
        List::Ebook(books) => books
            .iter()
            .filter_map(Ebook::cover_url)
            .map(|c| (c, Shape::Poster))
            .collect(),
    }
}

/// Cover size for a shape at the card width.
fn cover_size(shape: Shape, width: f32) -> (f32, f32) {
    match shape {
        Shape::Poster => (width, width * 1.5),
        _ => (width, width),
    }
}

pub fn cover<'a, M: 'a>(
    images: &'a Images,
    path: Option<&str>,
    shape: Shape,
    width: f32,
) -> Element<'a, M> {
    cover_titled(images, path, shape, width, None)
}

/// A cover; without a picture, the icon with the title under it.
pub fn cover_titled<'a, M: 'a>(
    images: &'a Images,
    path: Option<&str>,
    shape: Shape,
    width: f32,
    title: Option<&'a str>,
) -> Element<'a, M> {
    let (w, h) = cover_size(shape, width);
    match path.and_then(|p| images.get(p)) {
        Some(picture) => image(picture.handle.clone())
            .content_fit(ContentFit::Fill)
            .width(Length::Fixed(w))
            .height(Length::Fixed(h))
            .border_radius(6.0)
            .into(),
        None => container({
            let mut inner = column![widget::icon(
                if shape == Shape::Square {
                    Icon::Headphones
                } else {
                    Icon::Book
                },
                32.0,
                color::TEXT_DISABLED,
            )]
            .spacing(gap::S2)
            .align_x(Alignment::Center);
            if let Some(title) = title {
                inner = inner.push(
                    text(title)
                        .size(font::SM)
                        .color(color::TEXT_MUTED)
                        .align_x(iced::alignment::Horizontal::Center),
                );
            }
            container(inner).padding(gap::S3)
        })
        .center_x(Length::Fixed(w))
        .center_y(Length::Fixed(h))
        .style(style::container_placeholder)
        .into(),
    }
}

pub fn progress_bar<'a, M: 'a>(progress: f32, width: f32) -> Element<'a, M> {
    let filled = (width * progress.clamp(0.0, 1.0)).max(2.0);
    container(
        container(Space::new())
            .width(Length::Fixed(filled))
            .height(Length::Fixed(3.0))
            .style(style::container_progress_fill),
    )
    .width(Length::Fixed(width))
    .height(Length::Fixed(3.0))
    .style(style::container_progress_track)
    .into()
}

/// A book cover with its title, author and progress.
pub fn book_card<'a, M: Clone + 'a>(
    images: &'a Images,
    path: Option<String>,
    shape: Shape,
    title: &'a str,
    sub: String,
    progress: f32,
    message: M,
) -> Element<'a, M> {
    book_card_full(images, path, shape, title, &[], sub, progress, message)
}

/// A book card with its file formats (web: small `EPUB` `PDF` tags) under
/// the title. Without a cover the title is written on the tile.
#[allow(clippy::too_many_arguments)]
pub fn book_card_full<'a, M: Clone + 'a>(
    images: &'a Images,
    path: Option<String>,
    shape: Shape,
    title: &'a str,
    formats: &'a [String],
    sub: String,
    progress: f32,
    message: M,
) -> Element<'a, M> {
    let mut body = column![cover_titled(
        images,
        path.as_deref(),
        shape,
        CARD,
        Some(title)
    )]
    .spacing(gap::S1);
    if progress > 0.0 {
        body = body.push(progress_bar(progress, CARD));
    }
    body = body.push(
        text(crate::browse::fit_line(title, font::SM, CARD))
            .size(font::SM)
            .color(color::TEXT_PRIMARY)
            .wrapping(text::Wrapping::None),
    );
    if !formats.is_empty() {
        body = body.push(
            Row::with_children(formats.iter().map(|f| {
                container(text(f.to_uppercase()).size(10.0).color(color::TEXT_MUTED))
                    .padding(Padding::from([0.0, 4.0]))
                    .style(style::container_chip)
                    .into()
            }))
            .spacing(gap::S1),
        );
    }
    body = body.push(
        text(crate::browse::fit_line(&sub, font::XS, CARD))
            .size(font::XS)
            .color(color::TEXT_MUTED)
            .wrapping(text::Wrapping::None),
    );
    button(body.width(Length::Fixed(CARD)).clip(true))
        .padding(4)
        .style(style::button_card)
        .on_press(message)
        .into()
}

/// `1 h 05 min` style length of a book.
pub fn length(seconds: f64) -> String {
    let minutes = (seconds.max(0.0) / 60.0).round() as u64;
    match minutes / 60 {
        0 => format!("{minutes} min"),
        h => format!("{h} h {:02} min", minutes % 60),
    }
}

/// `1:02:03` / `2:03` position.
pub fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{}:{:02}", s / 60, s % 60)
    }
}

fn meta_line<'a>(label: &'a str, value: String) -> Element<'a, Message> {
    row![
        text(label)
            .size(font::SM)
            .color(color::TEXT_MUTED)
            .width(Length::Fixed(120.0)),
        text(value).size(font::SM).color(color::TEXT_BODY),
    ]
    .spacing(gap::S3)
    .into()
}

fn series_text(series: &Option<String>, index: Option<f64>) -> Option<String> {
    let series = series.as_ref()?;
    Some(match index {
        Some(i) if i.fract() == 0.0 => format!("{series} #{}", i as i64),
        Some(i) => format!("{series} #{i}"),
        None => series.clone(),
    })
}

fn audiobook_view<'a>(
    lang: Lang,
    images: &'a Images,
    detail: &'a AudiobookDetail,
) -> Element<'a, Message> {
    let t = |key| tr(lang, key);
    let book = &detail.book;
    let resume = detail.resume_at();
    let mut buttons = Row::new().spacing(gap::S2);
    if resume > 1.0 {
        buttons = buttons
            .push(
                widget::primary_button(t("books.continue_listening"))
                    .on_press(Message::ListenAt(resume)),
            )
            .push(widget::secondary_button(t("books.from_start")).on_press(Message::ListenAt(0.0)));
    } else {
        buttons = buttons
            .push(widget::primary_button(t("books.listen")).on_press(Message::ListenAt(0.0)));
    }
    buttons = buttons.push(
        widget::secondary_button(t(if book.finished {
            "books.unmark_heard"
        } else {
            "books.mark_heard"
        }))
        .on_press(Message::Mark(!book.finished)),
    );

    let mut meta = Column::new().spacing(gap::S1);
    if let Some(author) = &book.author {
        meta = meta.push(meta_line(t("books.author"), author.clone()));
    }
    if let Some(narrator) = &book.narrator {
        meta = meta.push(meta_line(t("books.narrator"), narrator.clone()));
    }
    if let Some(series) = series_text(&book.series, book.series_index) {
        meta = meta.push(meta_line(t("books.series"), series));
    }
    if let Some(year) = book.year {
        meta = meta.push(meta_line(t("books.year"), year.to_string()));
    }
    meta = meta.push(meta_line(t("books.length"), length(detail.duration())));
    if let Some(position) = book.position_seconds.filter(|p| *p > 1.0 && !book.finished) {
        meta = meta.push(meta_line(t("books.position"), clock(position)));
    }

    let mut info = column![widget::page_title(book.title.as_str()), meta, buttons].spacing(gap::S4);
    if book.fraction() > 0.0 {
        info = info.push(progress_bar(book.fraction(), 320.0));
    }
    if let Some(description) = &book.description {
        info = info.push(
            text(description.as_str())
                .size(font::SM)
                .color(color::TEXT_BODY),
        );
    }
    let header = row![
        cover(images, book.cover_url().as_deref(), Shape::Square, 240.0),
        info.width(Length::Fill)
    ]
    .spacing(gap::S6);

    let chapters: Element<'a, Message> = if detail.chapters.is_empty() {
        widget::muted(t("books.no_chapters")).into()
    } else {
        let current = book.position_seconds.and_then(|p| detail.chapter_at(p));
        Column::with_children(detail.chapters.iter().enumerate().map(|(i, c)| {
            let active = current == Some(i) && !book.finished;
            button(
                row![
                    text(format!("{}.", i + 1))
                        .size(font::SM)
                        .color(color::TEXT_MUTED)
                        .width(Length::Fixed(36.0)),
                    text(c.title.as_str())
                        .size(font::SM)
                        .color(if active {
                            color::GOLD
                        } else {
                            color::TEXT_PRIMARY
                        })
                        .width(Length::Fill),
                    text(clock(c.start_seconds))
                        .size(font::XS)
                        .color(color::TEXT_MUTED),
                ]
                .spacing(gap::S3)
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([gap::S1, gap::S2]))
            .width(Length::Fill)
            .style(style::button_row(active))
            .on_press(Message::ListenAt(c.start_seconds))
            .into()
        }))
        .spacing(2)
        .into()
    };

    let bookmarks: Element<'a, Message> = if detail.bookmarks.is_empty() {
        widget::muted(t("books.no_bookmarks")).into()
    } else {
        Column::with_children(detail.bookmarks.iter().map(|b| {
            row![
                button(
                    row![
                        widget::icon(Icon::Bookmark, 16.0, color::GOLD),
                        text(clock(b.position_seconds)).size(font::SM),
                        text(b.note.clone().unwrap_or_default())
                            .size(font::SM)
                            .color(color::TEXT_MUTED),
                    ]
                    .spacing(gap::S2)
                    .align_y(Alignment::Center),
                )
                .padding(Padding::from([gap::S1, gap::S2]))
                .width(Length::Fill)
                .style(style::button_row(false))
                .on_press(Message::ListenAt(b.position_seconds)),
                widget::icon_button(Icon::Trash).on_press(Message::DeleteBookmark(b.id.clone())),
            ]
            .spacing(gap::S2)
            .align_y(Alignment::Center)
            .into()
        }))
        .spacing(2)
        .into()
    };

    column![
        header,
        widget::section_title(t("books.chapters")),
        chapters,
        widget::section_title(t("books.bookmarks")),
        bookmarks,
    ]
    .spacing(gap::S4)
    .into()
}

fn ebook_view<'a>(lang: Lang, images: &'a Images, detail: &'a EbookDetail) -> Element<'a, Message> {
    let t = |key| tr(lang, key);
    let book = &detail.book;
    let mut buttons = Row::new().spacing(gap::S2);
    if let Some(file) = detail.preferred_file() {
        let started = detail.progress.as_ref().is_some_and(|p| p.fraction > 0.0) && !book.finished;
        let label = match file.kind() {
            ReaderKind::Pdf => "books.open_pdf",
            ReaderKind::Download => "books.download",
            _ if started => "books.continue_reading",
            _ => "books.read",
        };
        buttons = buttons
            .push(widget::primary_button(t(label)).on_press(Message::ReadFile(file.id.clone())));
    }
    buttons = buttons.push(
        widget::secondary_button(t(if book.finished {
            "books.unmark_read"
        } else {
            "books.mark_read"
        }))
        .on_press(Message::Mark(!book.finished)),
    );

    let mut meta = Column::new().spacing(gap::S1);
    if let Some(author) = &book.author {
        meta = meta.push(meta_line(t("books.author"), author.clone()));
    }
    if let Some(series) = series_text(&book.series, book.series_index) {
        meta = meta.push(meta_line(t("books.series"), series));
    }
    if let Some(year) = book.year {
        meta = meta.push(meta_line(t("books.year"), year.to_string()));
    }
    if let Some(publisher) = &book.publisher {
        meta = meta.push(meta_line(t("books.publisher"), publisher.clone()));
    }
    if book.progress() > 0.0 {
        meta = meta.push(meta_line(
            t("books.progress"),
            format!("{:.0}%", book.progress() * 100.0),
        ));
    }

    let mut info = column![widget::page_title(book.title.as_str()), meta, buttons].spacing(gap::S4);
    if book.progress() > 0.0 {
        info = info.push(progress_bar(book.progress(), 320.0));
    }
    if let Some(description) = &book.description {
        info = info.push(
            text(description.as_str())
                .size(font::SM)
                .color(color::TEXT_BODY),
        );
    }
    let header = row![
        cover(images, book.cover_url().as_deref(), Shape::Poster, 220.0),
        info.width(Length::Fill)
    ]
    .spacing(gap::S6);

    let files = Column::with_children(detail.files.iter().map(|f| {
        let kind = f.kind();
        let mut line = row![
            text(f.format.to_uppercase())
                .size(font::SM)
                .color(color::GOLD)
                .width(Length::Fixed(64.0)),
            text(f.name.as_str())
                .size(font::SM)
                .color(color::TEXT_BODY)
                .width(Length::Fill),
        ]
        .spacing(gap::S3)
        .align_y(Alignment::Center);
        if let Some(size) = f.file_size.filter(|s| *s > 0) {
            line = line.push(
                text(format!("{:.1} MB", size as f64 / 1_048_576.0))
                    .size(font::XS)
                    .color(color::TEXT_MUTED),
            );
        }
        let read_label = match kind {
            ReaderKind::Pdf => Some("books.open_pdf"),
            ReaderKind::Convert => Some("books.read_converted"),
            ReaderKind::Download => None,
            _ => Some("books.read"),
        };
        if let Some(label) = read_label {
            line = line
                .push(widget::secondary_button(t(label)).on_press(Message::ReadFile(f.id.clone())));
        }
        line = line.push(
            widget::secondary_button(t("books.download")).on_press(Message::Download(f.id.clone())),
        );
        line.into()
    }))
    .spacing(gap::S2);

    column![header, widget::section_title(t("books.formats")), files]
        .spacing(gap::S4)
        .into()
}

/// A file name without folders or characters file systems refuse.
fn safe_name(name: &str, format: &str) -> String {
    let base = name.rsplit(['/', '\\']).next().unwrap_or(name);
    let mut clean: String = base
        .chars()
        .map(|c| match c {
            '<' | '>' | ':' | '"' | '|' | '?' | '*' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    clean = clean
        .trim_matches(|c: char| c == '.' || c.is_whitespace())
        .to_owned();
    if clean.is_empty() {
        clean = format!("book.{format}");
    }
    clean
}

/// `dir/name`, or `dir/name (2)` and so on when it exists.
fn free_path(dir: &std::path::Path, name: &str) -> PathBuf {
    let first = dir.join(name);
    if !first.exists() {
        return first;
    }
    let (stem, ext) = match name.rsplit_once('.') {
        Some((s, e)) => (s, format!(".{e}")),
        None => (name, String::new()),
    };
    (2..1000)
        .map(|n| dir.join(format!("{stem} ({n}){ext}")))
        .find(|p| !p.exists())
        .unwrap_or(first)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_names() {
        assert_eq!(
            safe_name("../x/Lalka: tom 1.epub", "epub"),
            "Lalka_ tom 1.epub"
        );
        assert_eq!(safe_name("..", "pdf"), "book.pdf");
    }

    #[test]
    fn lengths_and_clocks() {
        assert_eq!(length(65.0 * 60.0), "1 h 05 min");
        assert_eq!(length(59.0), "1 min");
        assert_eq!(clock(3723.0), "1:02:03");
        assert_eq!(clock(83.0), "1:23");
    }
}
