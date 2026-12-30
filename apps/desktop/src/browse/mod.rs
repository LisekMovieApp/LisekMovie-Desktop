//! Browsing one signed-in server (M4): home, libraries, item details with
//! seasons and episodes, collections and search.
//!
//! [`Browser`] owns its own pages and a back stack. It talks to the app only
//! through the messages the app intercepts: [`Message::SwitchServer`],
//! [`Message::Logout`] and [`Message::SessionLost`].

mod cards;
mod collection;
mod home;
mod item;
mod library;
mod live;
mod my_list;
mod nav;
mod person;
mod search;
#[cfg(test)]
mod tests;
mod together;
mod update;
mod view;
mod widgets;

pub use widgets::{avatar, fit_line};

use std::collections::HashMap;
use std::time::Duration;

use iced::Task;

use lisek_core::{
    ApiClient, ApiError, Collection, Credit, FileMarks, FileStatus, FlagsUpdate, HomeFeed,
    ItemDetails, ItemFlags, Library, LibraryLetter, LibraryPage, LibraryQuery, LibraryRow,
    LibrarySort, LiveChannel, Me, MediaItem, Person, SearchResults, SeasonCard, SeasonPage,
    WatchState,
};

use crate::i18n::{Lang, tr};
use crate::images::{Images, Loaded, Shape};
use widgets::to_top;

/// Id of the page's vertical scrollable (reset to the top on navigation).
pub const PAGE_SCROLL: &str = "browse-page";

const POSTER_W: f32 = 160.0;

const POSTER_H: f32 = 240.0;

const WIDE_W: f32 = 280.0;

const WIDE_H: f32 = 158.0;

const LIBRARY_PAGE_SIZE: u32 = 60;

/// 16:9 card of the home and library rows (web `MediaCard`, `md:w-[288px]`).
const CARD_W: f32 = 288.0;

const CARD_H: f32 = 162.0;

/// Poster of the Top 10 row (web `Top10Row`, `sm:w-[168px]`).
const TOP_W: f32 = 168.0;

const TOP_H: f32 = 252.0;

/// Outlined rank numeral beside a Top 10 poster.
const TOP_NUMERAL: f32 = 136.0;

/// Person card of the cast row (web `PersonCard`, `md:w-[140px]`).
const PERSON_W: f32 = 140.0;

const PERSON_H: f32 = 210.0;

/// Height of the top bar. It lies over the page, so pages without a hero
/// start this far down.
pub const NAV_H: f32 = 72.0;

/// Web `max-w-6xl` (1152 px, side padding included).
const PAGE_MAX: f32 = 1152.0;

/// Items the home hero rotates through, and how often (web `HeroBanner`).
const HERO_ITEMS: usize = 5;

const HERO_ROTATE: Duration = Duration::from_secs(9);

/// How far the home rows reach up into the hero's bottom fade (web `-mt-32`).
/// Entry of the subtitle list that leaves the choice to the settings.
const SUBTITLES_AUTO: &str = "auto";
const HERO_OVERLAP: f32 = 128.0;

/// Detail page: backdrop band, poster and how far the poster reaches up
/// into the band (web `md:h-[360px]`, `lg:w-[300px]`, `md:-mt-48`).
const BAND_H: f32 = 360.0;

const DETAIL_POSTER_W: f32 = 300.0;

const DETAIL_POSTER_H: f32 = 450.0;

const DETAIL_OVERLAP: f32 = 192.0;

/// Card pictures start loading when the card is this close to the visible
/// part of the page or of its row (about one screen ahead). Cards further
/// away load only when scrolled to: a home page has ~90 cards, and loading
/// all of them at once downloaded ~23 MB for the 6 on screen.
const LOAD_AHEAD: f32 = 800.0;

const SEARCH_LIMIT: u32 = 20;

const SEARCH_DELAY: Duration = Duration::from_millis(300);

/// Loading state of a piece of a page.
#[derive(Debug, Clone)]
pub enum Load<T> {
    Loading,
    Ready(T),
    Failed(String),
}

impl<T> Load<T> {
    fn ready(&self) -> Option<&T> {
        match self {
            Load::Ready(value) => Some(value),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct HomeData {
    feed: HomeFeed,
    continue_watching: Vec<WatchState>,
    continue_listening: Vec<lisek_core::Audiobook>,
    continue_reading: Vec<lisek_core::Ebook>,
}

#[derive(Debug, Clone)]
pub struct LibraryRows {
    recent: Vec<MediaItem>,
    recommended: Vec<MediaItem>,
    popular: Vec<MediaItem>,
}

#[derive(Debug, Clone)]
struct LibraryState {
    library: Library,
    query: LibraryQuery,
    page: Load<LibraryPage>,
    letters: Vec<LibraryLetter>,
    rows: Load<LibraryRows>,
}

#[derive(Debug, Clone)]
struct ItemState {
    id: String,
    item: Load<MediaItem>,
    details: Option<ItemDetails>,
    people: Vec<Credit>,
    collection: Option<Collection>,
    seasons: Vec<SeasonCard>,
    season: Option<(i32, Load<SeasonPage>)>,
    /// Watched/favourite; `None` until loaded (buttons hidden).
    flags: Option<ItemFlags>,
    /// Whether the file is missing or was replaced; `None`: not known, which
    /// never stops playing.
    file: Option<FileStatus>,
    /// Audio track picked before playing (ffprobe index); `None`: default.
    audio_pick: Option<i32>,
    /// Subtitle picked before playing (track id, empty for none); `None`:
    /// the player's own choice.
    subtitle_pick: Option<String>,
}

/// An entry of the library grid's sort list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SortChoice {
    sort: LibrarySort,
    label: String,
}

impl std::fmt::Display for SortChoice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

/// An entry of a track picker on the detail page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    id: String,
    label: String,
}

impl std::fmt::Display for Choice {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.label)
    }
}

#[derive(Debug, Clone)]
struct SearchState {
    query: String,
    /// Bumped on every keystroke; only the latest search is shown.
    seq: u64,
    results: Option<Load<SearchResults>>,
}

#[derive(Debug, Clone)]
enum Page {
    Home(Load<HomeData>),
    Library(Box<LibraryState>),
    Item(Box<ItemState>),
    Collection(String, Load<Collection>),
    Search(SearchState),
    MyList(Load<Vec<WatchState>>),
    Live(Box<live::LiveState>),
    Person(String, Load<Person>),
    Music(Box<crate::music::MusicPage>),
    Books(Box<crate::books::BooksPage>),
}

/// Messages of the browsing screens.
#[derive(Debug, Clone)]
pub enum Message {
    // To the app.
    SwitchServer,
    Logout,
    SessionLost,
    About,
    /// The server's web panel for administrators, in the browser.
    AdminPanel,
    Play(crate::watch::PlayRequest),
    /// Watch a channel; the list is zapped through.
    PlayLive(Vec<LiveChannel>, usize),
    /// Download a film or episode for offline viewing.
    Download(crate::downloads::Request),
    /// Download several episodes (the rest of a season).
    DownloadAll(Vec<crate::downloads::Request>),
    OpenDownloads,
    /// A row of cards moved: its key, offset, furthest offset and width.
    RowScrolled(String, f32, f32, f32),
    /// The `<` (-1) or `>` (1) arrow of a row of cards was pressed.
    RowPage(String, f32),
    // Navigation.
    Home,
    Back,
    OpenLibrary(String),
    OpenItem(String),
    OpenCollection(String),
    OpenSearch,
    OpenMyList,
    OpenLive,
    Live(live::Message),
    Together(together::Message),
    /// The server can keep rooms for watching together.
    CanShare(bool),
    OpenPerson(String),
    Retry,
    /// Load a page again that failed for a passing reason.
    AutoRetry,
    // Item flags.
    ToggleWatched,
    ToggleFavorite,
    SeasonWatched(i32),
    FlagsSaved(String, Box<Result<(), ApiError>>),
    SeasonSaved(String, i32, Box<Result<(), ApiError>>),
    MyListLoaded(Box<Result<Vec<WatchState>, ApiError>>),
    PersonLoaded(String, Box<Result<Person, ApiError>>),
    // Music pages (the player itself is the app's).
    Music(crate::music::Message),
    // Book pages (the audiobook player and reader are the app's).
    Books(crate::books::Message),
    /// A book from a home row: (library id, book id).
    OpenAudiobook(String, String),
    OpenEbook(String, String),
    // Results.
    HomeLoaded(Box<Result<HomeData, ApiError>>),
    LibrariesLoaded(Box<Result<Vec<Library>, ApiError>>),
    LibraryPageLoaded(String, LibraryQuery, Box<Result<LibraryPage, ApiError>>),
    LettersLoaded(String, Vec<LibraryLetter>),
    RowsLoaded(String, Box<Result<LibraryRows, ApiError>>),
    ItemLoaded(String, Box<Result<MediaItem, ApiError>>),
    DetailsLoaded(String, Box<ItemExtras>),
    SeasonLoaded(String, i32, Box<Result<SeasonPage, ApiError>>),
    CollectionLoaded(String, Box<Result<Collection, ApiError>>),
    SearchLoaded(u64, Box<Result<SearchResults, ApiError>>),
    Image(Loaded),
    /// A card without its picture came within [`LOAD_AHEAD`] of the screen.
    ImageWanted(String, Shape),
    // Library controls.
    Sort(LibrarySort),
    /// Picked in the grid's sort list.
    SortPicked(SortChoice),
    /// Grid density: `true` for the compact view.
    Density(bool),
    Letter(Option<String>),
    PageTo(u32),
    // Item controls.
    SelectSeason(i32),
    // Search.
    SearchInput(String),
    SearchFire(u64),
    // Top bar and hero.
    /// The page scrolled to this offset (the bar turns solid past 24 px).
    Scrolled(f32),
    ToggleMenu,
    CloseMenu,
    /// An account menu entry: closes the menu, then sends the message.
    MenuPick(Box<Message>),
    HeroShow(usize),
    HeroTick,
    HeroPause,
    // Detail page track pickers.
    PickAudio(Choice),
    PickSubtitle(Choice),
    /// The file marks of the library ("Niedostępne", "Zreuploadowano");
    /// `None` when they could not be loaded.
    MarksLoaded(Option<FileMarks>),
}

/// Everything a detail page loads besides the item itself. Each part is
/// optional: a failure leaves a section out instead of failing the page.
#[derive(Debug, Clone, Default)]
pub struct ItemExtras {
    details: Option<ItemDetails>,
    people: Vec<Credit>,
    collection: Option<Collection>,
    seasons: Vec<SeasonCard>,
    flags: Option<ItemFlags>,
    file: Option<FileStatus>,
}

/// Browsing state of one signed-in server.
#[derive(Debug)]
pub struct Browser {
    pub server_id: String,
    pub server_name: String,
    pub me: Option<Me>,
    pub notice: Option<String>,
    lang: Lang,
    client: ApiClient,
    libraries: Vec<Library>,
    /// The server has channels: the top bar shows the tab.
    has_live: bool,
    /// The server keeps rooms for watching together.
    can_share: bool,
    dialog: Option<together::Dialog>,
    images: Images,
    page: Page,
    history: Vec<Page>,
    /// Window size in logical pixels (sizes the hero).
    pub width: f32,
    pub height: f32,
    /// The page is scrolled: the top bar is solid instead of a fade.
    scrolled: bool,
    /// The account menu is open.
    menu_open: bool,
    /// Hero slide shown, and whether the user paused the rotation.
    hero_index: usize,
    hero_paused: bool,
    /// Compact library grid (smaller posters).
    compact: bool,
    /// Items with a download: `true` when complete (set by the app).
    pub downloaded: HashMap<String, bool>,
    /// Where each row of cards is scrolled to (by row key), for its arrows.
    rows: HashMap<String, RowScroll>,
    /// A page failed for a reason that may pass (network, restarting
    /// server): it is loaded again on its own after [`AUTO_RETRY`].
    auto_retry: bool,
    /// File marks of the cards, and when they were asked for.
    marks: FileMarks,
    marks_asked: std::time::Instant,
}

/// Scroll position of a row of cards (see `widgets::carousel`).
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct RowScroll {
    pub x: f32,
    pub max: f32,
    pub width: f32,
}

/// Wait before loading a failed page again by itself.
const AUTO_RETRY: std::time::Duration = std::time::Duration::from_secs(10);

/// How long the file marks are used before they are asked for again.
const MARKS_AGE: std::time::Duration = std::time::Duration::from_secs(5 * 60);

impl Browser {
    /// Fetches images for something outside the pages (the music bar).
    pub fn request_images(&mut self, paths: Vec<(String, Shape)>) -> Task<Message> {
        self.images(paths)
    }

    /// Changes the interface language of every page.
    pub fn set_lang(&mut self, lang: Lang) {
        self.lang = lang;
        for page in std::iter::once(&mut self.page).chain(self.history.iter_mut()) {
            match page {
                Page::Music(music) => music.set_lang(lang),
                Page::Books(books) => books.set_lang(lang),
                _ => {}
            }
        }
    }

    /// The image cache of this server.
    pub fn image_cache(&self) -> &Images {
        &self.images
    }

    /// The signed-in API client of this server.
    pub fn client(&self) -> ApiClient {
        self.client.clone()
    }

    /// Opens the home page of a server and starts loading it.
    pub fn open(
        lang: Lang,
        server_id: String,
        server_name: String,
        client: ApiClient,
        images: Images,
    ) -> (Self, Task<Message>) {
        let browser = Self {
            server_id,
            server_name,
            me: None,
            notice: None,
            lang,
            client,
            libraries: Vec::new(),
            has_live: false,
            can_share: false,
            dialog: None,
            images,
            page: Page::Home(Load::Loading),
            history: Vec::new(),
            auto_retry: false,
            width: 1280.0,
            height: 800.0,
            scrolled: false,
            menu_open: false,
            hero_index: 0,
            hero_paused: false,
            compact: false,
            downloaded: HashMap::new(),
            rows: HashMap::new(),
            marks: FileMarks::default(),
            marks_asked: std::time::Instant::now(),
        };
        let libraries = {
            let client = browser.client.clone();
            Task::perform(async move { client.libraries().await }, |r| {
                Message::LibrariesLoaded(Box::new(r))
            })
        };
        let task = Task::batch([
            libraries,
            browser.load_home(),
            browser.load_marks(),
            browser.load_live(),
            browser.load_can_share(),
        ]);
        (browser, task)
    }

    fn t(&self, key: &'static str) -> &'static str {
        tr(self.lang, key)
    }

    // ---- loading -----------------------------------------------------------

    fn load_home(&self) -> Task<Message> {
        let client = self.client.clone();
        Task::perform(
            async move {
                // Four independent requests: wait for the slowest, not the sum.
                let (feed, listening, reading, watching) = iced::futures::join!(
                    client.home(),
                    client.audiobooks_continue(),
                    client.ebooks_continue(),
                    client.watch_list(),
                );
                let feed = feed?;
                // Books rows: empty on servers without book libraries.
                let continue_listening = listening.unwrap_or_else(|error| {
                    tracing::debug!(?error, "continue-listening list not loaded");
                    Vec::new()
                });
                let continue_reading = reading.unwrap_or_else(|error| {
                    tracing::debug!(?error, "continue-reading list not loaded");
                    Vec::new()
                });
                // The web app builds "Continue watching" from the per-item list.
                let continue_watching = match watching {
                    Ok(list) => list
                        .into_iter()
                        .filter(WatchState::in_progress)
                        .take(20)
                        .collect(),
                    Err(error) => {
                        tracing::debug!(?error, "continue-watching list not loaded");
                        Vec::new()
                    }
                };
                Ok(HomeData {
                    feed,
                    continue_watching,
                    continue_listening,
                    continue_reading,
                })
            },
            |r| Message::HomeLoaded(Box::new(r)),
        )
    }

    fn load_marks(&self) -> Task<Message> {
        let client = self.client.clone();
        Task::perform(async move { client.file_flags().await }, |result| {
            Message::MarksLoaded(match result {
                Ok(flags) => Some(flags.map(FileMarks::from).unwrap_or_default()),
                Err(error) => {
                    tracing::debug!(?error, "file marks not loaded");
                    None
                }
            })
        })
    }

    /// Loads the file marks again once they are [`MARKS_AGE`] old.
    fn refresh_marks(&mut self) -> Task<Message> {
        if self.marks_asked.elapsed() < MARKS_AGE {
            return Task::none();
        }
        self.marks_asked = std::time::Instant::now();
        self.load_marks()
    }

    fn load_library_page(&self, id: &str, query: LibraryQuery) -> Task<Message> {
        let client = self.client.clone();
        let id = id.to_owned();
        Task::perform(
            {
                let (id, query) = (id.clone(), query.clone());
                async move { client.library_items(&id, &query).await }
            },
            move |r| Message::LibraryPageLoaded(id.clone(), query.clone(), Box::new(r)),
        )
    }

    fn load_library(&self, library: &Library, query: LibraryQuery) -> Task<Message> {
        let id = library.id.clone();
        let letters = {
            let client = self.client.clone();
            let (id, sort) = (id.clone(), query.sort);
            Task::perform(
                {
                    let id = id.clone();
                    async move { client.library_letters(&id, sort).await }
                },
                move |r| Message::LettersLoaded(id.clone(), r.unwrap_or_default()),
            )
        };
        let rows = {
            let client = self.client.clone();
            let id = id.clone();
            Task::perform(
                {
                    let id = id.clone();
                    async move {
                        let (recent, recommended, popular) = iced::futures::join!(
                            client.library_row(&id, LibraryRow::Recent),
                            client.library_row(&id, LibraryRow::Recommended),
                            client.library_row(&id, LibraryRow::Popular),
                        );
                        Ok(LibraryRows {
                            recent: recent?,
                            recommended: recommended.unwrap_or_default(),
                            popular: popular.unwrap_or_default(),
                        })
                    }
                },
                move |r| Message::RowsLoaded(id.clone(), Box::new(r)),
            )
        };
        Task::batch([self.load_library_page(&id, query), letters, rows])
    }

    fn load_item(&self, id: &str) -> Task<Message> {
        let item = {
            let client = self.client.clone();
            let id = id.to_owned();
            Task::perform(
                {
                    let id = id.clone();
                    async move { client.media_item(&id).await }
                },
                move |r| Message::ItemLoaded(id.clone(), Box::new(r)),
            )
        };
        let extras = {
            let client = self.client.clone();
            let id = id.to_owned();
            Task::perform(
                {
                    let id = id.clone();
                    async move {
                        let (details, people, flags, file) = iced::futures::join!(
                            client.item_details(&id),
                            client.item_people(&id),
                            client.item_state(&id),
                            client.file_status(&id),
                        );
                        if let Err(error) = &flags {
                            tracing::debug!(?error, "item flags not loaded");
                        }
                        ItemExtras {
                            details: details.ok(),
                            people: people.unwrap_or_default(),
                            collection: None,
                            seasons: Vec::new(),
                            flags: flags.ok(),
                            file: file.ok().flatten(),
                        }
                    }
                },
                move |extras| Message::DetailsLoaded(id.clone(), Box::new(extras)),
            )
        };
        Task::batch([item, extras])
    }

    /// Series and films need one more request each, known once the item is.
    fn load_item_kind(&self, item: &MediaItem) -> Task<Message> {
        let client = self.client.clone();
        let id = item.id.clone();
        let series = item.is_series();
        Task::perform(
            {
                let id = id.clone();
                async move {
                    if series {
                        ItemExtras {
                            seasons: client.season_cards(&id).await.unwrap_or_default(),
                            ..Default::default()
                        }
                    } else {
                        ItemExtras {
                            collection: client.item_collection(&id).await.ok().flatten(),
                            ..Default::default()
                        }
                    }
                }
            },
            move |extras| Message::DetailsLoaded(id.clone(), Box::new(extras)),
        )
    }

    fn load_season(&self, series_id: &str, season: i32) -> Task<Message> {
        let client = self.client.clone();
        let id = series_id.to_owned();
        Task::perform(
            {
                let id = id.clone();
                async move { client.season(&id, season).await }
            },
            move |r| Message::SeasonLoaded(id.clone(), season, Box::new(r)),
        )
    }

    fn load_collection(&self, id: &str) -> Task<Message> {
        let client = self.client.clone();
        let id = id.to_owned();
        Task::perform(
            {
                let id = id.clone();
                async move { client.collection(&id).await }
            },
            move |r| Message::CollectionLoaded(id.clone(), Box::new(r)),
        )
    }

    fn images(&mut self, paths: Vec<(String, Shape)>) -> Task<Message> {
        self.images.request(
            &self.client,
            paths.iter().map(|(p, shape)| (p.as_str(), *shape)),
            Message::Image,
        )
    }

    // ---- navigation --------------------------------------------------------

    fn go(&mut self, page: Page) -> Task<Message> {
        let previous = std::mem::replace(&mut self.page, page);
        self.history.push(previous);
        if self.history.len() > 30 {
            self.history.remove(0);
        }
        self.notice = None;
        self.menu_open = false;
        self.scrolled = false;
        Task::batch([to_top(), self.refresh_marks()])
    }

    fn open_item(&mut self, id: String) -> Task<Message> {
        let task = self.load_item(&id);
        let page = Page::Item(Box::new(ItemState {
            id,
            item: Load::Loading,
            details: None,
            people: Vec::new(),
            collection: None,
            seasons: Vec::new(),
            season: None,
            flags: None,
            file: None,
            audio_pick: None,
            subtitle_pick: None,
        }));
        Task::batch([self.go(page), task])
    }

    fn open_library(&mut self, id: String) -> Task<Message> {
        let Some(library) = self.libraries.iter().find(|l| l.id == id).cloned() else {
            return Task::none();
        };
        if let Some(kind) = crate::books::Kind::of(&library.library_type) {
            let (page, task) =
                crate::books::BooksPage::open(self.lang, self.client.clone(), library, kind);
            let task = task.map(Message::Books);
            if matches!(
                self.page,
                Page::Library(_) | Page::Music(_) | Page::Books(_)
            ) {
                self.page = Page::Books(Box::new(page));
                return Task::batch([to_top(), task]);
            }
            return Task::batch([self.go(Page::Books(Box::new(page))), task]);
        }
        if library.library_type == "music" {
            let (page, task) =
                crate::music::MusicPage::open(self.lang, self.client.clone(), library);
            let task = task.map(Message::Music);
            if matches!(
                self.page,
                Page::Library(_) | Page::Music(_) | Page::Books(_)
            ) {
                self.page = Page::Music(Box::new(page));
                return Task::batch([to_top(), task]);
            }
            return Task::batch([self.go(Page::Music(Box::new(page))), task]);
        }
        let query = LibraryQuery {
            page: 1,
            page_size: LIBRARY_PAGE_SIZE,
            ..Default::default()
        };
        let task = self.load_library(&library, query.clone());
        let page = Page::Library(Box::new(LibraryState {
            library,
            query,
            page: Load::Loading,
            letters: Vec::new(),
            rows: Load::Loading,
        }));
        // Library tabs replace each other instead of stacking up.
        if matches!(
            self.page,
            Page::Library(_) | Page::Music(_) | Page::Books(_)
        ) {
            self.page = page;
            return Task::batch([to_top(), task]);
        }
        Task::batch([self.go(page), task])
    }

    /// Reloads the current page (after an error).
    fn reload(&mut self) -> Task<Message> {
        match &mut self.page {
            Page::Home(load) => {
                *load = Load::Loading;
                self.load_home()
            }
            Page::Library(state) => {
                state.page = Load::Loading;
                let (library, query) = (state.library.clone(), state.query.clone());
                self.load_library(&library, query)
            }
            Page::Item(state) => {
                state.item = Load::Loading;
                let id = state.id.clone();
                self.load_item(&id)
            }
            Page::Collection(id, load) => {
                *load = Load::Loading;
                let id = id.clone();
                self.load_collection(&id)
            }
            Page::Search(state) => {
                state.seq += 1;
                Task::done(Message::SearchFire(state.seq))
            }
            Page::MyList(load) => {
                *load = Load::Loading;
                self.load_my_list()
            }
            Page::Live(_) => self.reload_live(),
            Page::Person(id, load) => {
                *load = Load::Loading;
                let id = id.clone();
                self.load_person(&id)
            }
            Page::Music(page) => page.reload().map(Message::Music),
            Page::Books(page) => page.reload().map(Message::Books),
        }
    }

    fn load_my_list(&self) -> Task<Message> {
        let client = self.client.clone();
        Task::perform(
            async move {
                let list = client.watch_list().await?;
                Ok(list.into_iter().filter(|e| e.favorite).collect())
            },
            |r| Message::MyListLoaded(Box::new(r)),
        )
    }

    fn load_person(&self, id: &str) -> Task<Message> {
        let client = self.client.clone();
        let id = id.to_owned();
        Task::perform(
            {
                let id = id.clone();
                async move { client.person(&id).await }
            },
            move |r| Message::PersonLoaded(id.clone(), Box::new(r)),
        )
    }

    /// Changes a flag of the open item at once and saves it; a failed save
    /// puts the old value back.
    fn toggle_flag(&mut self, watched: bool) -> Task<Message> {
        let Page::Item(state) = &mut self.page else {
            return Task::none();
        };
        let Some(flags) = state.flags.as_mut() else {
            return Task::none();
        };
        let update = if watched {
            flags.watched = !flags.watched;
            FlagsUpdate::watched(flags.watched)
        } else {
            flags.favorite = !flags.favorite;
            FlagsUpdate::favorite(flags.favorite)
        };
        let client = self.client.clone();
        let id = state.id.clone();
        Task::perform(
            {
                let id = id.clone();
                async move { client.set_item_state(&id, update).await }
            },
            move |r| Message::FlagsSaved(id.clone(), Box::new(r)),
        )
    }

    /// Whether Escape should go back (anything but the home page).
    pub fn can_go_back(&self) -> bool {
        self.dialog.is_some()
            || self.menu_open
            || !matches!(self.page, Page::Home(_))
            || !self.history.is_empty()
    }
}

/// Id of the search field.
const SEARCH_INPUT: &str = "browse-search";
