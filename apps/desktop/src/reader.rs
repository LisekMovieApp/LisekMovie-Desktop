//! The e-book reader (M7), a screen of its own like the video player.
//!
//! - EPUB, the server's cleaned HTML (FB2, HTML) and text are shown as
//!   blocks of text by [`lisek_core::reader`], one chapter at a time, in a
//!   scrolled column; pictures of EPUBs are decoded off the UI thread.
//! - Comics (CBZ/CBR) are the server's page pictures, one page at a time.
//! - PDF has no engine in the app: the book page opens it in the system
//!   viewer instead (see `UI_PARITY.md`).
//!
//! The place is saved like the web reader does (`epubcfi(...)`, `pos:`,
//! `page:`; see [`lisek_core::reader`]) every 15 s when it changed, on a
//! chapter change and when the reader closes.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use iced::keyboard::{self, Key, key::Named};
use iced::widget::scrollable::{RelativeOffset, Viewport};
use iced::widget::{Column, Space, button, column, container, image, operation, row, text};
use iced::{Alignment, ContentFit, Element, Length, Padding, Subscription, Task};

use lisek_core::reader::{self as doc, Block, Document};
use lisek_core::{
    ApiClient, ApiError, ComicInfo, EbookDetail, EbookFile, EbookProgress, ImageResponse,
    ReaderKind,
};
use lisek_ui::theme::tokens::{color, space as gap, text as font};
use lisek_ui::{Icon, style, widget};

use crate::books::MAX_BOOK_BYTES;
use crate::i18n::{Lang, tr};

const SCROLL: &str = "reader-text";
const TEXT_WIDTH: f32 = 760.0;
const SAVE_EVERY: Duration = Duration::from_secs(15);
/// Comic pages kept decoded around the current one.
const PAGE_CACHE: usize = 8;

/// What the reader shows.
#[derive(Debug, Clone)]
pub enum Content {
    Text(Arc<Document>),
    Comic(ComicInfo),
}

/// A decoded picture and its size in pixels.
#[derive(Debug, Clone)]
pub struct Picture {
    handle: image::Handle,
    width: u32,
    height: u32,
}

/// Messages of the reader.
#[derive(Debug, Clone)]
pub enum Message {
    Loaded(Box<Result<Content, String>>),
    Pictures(usize, Arc<HashMap<String, Picture>>),
    Page(usize, Box<Result<Picture, String>>),
    Scrolled(Viewport),
    /// Move to the place after layout (a chapter just opened).
    Snap(u64),
    Next,
    Previous,
    Section(usize),
    GoTo(usize, usize),
    ToggleToc,
    FontSize(f32),
    Key(keyboard::Event),
    Tick,
    Saved(Box<Result<(), ApiError>>),
    /// To the app: close the reader.
    Close,
}

#[derive(Debug)]
enum Load<T> {
    Loading,
    Ready(T),
    Failed(String),
}

/// The reader screen.
#[derive(Debug)]
pub struct Reader {
    lang: Lang,
    client: ApiClient,
    book: EbookDetail,
    file: EbookFile,
    content: Load<Content>,
    /// Current chapter of a text book.
    section: usize,
    /// Place in the chapter, 0..=1.
    inside: f32,
    /// Where to snap once the chapter is laid out.
    target: f32,
    snap_seq: u64,
    viewport_height: f32,
    /// Current page of a comic (0-based).
    page: usize,
    pages: HashMap<usize, Picture>,
    pictures: HashMap<String, Picture>,
    pub font_size: f32,
    show_toc: bool,
    saved: Option<(String, f32)>,
    error: Option<String>,
}

impl Reader {
    /// Changes the interface language.
    pub fn set_lang(&mut self, lang: Lang) {
        self.lang = lang;
    }

    pub fn open(
        lang: Lang,
        client: ApiClient,
        book: EbookDetail,
        file_id: &str,
        font_size: f32,
    ) -> (Self, Task<Message>) {
        let file = book
            .files
            .iter()
            .find(|f| f.id == file_id)
            .cloned()
            .unwrap_or_default();
        let reader = Self {
            lang,
            client: client.clone(),
            book,
            file: file.clone(),
            content: Load::Loading,
            section: 0,
            inside: 0.0,
            target: 0.0,
            snap_seq: 0,
            viewport_height: 600.0,
            page: 0,
            pages: HashMap::new(),
            pictures: HashMap::new(),
            font_size,
            show_toc: false,
            saved: None,
            error: None,
        };
        let task = Task::perform(load(client, file), |r| Message::Loaded(Box::new(r)));
        (reader, task)
    }

    pub fn subscription(&self) -> Subscription<Message> {
        iced::time::every(SAVE_EVERY).map(|_| Message::Tick)
    }

    fn document(&self) -> Option<&Arc<Document>> {
        match &self.content {
            Load::Ready(Content::Text(d)) => Some(d),
            _ => None,
        }
    }

    fn comic(&self) -> Option<ComicInfo> {
        match &self.content {
            Load::Ready(Content::Comic(c)) => Some(*c),
            _ => None,
        }
    }

    fn is_epub(&self) -> bool {
        matches!(self.file.kind(), ReaderKind::Epub | ReaderKind::Convert)
    }

    /// The place now: (locator, fraction of the book).
    fn place(&self) -> Option<(String, f32)> {
        if let Some(document) = self.document() {
            let fraction = document.fraction(self.section, self.inside);
            let locator = if self.is_epub() {
                document.section_locator(self.section)
            } else {
                doc::pos_locator(fraction)
            };
            return Some((locator, fraction));
        }
        let comic = self.comic()?;
        let fraction = if comic.pages > 1 {
            self.page as f32 / (comic.pages - 1) as f32
        } else {
            1.0
        };
        Some((doc::page_locator(self.page), fraction))
    }

    /// Saves the place when it moved.
    pub fn save(&mut self) -> Task<Message> {
        let Some((locator, fraction)) = self.place() else {
            return Task::none();
        };
        if let Some((l, f)) = &self.saved
            && *l == locator
            && (f - fraction).abs() < 0.002
        {
            return Task::none();
        }
        self.saved = Some((locator.clone(), fraction));
        let progress = EbookProgress::new(&self.file.id, locator, fraction);
        let client = self.client.clone();
        let id = self.book.book.id.clone();
        Task::perform(
            async move { client.ebook_progress(&id, &progress).await },
            |r| Message::Saved(Box::new(r)),
        )
    }

    /// The saved place of this file, if any.
    fn restore(&mut self) {
        let Some(progress) = self.book.progress.clone() else {
            return;
        };
        if progress
            .file_id
            .as_ref()
            .is_some_and(|id| *id != self.file.id)
        {
            return;
        }
        if let Some(comic) = self.comic() {
            self.page = doc::parse_page(&progress.locator)
                .unwrap_or(0)
                .min(comic.pages.saturating_sub(1));
            return;
        }
        let Some(document) = self.document().cloned() else {
            return;
        };
        if let Some(fraction) = doc::parse_pos(&progress.locator) {
            let (section, inside) = document.locate(fraction);
            self.section = section;
            self.target = inside;
        } else if let Some(section) = document.section_of_cfi(&progress.locator) {
            self.section = section;
            // The fraction places us inside the chapter when it agrees.
            self.target = document
                .inside_of(section, progress.fraction)
                .unwrap_or(0.0);
        } else {
            let (section, inside) = document.locate(progress.fraction);
            self.section = section;
            self.target = inside;
        }
        self.saved = Some((progress.locator, progress.fraction));
    }

    fn open_section(&mut self, index: usize, at: f32) -> Task<Message> {
        let Some(document) = self.document().cloned() else {
            return Task::none();
        };
        let index = index.min(document.sections.len().saturating_sub(1));
        let changed = index != self.section;
        self.section = index;
        self.inside = at;
        self.target = at;
        let save = if changed { self.save() } else { Task::none() };
        Task::batch([save, self.pictures_for(&document), self.snap_later()])
    }

    fn snap_later(&mut self) -> Task<Message> {
        self.snap_seq += 1;
        let seq = self.snap_seq;
        Task::perform(crate::app::sleep(Duration::from_millis(60)), move |()| {
            Message::Snap(seq)
        })
    }

    /// Decodes the pictures of the current chapter off the UI thread.
    fn pictures_for(&self, document: &Arc<Document>) -> Task<Message> {
        let Some(section) = document.sections.get(self.section) else {
            return Task::none();
        };
        let wanted: Vec<(String, Vec<u8>)> = section
            .blocks
            .iter()
            .filter_map(|b| match b {
                Block::Image(key) if !self.pictures.contains_key(key) => document
                    .images
                    .get(key)
                    .map(|bytes| (key.clone(), bytes.clone())),
                _ => None,
            })
            .collect();
        if wanted.is_empty() {
            return Task::none();
        }
        let index = self.section;
        Task::perform(
            async move {
                let decoded = off_thread(move || {
                    wanted
                        .into_iter()
                        .filter_map(|(key, bytes)| decode(&bytes, 1400, 1800).map(|p| (key, p)))
                        .collect::<HashMap<_, _>>()
                })
                .await
                .unwrap_or_default();
                Arc::new(decoded)
            },
            move |pictures| Message::Pictures(index, pictures),
        )
    }

    fn load_pages(&mut self) -> Task<Message> {
        let Some(comic) = self.comic() else {
            return Task::none();
        };
        // Drop pages far away.
        let keep = self.page.saturating_sub(2)..self.page + PAGE_CACHE;
        self.pages.retain(|p, _| keep.contains(p));
        let wanted: Vec<usize> = [self.page, self.page + 1, self.page + 2]
            .into_iter()
            .filter(|p| *p < comic.pages && !self.pages.contains_key(p))
            .collect();
        Task::batch(wanted.into_iter().map(|page| {
            let client = self.client.clone();
            let path = self.file.page_path(page);
            Task::perform(
                async move {
                    let bytes = match client.image(&path, None, None).await {
                        Ok(ImageResponse::Fresh { bytes, .. }) => bytes,
                        Ok(ImageResponse::NotModified) => return Err("304".to_owned()),
                        Err(e) => return Err(e.to_string()),
                    };
                    off_thread(move || decode(&bytes, 1800, 2600))
                        .await
                        .flatten()
                        .ok_or_else(|| "bad picture".to_owned())
                },
                move |r| Message::Page(page, Box::new(r)),
            )
        }))
    }

    fn turn(&mut self, forward: bool) -> Task<Message> {
        if let Some(comic) = self.comic() {
            // Right-to-left comics turn the other way.
            let forward = forward != comic.right_to_left;
            let page = if forward {
                (self.page + 1).min(comic.pages.saturating_sub(1))
            } else {
                self.page.saturating_sub(1)
            };
            if page != self.page {
                self.page = page;
                return Task::batch([self.load_pages(), self.save()]);
            }
            return Task::none();
        }
        let Some(document) = self.document().cloned() else {
            return Task::none();
        };
        let step = self.viewport_height * 0.9;
        if forward {
            if self.inside >= 0.999 && self.section + 1 < document.sections.len() {
                return self.open_section(self.section + 1, 0.0);
            }
            operation::scroll_by(SCROLL, operation::AbsoluteOffset { x: 0.0, y: step })
        } else {
            if self.inside <= 0.001 && self.section > 0 {
                return self.open_section(self.section - 1, 1.0);
            }
            operation::scroll_by(SCROLL, operation::AbsoluteOffset { x: 0.0, y: -step })
        }
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Close => Task::none(),
            Message::Loaded(result) => match *result {
                Ok(content) => {
                    self.content = Load::Ready(content);
                    self.restore();
                    if self.comic().is_some() {
                        return self.load_pages();
                    }
                    // Opening is not a move: nothing to save yet.
                    self.inside = self.target;
                    if self.saved.is_none() {
                        self.saved = self.place();
                    }
                    let pictures = match self.document().cloned() {
                        Some(document) => self.pictures_for(&document),
                        None => Task::none(),
                    };
                    Task::batch([pictures, self.snap_later()])
                }
                Err(e) => {
                    self.content = Load::Failed(e);
                    Task::none()
                }
            },
            Message::Pictures(section, pictures) => {
                if section == self.section {
                    self.pictures
                        .extend(pictures.iter().map(|(k, v)| (k.clone(), v.clone())));
                    // Pictures change the height: keep the place.
                    let at = self.inside;
                    self.target = at;
                    return self.snap_later();
                }
                Task::none()
            }
            Message::Page(page, result) => {
                match *result {
                    Ok(picture) => {
                        self.pages.insert(page, picture);
                    }
                    Err(e) if page == self.page => {
                        self.error = Some(format!("{} {e}", tr(self.lang, "reader.page_failed")));
                    }
                    Err(_) => {}
                }
                Task::none()
            }
            Message::Scrolled(viewport) => {
                self.inside = viewport.relative_offset().y.clamp(0.0, 1.0);
                if viewport.content_bounds().height <= viewport.bounds().height + 1.0 {
                    // A chapter shorter than the window is read once shown.
                    self.inside = 1.0;
                }
                self.viewport_height = viewport.bounds().height;
                Task::none()
            }
            Message::Snap(seq) if seq == self.snap_seq => operation::snap_to(
                SCROLL,
                RelativeOffset {
                    x: 0.0,
                    y: self.target,
                },
            ),
            Message::Snap(_) => Task::none(),
            Message::Next => self.turn(true),
            Message::Previous => self.turn(false),
            Message::Section(index) => self.open_section(index, 0.0),
            Message::GoTo(section, block) => {
                let at = self
                    .document()
                    .and_then(|d| d.sections.get(section))
                    .map_or(0.0, |s| block_fraction(s, block));
                self.show_toc = false;
                self.open_section(section, at)
            }
            Message::ToggleToc => {
                self.show_toc = !self.show_toc;
                Task::none()
            }
            Message::FontSize(size) => {
                self.font_size = size.clamp(
                    *lisek_storage::READER_FONT_RANGE.start(),
                    *lisek_storage::READER_FONT_RANGE.end(),
                );
                self.target = self.inside;
                self.snap_later()
            }
            Message::Key(event) => self.on_key(event),
            Message::Tick => self.save(),
            Message::Saved(result) => {
                if let Err(error) = *result {
                    tracing::debug!(?error, "e-book progress not saved");
                    // Try again at the next tick.
                    self.saved = None;
                }
                Task::none()
            }
        }
    }

    fn on_key(&mut self, event: keyboard::Event) -> Task<Message> {
        let keyboard::Event::KeyPressed { key, modifiers, .. } = event else {
            return Task::none();
        };
        match key.as_ref() {
            Key::Named(Named::Escape) => Task::done(Message::Close),
            Key::Named(Named::ArrowRight | Named::PageDown | Named::Space) => self.turn(true),
            Key::Named(Named::ArrowLeft | Named::PageUp) => self.turn(false),
            Key::Named(Named::Home) if self.comic().is_some() => {
                self.page = 0;
                Task::batch([self.load_pages(), self.save()])
            }
            Key::Character("+" | "=") if !modifiers.command() || modifiers.command() => {
                self.update(Message::FontSize(self.font_size + 1.0))
            }
            Key::Character("-") => self.update(Message::FontSize(self.font_size - 1.0)),
            Key::Character("t") => self.update(Message::ToggleToc),
            _ => Task::none(),
        }
    }

    // ---- view --------------------------------------------------------------

    pub fn view(&self) -> Element<'_, Message> {
        let t = |key| tr(self.lang, key);
        let place = self
            .place()
            .map(|(_, f)| format!("{:.0}%", f * 100.0))
            .unwrap_or_default();
        let chapter = match (self.document(), self.comic()) {
            (Some(d), _) => d
                .sections
                .get(self.section)
                .and_then(|s| s.title.clone())
                .unwrap_or_else(|| format!("{} {}", t("reader.chapter"), self.section + 1)),
            (_, Some(c)) => format!("{} / {}", self.page + 1, c.pages),
            _ => String::new(),
        };
        let mut bar = row![
            widget::icon_button(Icon::Back).on_press(Message::Close),
            column![
                text(self.book.book.title.as_str())
                    .size(font::SM)
                    .color(color::TEXT_PRIMARY)
                    .wrapping(text::Wrapping::None),
                text(chapter)
                    .size(font::XS)
                    .color(color::TEXT_MUTED)
                    .wrapping(text::Wrapping::None),
            ]
            .spacing(2)
            .width(Length::Fill)
            .clip(true),
            text(place).size(font::SM).color(color::TEXT_MUTED),
        ]
        .spacing(gap::S3)
        .align_y(Alignment::Center)
        .padding(Padding::from([gap::S2, gap::S6]));
        if self.document().is_some() {
            bar = bar
                .push(
                    button(text("A−").size(font::SM))
                        .padding(Padding::from([gap::S1, gap::S2]))
                        .style(style::button_chip(false))
                        .on_press(Message::FontSize(self.font_size - 1.0)),
                )
                .push(
                    button(text("A+").size(font::SM))
                        .padding(Padding::from([gap::S1, gap::S2]))
                        .style(style::button_chip(false))
                        .on_press(Message::FontSize(self.font_size + 1.0)),
                )
                .push(
                    button(widget::icon(
                        Icon::Menu,
                        18.0,
                        if self.show_toc {
                            color::GOLD
                        } else {
                            color::TEXT_BODY
                        },
                    ))
                    .padding(gap::S1_5)
                    .style(style::button_icon)
                    .on_press(Message::ToggleToc),
                );
        }
        bar = bar
            .push(widget::icon_button(Icon::ChevronLeft).on_press(Message::Previous))
            .push(widget::icon_button(Icon::ChevronRight).on_press(Message::Next));

        let body: Element<'_, Message> = match &self.content {
            Load::Loading => container(widget::muted(t("reader.loading")))
                .center(Length::Fill)
                .into(),
            Load::Failed(e) => container(
                column![
                    text(t("reader.load_failed"))
                        .size(font::BASE)
                        .color(color::ERROR),
                    widget::muted(e.as_str()),
                ]
                .spacing(gap::S2)
                .align_x(Alignment::Center),
            )
            .center(Length::Fill)
            .into(),
            Load::Ready(Content::Comic(_)) => self.comic_view(),
            Load::Ready(Content::Text(document)) => self.text_view(document),
        };
        let mut page = column![
            container(bar)
                .width(Length::Fill)
                .style(style::container_card)
        ];
        if let Some(error) = &self.error {
            page = page.push(
                container(text(error.as_str()).size(font::XS).color(color::ERROR))
                    .padding(Padding::from([gap::S1, gap::S6])),
            );
        }
        container(page.push(body))
            .width(Length::Fill)
            .height(Length::Fill)
            .style(style::container_page)
            .into()
    }

    fn text_view<'a>(&'a self, document: &'a Document) -> Element<'a, Message> {
        let t = |key| tr(self.lang, key);
        let Some(section) = document.sections.get(self.section) else {
            return Space::new().into();
        };
        let size = self.font_size;
        let line = text::LineHeight::Relative(1.55);
        let blocks =
            Column::with_children(section.blocks.iter().map(|block| -> Element<'a, Message> {
                match block {
                    Block::Heading(level, s) => {
                        let scale = match level {
                            1 => 1.6,
                            2 => 1.4,
                            3 => 1.2,
                            _ => 1.08,
                        };
                        container(
                            text(s.as_str())
                                .size(size * scale)
                                .font(widget::semibold())
                                .color(color::TEXT_PRIMARY)
                                .line_height(text::LineHeight::Relative(1.3)),
                        )
                        .padding(Padding::ZERO.top(size * 0.8))
                        .into()
                    }
                    Block::Paragraph(s) => text(s.as_str())
                        .size(size)
                        .color(color::TEXT_BODY)
                        .line_height(line)
                        .into(),
                    Block::Quote(s) => container(
                        text(s.as_str())
                            .size(size * 0.95)
                            .color(color::TEXT_SECONDARY)
                            .line_height(line),
                    )
                    .padding(Padding::from([0.0, size * 1.5]))
                    .into(),
                    Block::Preformatted(s) => text(s.as_str())
                        .size(size * 0.92)
                        .color(color::TEXT_BODY)
                        .line_height(line)
                        .into(),
                    Block::Rule => container(
                        container(Space::new())
                            .width(Length::Fixed(120.0))
                            .height(Length::Fixed(1.0))
                            .style(style::container_progress_track),
                    )
                    .center_x(Length::Fill)
                    .padding(Padding::from([size, 0.0]))
                    .into(),
                    Block::Image(key) => match self.pictures.get(key) {
                        Some(p) => {
                            let w = (p.width as f32).min(TEXT_WIDTH);
                            let h = w * p.height as f32 / p.width.max(1) as f32;
                            container(
                                image(p.handle.clone())
                                    .content_fit(ContentFit::Fill)
                                    .width(Length::Fixed(w))
                                    .height(Length::Fixed(h)),
                            )
                            .center_x(Length::Fill)
                            .into()
                        }
                        None => Space::new().height(Length::Fixed(24.0)).into(),
                    },
                }
            }))
            .spacing(size * 0.75)
            .width(Length::Fill)
            .max_width(TEXT_WIDTH);

        let mut nav = row![].spacing(gap::S3);
        if self.section > 0 {
            nav = nav.push(
                widget::secondary_button(t("reader.previous_chapter"))
                    .on_press(Message::Section(self.section - 1)),
            );
        }
        nav = nav.push(Space::new().width(Length::Fill));
        if self.section + 1 < document.sections.len() {
            nav = nav.push(
                widget::primary_button(t("reader.next_chapter"))
                    .on_press(Message::Section(self.section + 1)),
            );
        }
        let column = column![
            blocks,
            container(nav.width(Length::Fill)).max_width(TEXT_WIDTH)
        ]
        .spacing(gap::S8)
        .padding(Padding::from([gap::S8, gap::S6]).bottom(gap::S12))
        .align_x(Alignment::Center);
        let reading = widget::vertical_scroll(container(column).center_x(Length::Fill))
            .id(SCROLL)
            .on_scroll(Message::Scrolled)
            .height(Length::Fill)
            .width(Length::Fill);

        if !self.show_toc {
            return reading.into();
        }
        let toc: Element<'a, Message> = if document.toc.is_empty() {
            Column::with_children(document.sections.iter().enumerate().map(|(i, s)| {
                toc_button(
                    s.title
                        .clone()
                        .unwrap_or_else(|| format!("{} {}", t("reader.chapter"), i + 1)),
                    0,
                    i == self.section,
                    Message::Section(i),
                )
            }))
            .spacing(2)
            .into()
        } else {
            Column::with_children(document.toc.iter().map(|e| {
                toc_button(
                    e.label.clone(),
                    e.depth,
                    e.section == self.section,
                    Message::GoTo(e.section, e.block),
                )
            }))
            .spacing(2)
            .into()
        };
        row![
            container(
                column![
                    widget::section_title(t("reader.toc")),
                    widget::vertical_scroll(toc).height(Length::Fill)
                ]
                .spacing(gap::S3)
            )
            .padding(gap::S4)
            .width(Length::Fixed(320.0))
            .height(Length::Fill)
            .style(style::container_surface),
            reading
        ]
        .into()
    }

    fn comic_view(&self) -> Element<'_, Message> {
        let picture: Element<'_, Message> = match self.pages.get(&self.page) {
            Some(p) => image(p.handle.clone())
                .content_fit(ContentFit::Contain)
                .width(Length::Fill)
                .height(Length::Fill)
                .into(),
            None => widget::muted(tr(self.lang, "reader.loading")).into(),
        };
        let turn = |glyph, message| {
            button(container(widget::icon(glyph, 28.0, color::TEXT_MUTED)).center_y(Length::Fill))
                .height(Length::Fill)
                .padding(gap::S3)
                .style(style::button_icon)
                .on_press(message)
        };
        row![
            turn(Icon::ChevronLeft, Message::Previous),
            container(picture).center(Length::Fill),
            turn(Icon::ChevronRight, Message::Next),
        ]
        .height(Length::Fill)
        .into()
    }
}

fn toc_button<'a>(
    label: String,
    depth: usize,
    active: bool,
    message: Message,
) -> Element<'a, Message> {
    button(text(label).size(font::SM).color(if active {
        color::GOLD
    } else {
        color::TEXT_BODY
    }))
    .padding(Padding::from([gap::S1, gap::S2]).left(gap::S2 + depth as f32 * 14.0))
    .width(Length::Fill)
    .style(style::button_row(active))
    .on_press(message)
    .into()
}

/// Where block `index` starts in a section, as a fraction of its text.
fn block_fraction(section: &lisek_core::reader::Section, index: usize) -> f32 {
    let total = section.chars().max(1) as f32;
    let before: usize = section
        .blocks
        .iter()
        .take(index)
        .map(|b| match b {
            Block::Heading(_, t)
            | Block::Paragraph(t)
            | Block::Quote(t)
            | Block::Preformatted(t) => t.chars().count(),
            Block::Image(_) => 200,
            Block::Rule => 1,
        })
        .sum();
    (before as f32 / total).clamp(0.0, 1.0)
}

/// Downloads and parses a book file.
async fn load(client: ApiClient, file: EbookFile) -> Result<Content, String> {
    let kind = file.kind();
    match kind {
        ReaderKind::Comic => client
            .comic_info(&file.id)
            .await
            .map(Content::Comic)
            .map_err(|e| e.to_string()),
        ReaderKind::Epub | ReaderKind::Convert | ReaderKind::Html | ReaderKind::Text => {
            let path = if kind == ReaderKind::Convert {
                file.converted_path()
            } else {
                file.content_path()
            };
            let bytes = client
                .file_bytes(&path, MAX_BOOK_BYTES)
                .await
                .map_err(|e| e.to_string())?;
            let parsed = off_thread(move || match kind {
                ReaderKind::Epub | ReaderKind::Convert => {
                    doc::from_epub(&bytes).map_err(|e| e.to_string())
                }
                ReaderKind::Html => Ok(doc::from_html(&String::from_utf8_lossy(&bytes))),
                _ => Ok(doc::from_text(&String::from_utf8_lossy(&bytes))),
            })
            .await
            .ok_or_else(|| "reader thread failed".to_owned())??;
            if parsed.sections.is_empty() {
                return Err("empty book".to_owned());
            }
            Ok(Content::Text(Arc::new(parsed)))
        }
        ReaderKind::Pdf | ReaderKind::Download => Err("not readable in the app".to_owned()),
    }
}

/// Runs `work` on a plain thread so the async executor is never blocked.
async fn off_thread<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> Option<T> {
    let (sender, receiver) = iced::futures::channel::oneshot::channel();
    std::thread::spawn(move || {
        let _ = sender.send(work());
    });
    receiver.await.ok()
}

/// Decodes a picture and scales it to fit `max_w` x `max_h`.
fn decode(bytes: &[u8], max_w: u32, max_h: u32) -> Option<Picture> {
    let decoded = ::image::load_from_memory(bytes).ok()?;
    let scaled = if decoded.width() > max_w || decoded.height() > max_h {
        decoded.resize(max_w, max_h, ::image::imageops::FilterType::Triangle)
    } else {
        decoded
    };
    let rgba = scaled.into_rgba8();
    let (width, height) = rgba.dimensions();
    Some(Picture {
        handle: image::Handle::from_rgba(width, height, rgba.into_raw()),
        width,
        height,
    })
}
