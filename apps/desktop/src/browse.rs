//! Browsing one signed-in server (M4): home, libraries, item details with
//! seasons and episodes, collections and search.
//!
//! [`Browser`] owns its own pages and a back stack. It talks to the app only
//! through the messages the app intercepts: [`Message::SwitchServer`],
//! [`Message::Logout`] and [`Message::SessionLost`].

use std::collections::HashMap;
use std::time::Duration;

use iced::widget::{
    Column, Row, Space, button, column, container, image, operation, row, scrollable, sensor,
    stack, text, text_input, tooltip,
};
use iced::{Alignment, ContentFit, Element, Length, Padding, Task};

use lisek_core::{
    ApiClient, ApiError, Chapter, Collection, Credit, Episode, ErrorKind, FlagsUpdate, HomeFeed,
    ItemDetails, ItemFlags, Library, LibraryLetter, LibraryPage, LibraryQuery, LibraryRow,
    LibrarySort, Me, MediaItem, Person, SearchResults, SeasonCard, SeasonPage, WatchState,
};
use lisek_ui::theme::tokens::{color, space as gap, text as font};
use lisek_ui::{Icon, brand, style, widget};

use crate::i18n::{Lang, tr};
use crate::images::{BACKDROP_ASPECT, Images, Loaded, Shape};

/// Id of the page's vertical scrollable (reset to the top on navigation).
pub const PAGE_SCROLL: &str = "browse-page";

const POSTER_W: f32 = 160.0;
const POSTER_H: f32 = 240.0;
const WIDE_W: f32 = 280.0;
const WIDE_H: f32 = 158.0;
const LIBRARY_PAGE_SIZE: u32 = 60;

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
    Play(crate::watch::PlayRequest),
    /// Download a film or episode for offline viewing.
    Download(crate::downloads::Request),
    /// Download several episodes (the rest of a season).
    DownloadAll(Vec<crate::downloads::Request>),
    OpenDownloads,
    // Navigation.
    Home,
    Back,
    OpenLibrary(String),
    OpenItem(String),
    OpenCollection(String),
    OpenSearch,
    OpenMyList,
    OpenPerson(String),
    Retry,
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
    Letter(Option<String>),
    PageTo(u32),
    // Item controls.
    SelectSeason(i32),
    // Search.
    SearchInput(String),
    SearchFire(u64),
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
    images: Images,
    page: Page,
    history: Vec<Page>,
    /// Window width in logical pixels (sizes the hero).
    pub width: f32,
    /// Items with a download: `true` when complete (set by the app).
    pub downloaded: HashMap<String, bool>,
}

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
            images,
            page: Page::Home(Load::Loading),
            history: Vec::new(),
            width: 1280.0,
            downloaded: HashMap::new(),
        };
        let libraries = {
            let client = browser.client.clone();
            Task::perform(async move { client.libraries().await }, |r| {
                Message::LibrariesLoaded(Box::new(r))
            })
        };
        let task = Task::batch([libraries, browser.load_home()]);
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
                let feed = client.home().await?;
                // Books rows: empty on servers without book libraries.
                let continue_listening =
                    client.audiobooks_continue().await.unwrap_or_else(|error| {
                        tracing::debug!(?error, "continue-listening list not loaded");
                        Vec::new()
                    });
                let continue_reading = client.ebooks_continue().await.unwrap_or_else(|error| {
                    tracing::debug!(?error, "continue-reading list not loaded");
                    Vec::new()
                });
                // The web app builds "Continue watching" from the per-item list.
                let continue_watching = match client.watch_list().await {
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
                        Ok(LibraryRows {
                            recent: client.library_row(&id, LibraryRow::Recent).await?,
                            recommended: client
                                .library_row(&id, LibraryRow::Recommended)
                                .await
                                .unwrap_or_default(),
                            popular: client
                                .library_row(&id, LibraryRow::Popular)
                                .await
                                .unwrap_or_default(),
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
                        let (details, people) =
                            futures_join(client.item_details(&id), client.item_people(&id)).await;
                        let flags = client.item_state(&id).await;
                        if let Err(error) = &flags {
                            tracing::debug!(?error, "item flags not loaded");
                        }
                        ItemExtras {
                            details: details.ok(),
                            people: people.unwrap_or_default(),
                            collection: None,
                            seasons: Vec::new(),
                            flags: flags.ok(),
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
        to_top()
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

    // ---- update ------------------------------------------------------------

    /// Handles a message. `SwitchServer`, `Logout` and `SessionLost` are
    /// handled by the app before they reach this.
    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::SwitchServer
            | Message::Logout
            | Message::SessionLost
            | Message::About
            | Message::Play(_)
            | Message::Download(_)
            | Message::DownloadAll(_)
            | Message::OpenDownloads => Task::none(),
            Message::Home => {
                if matches!(self.page, Page::Home(_)) {
                    return to_top();
                }
                self.history.clear();
                self.page = Page::Home(Load::Loading);
                Task::batch([to_top(), self.load_home()])
            }
            Message::Back if matches!(&self.page, Page::Books(p) if p.has_detail() && !p.leaves_on_back()) => {
                Task::done(Message::Books(crate::books::Message::CloseDetail))
            }
            Message::Back => match self.history.pop() {
                Some(page) => {
                    self.page = page;
                    to_top()
                }
                None => Task::done(Message::Home),
            },
            Message::OpenLibrary(id) => self.open_library(id),
            Message::OpenItem(id) => self.open_item(id),
            Message::OpenCollection(id) => {
                let task = self.load_collection(&id);
                Task::batch([self.go(Page::Collection(id, Load::Loading)), task])
            }
            Message::OpenMyList => {
                if matches!(self.page, Page::MyList(_)) {
                    return to_top();
                }
                let task = self.load_my_list();
                Task::batch([self.go(Page::MyList(Load::Loading)), task])
            }
            Message::OpenPerson(id) => {
                if id.is_empty() {
                    return Task::none();
                }
                let task = self.load_person(&id);
                Task::batch([self.go(Page::Person(id, Load::Loading)), task])
            }
            Message::ToggleWatched => self.toggle_flag(true),
            Message::ToggleFavorite => self.toggle_flag(false),
            Message::FlagsSaved(id, result) => match *result {
                Ok(()) => Task::none(),
                Err(e) => {
                    // Reload the real state of the item.
                    if let Page::Item(state) = &mut self.page
                        && state.id == id
                    {
                        state.flags = None;
                        let client = self.client.clone();
                        let reload = Task::perform(
                            {
                                let id = id.clone();
                                async move {
                                    ItemExtras {
                                        flags: client.item_state(&id).await.ok(),
                                        ..Default::default()
                                    }
                                }
                            },
                            move |extras| Message::DetailsLoaded(id.clone(), Box::new(extras)),
                        );
                        self.notice = Some(error_text(self.lang, &e));
                        return Task::batch([reload, self.failed(e)]);
                    }
                    self.failed(e)
                }
            },
            Message::SeasonWatched(season) => {
                let Page::Item(state) = &self.page else {
                    return Task::none();
                };
                let client = self.client.clone();
                let id = state.id.clone();
                Task::perform(
                    {
                        let id = id.clone();
                        async move {
                            client
                                .set_season_state(&id, season, FlagsUpdate::watched(true))
                                .await
                        }
                    },
                    move |r| Message::SeasonSaved(id.clone(), season, Box::new(r)),
                )
            }
            Message::SeasonSaved(id, season, result) => match *result {
                Ok(()) => {
                    let Page::Item(state) = &mut self.page else {
                        return Task::none();
                    };
                    if state.id != id || state.season.as_ref().map(|s| s.0) != Some(season) {
                        return Task::none();
                    }
                    self.load_season(&id, season)
                }
                Err(e) => {
                    self.notice = Some(error_text(self.lang, &e));
                    self.failed(e)
                }
            },
            Message::MyListLoaded(result) => {
                let Page::MyList(load) = &mut self.page else {
                    return Task::none();
                };
                match *result {
                    Ok(list) => {
                        let paths = list
                            .iter()
                            .map(|e| (format!("/api/media/{}/poster", e.id), Shape::Poster))
                            .collect();
                        *load = Load::Ready(list);
                        self.images(paths)
                    }
                    Err(e) => {
                        *load = Load::Failed(error_text(self.lang, &e));
                        self.failed(e)
                    }
                }
            }
            Message::PersonLoaded(id, result) => {
                let Page::Person(current, load) = &mut self.page else {
                    return Task::none();
                };
                if *current != id {
                    return Task::none();
                }
                match *result {
                    Ok(person) => {
                        let mut paths: Vec<(String, Shape)> = person
                            .filmography
                            .iter()
                            .map(|f| (f.item.poster_url.clone(), Shape::Poster))
                            .collect();
                        paths.push((person_image(&person.id), Shape::Poster));
                        *load = Load::Ready(person);
                        self.images(paths)
                    }
                    Err(e) => {
                        *load = Load::Failed(error_text(self.lang, &e));
                        self.failed(e)
                    }
                }
            }
            Message::Music(message) => {
                let Page::Music(page) = &mut self.page else {
                    return Task::none();
                };
                let (task, images) = page.update(message);
                let images = self.images(images);
                Task::batch([task.map(Message::Music), images])
            }
            Message::Books(message) => {
                let Page::Books(page) = &mut self.page else {
                    return Task::none();
                };
                if matches!(message, crate::books::Message::CloseDetail) && page.leaves_on_back() {
                    return self.update(Message::Back);
                }
                let (task, images) = page.update(message);
                let images = self.images(images);
                Task::batch([task.map(Message::Books), images])
            }
            Message::OpenAudiobook(library, id) | Message::OpenEbook(library, id) => {
                let Some(library) = self.libraries.iter().find(|l| l.id == library).cloned() else {
                    return Task::none();
                };
                let Some(kind) = crate::books::Kind::of(&library.library_type) else {
                    return Task::none();
                };
                let (page, task) = crate::books::BooksPage::open_book(
                    self.lang,
                    self.client.clone(),
                    library,
                    kind,
                    id,
                );
                Task::batch([
                    self.go(Page::Books(Box::new(page))),
                    task.map(Message::Books),
                ])
            }
            Message::OpenSearch => {
                if matches!(self.page, Page::Search(_)) {
                    return operation::focus(SEARCH_INPUT);
                }
                let page = Page::Search(SearchState {
                    query: String::new(),
                    seq: 0,
                    results: None,
                });
                Task::batch([self.go(page), operation::focus(SEARCH_INPUT)])
            }
            Message::Retry => self.reload(),
            Message::LibrariesLoaded(result) => match *result {
                Ok(libraries) => {
                    self.libraries = libraries;
                    Task::none()
                }
                Err(e) => self.failed(e),
            },
            Message::HomeLoaded(result) => {
                let Page::Home(load) = &mut self.page else {
                    return Task::none();
                };
                match *result {
                    Ok(data) => {
                        let mut paths: Vec<(String, Shape)> = Vec::new();
                        if let Some(hero) = &data.feed.hero {
                            paths.push((hero.backdrop_url.clone(), Shape::Backdrop));
                            paths.push((hero.logo_url.clone(), Shape::Logo));
                        }
                        // Row posters and "Continue watching" stills load as
                        // their cards come near the screen (`picture`).
                        paths.extend(
                            data.continue_listening
                                .iter()
                                .filter_map(lisek_core::Audiobook::cover_url)
                                .map(|c| (c, Shape::Square)),
                        );
                        paths.extend(
                            data.continue_reading
                                .iter()
                                .filter_map(lisek_core::Ebook::cover_url)
                                .map(|c| (c, Shape::Poster)),
                        );
                        *load = Load::Ready(data);
                        self.images(paths)
                    }
                    Err(e) => {
                        *load = Load::Failed(error_text(self.lang, &e));
                        self.failed(e)
                    }
                }
            }
            Message::LibraryPageLoaded(id, query, result) => {
                let Page::Library(state) = &mut self.page else {
                    return Task::none();
                };
                if state.library.id != id || state.query != query {
                    return Task::none();
                }
                match *result {
                    Ok(page) => {
                        // Posters load as their cards come near the screen.
                        state.page = Load::Ready(page);
                        Task::none()
                    }
                    Err(e) => {
                        state.page = Load::Failed(error_text(self.lang, &e));
                        self.failed(e)
                    }
                }
            }
            Message::LettersLoaded(id, letters) => {
                if let Page::Library(state) = &mut self.page
                    && state.library.id == id
                {
                    state.letters = letters;
                }
                Task::none()
            }
            Message::RowsLoaded(id, result) => {
                let Page::Library(state) = &mut self.page else {
                    return Task::none();
                };
                if state.library.id != id {
                    return Task::none();
                }
                match *result {
                    Ok(rows) => {
                        // Posters load as their cards come near the screen.
                        state.rows = Load::Ready(rows);
                        Task::none()
                    }
                    Err(e) => {
                        state.rows = Load::Failed(error_text(self.lang, &e));
                        Task::none()
                    }
                }
            }
            Message::ItemLoaded(id, result) => {
                let Page::Item(state) = &mut self.page else {
                    return Task::none();
                };
                if state.id != id {
                    return Task::none();
                }
                match *result {
                    Ok(item) => {
                        let kind = self.load_item_kind(&item);
                        let paths = vec![
                            (item.backdrop_url.clone(), Shape::Backdrop),
                            (item.logo_url.clone(), Shape::Logo),
                        ];
                        if let Page::Item(state) = &mut self.page {
                            state.item = Load::Ready(item);
                        }
                        Task::batch([kind, self.images(paths)])
                    }
                    Err(e) => {
                        state.item = Load::Failed(error_text(self.lang, &e));
                        self.failed(e)
                    }
                }
            }
            Message::DetailsLoaded(id, extras) => {
                let Page::Item(state) = &mut self.page else {
                    return Task::none();
                };
                if state.id != id {
                    return Task::none();
                }
                let extras = *extras;
                let mut paths: Vec<(String, Shape)> = Vec::new();
                if let Some(details) = &extras.details {
                    paths.extend(
                        details
                            .chapters
                            .iter()
                            .map(|c| (c.image_url.clone(), Shape::Wide)),
                    );
                    state.details = extras.details;
                }
                if !extras.people.is_empty() {
                    state.people = extras.people;
                }
                if extras.flags.is_some() {
                    state.flags = extras.flags;
                }
                let mut task = Task::none();
                if let Some(collection) = extras.collection {
                    paths.extend(
                        collection
                            .items
                            .iter()
                            .map(|i| (i.poster_url.clone(), Shape::Poster)),
                    );
                    state.collection = Some(collection);
                }
                if !extras.seasons.is_empty() {
                    paths.extend(
                        extras
                            .seasons
                            .iter()
                            .map(|s| (s.poster_url.clone(), Shape::Poster)),
                    );
                    let first = extras
                        .seasons
                        .iter()
                        .find(|s| s.season > 0)
                        .or(extras.seasons.first())
                        .map(|s| s.season);
                    state.seasons = extras.seasons;
                    if let Some(season) = first {
                        state.season = Some((season, Load::Loading));
                        task = self.load_season(&id, season);
                    }
                }
                Task::batch([task, self.images(paths)])
            }
            Message::SelectSeason(season) => {
                let Page::Item(state) = &mut self.page else {
                    return Task::none();
                };
                state.season = Some((season, Load::Loading));
                let id = state.id.clone();
                self.load_season(&id, season)
            }
            Message::SeasonLoaded(id, season, result) => {
                let Page::Item(state) = &mut self.page else {
                    return Task::none();
                };
                if state.id != id || state.season.as_ref().map(|s| s.0) != Some(season) {
                    return Task::none();
                }
                match *result {
                    Ok(page) => {
                        let paths = page
                            .episodes
                            .iter()
                            .map(|e| (e.thumb_url.clone(), Shape::Wide))
                            .collect();
                        state.season = Some((season, Load::Ready(page)));
                        self.images(paths)
                    }
                    Err(e) => {
                        state.season = Some((season, Load::Failed(error_text(self.lang, &e))));
                        self.failed(e)
                    }
                }
            }
            Message::CollectionLoaded(id, result) => {
                let Page::Collection(current, load) = &mut self.page else {
                    return Task::none();
                };
                if *current != id {
                    return Task::none();
                }
                match *result {
                    Ok(collection) => {
                        let paths = collection
                            .items
                            .iter()
                            .map(|i| (i.poster_url.clone(), Shape::Poster))
                            .collect();
                        *load = Load::Ready(collection);
                        self.images(paths)
                    }
                    Err(e) => {
                        *load = Load::Failed(error_text(self.lang, &e));
                        self.failed(e)
                    }
                }
            }
            Message::Image(loaded) => {
                self.images.finish(loaded);
                Task::none()
            }
            Message::ImageWanted(path, shape) => self.images(vec![(path, shape)]),
            Message::Sort(sort) => self.change_query(|q| {
                q.sort = sort;
                q.page = 1;
            }),
            Message::Letter(letter) => self.change_query(|q| {
                q.letter = letter;
                q.page = 1;
            }),
            Message::PageTo(page) => self.change_query(|q| q.page = page.max(1)),
            Message::SearchInput(value) => {
                let Page::Search(state) = &mut self.page else {
                    return Task::none();
                };
                state.query = value;
                state.seq += 1;
                let seq = state.seq;
                Task::perform(crate::app::sleep(SEARCH_DELAY), move |()| {
                    Message::SearchFire(seq)
                })
            }
            Message::SearchFire(seq) => {
                let Page::Search(state) = &mut self.page else {
                    return Task::none();
                };
                if state.seq != seq {
                    return Task::none();
                }
                let query = state.query.trim().to_owned();
                if !lisek_core::browse::SEARCH_QUERY_CHARS.contains(&query.chars().count()) {
                    state.results = None;
                    return Task::none();
                }
                state.results = Some(Load::Loading);
                let client = self.client.clone();
                Task::perform(
                    async move { client.search(&query, SEARCH_LIMIT).await },
                    move |r| Message::SearchLoaded(seq, Box::new(r)),
                )
            }
            Message::SearchLoaded(seq, result) => {
                let Page::Search(state) = &mut self.page else {
                    return Task::none();
                };
                if state.seq != seq {
                    return Task::none();
                }
                match *result {
                    Ok(results) => {
                        let mut paths: Vec<(String, Shape)> = Vec::new();
                        for item in results
                            .movies
                            .iter()
                            .chain(&results.series)
                            .chain(&results.collections)
                        {
                            paths.push((item.poster_url.clone(), Shape::Poster));
                        }
                        paths.extend(
                            results
                                .episodes
                                .iter()
                                .map(|e| (e.thumb_url.clone(), Shape::Wide)),
                        );
                        state.results = Some(Load::Ready(results));
                        self.images(paths)
                    }
                    Err(e) => {
                        state.results = Some(Load::Failed(error_text(self.lang, &e)));
                        self.failed(e)
                    }
                }
            }
        }
    }

    fn change_query(&mut self, change: impl FnOnce(&mut LibraryQuery)) -> Task<Message> {
        let Page::Library(state) = &mut self.page else {
            return Task::none();
        };
        let mut query = state.query.clone();
        change(&mut query);
        if query == state.query {
            return Task::none();
        }
        let sort_changed = query.sort != state.query.sort;
        state.query = query.clone();
        state.page = Load::Loading;
        let id = state.library.id.clone();
        let mut tasks = vec![self.load_library_page(&id, query.clone())];
        if sort_changed {
            let client = self.client.clone();
            let sort = query.sort;
            tasks.push(Task::perform(
                {
                    let id = id.clone();
                    async move { client.library_letters(&id, sort).await }
                },
                move |r| Message::LettersLoaded(id.clone(), r.unwrap_or_default()),
            ));
        }
        Task::batch(tasks)
    }

    /// Reports an error: an expired session goes back to the app.
    fn failed(&mut self, error: ApiError) -> Task<Message> {
        if error.kind() == ErrorKind::SessionExpired {
            return Task::done(Message::SessionLost);
        }
        tracing::warn!(?error, "browse request failed");
        Task::none()
    }

    // ---- view --------------------------------------------------------------

    /// The navigation bar: logo, home, libraries, search, server and account.
    pub fn nav(&self) -> Element<'_, Message> {
        let logo = button(
            iced::widget::svg(brand::logo_full())
                .height(Length::Fixed(lisek_ui::theme::tokens::size::NAV_LOGO))
                .width(Length::Shrink),
        )
        .padding(0)
        .style(style::button_nav(false))
        .on_press(Message::Home);

        let mut tabs = Row::new().spacing(gap::S1).align_y(Alignment::Center);
        tabs = tabs.push(nav_link(
            self.t("nav.home"),
            matches!(self.page, Page::Home(_)),
            Message::Home,
        ));
        tabs = tabs.push(nav_link(
            self.t("nav.my_list"),
            matches!(self.page, Page::MyList(_)),
            Message::OpenMyList,
        ));
        for library in self.libraries.iter().filter(|l| {
            l.is_video() || matches!(l.library_type.as_str(), "music" | "audiobooks" | "ebooks")
        }) {
            let active = match &self.page {
                Page::Library(state) => state.library.id == library.id,
                Page::Music(page) => page.library_id() == library.id,
                Page::Books(page) => page.library_id() == library.id,
                _ => false,
            };
            tabs = tabs.push(nav_link(
                &library.name,
                active,
                Message::OpenLibrary(library.id.clone()),
            ));
        }
        let tabs = scrollable(tabs)
            .direction(scrollable::Direction::Horizontal(
                scrollable::Scrollbar::new().width(0).scroller_width(0),
            ))
            .width(Length::Fill);

        let who = self
            .me
            .as_ref()
            .map(|me| me.user.username.clone())
            .unwrap_or_default();
        let account = column![
            text(who).size(font::SM).color(color::TEXT_BODY),
            text(self.server_name.as_str())
                .size(font::XS)
                .color(color::TEXT_SUBTLE),
        ]
        .align_x(Alignment::End);

        let picture: Element<'_, Message> = match &self.me {
            Some(me) => button(avatar(&self.images, me, 32.0))
                .padding(0)
                .style(style::button_nav(false))
                .on_press(Message::About)
                .into(),
            None => Space::new().width(Length::Shrink).into(),
        };
        row![
            logo,
            tabs,
            widget::icon_button(Icon::Search).on_press(Message::OpenSearch),
            tooltip(
                widget::icon_button(Icon::Download).on_press(Message::OpenDownloads),
                tip(self.t("downloads.title")),
                tooltip::Position::Bottom,
            ),
            account,
            picture,
            widget::icon_button(Icon::Settings).on_press(Message::About),
            widget::icon_button(Icon::Tv).on_press(Message::SwitchServer),
            widget::icon_button(Icon::Logout).on_press(Message::Logout),
        ]
        .spacing(gap::S3)
        .align_y(Alignment::Center)
        .padding(Padding::from([gap::S2, gap::S8]))
        .into()
    }

    /// The current page.
    pub fn view(&self) -> Element<'_, Message> {
        let body = match &self.page {
            Page::Home(load) => self.home_view(load),
            Page::Library(state) => self.library_view(state),
            Page::Item(state) => self.item_view(state),
            Page::Collection(_, load) => self.collection_view(load),
            Page::Search(state) => self.search_view(state),
            Page::MyList(load) => self.my_list_view(load),
            Page::Person(_, load) => self.person_view(load),
            Page::Music(page) => {
                self.page_padded(page.view(self.lang, &self.images).map(Message::Music))
            }
            Page::Books(page) => self.page_padded(page.view(&self.images).map(Message::Books)),
        };
        let mut page = column![];
        if let Some(notice) = &self.notice {
            page = page.push(
                container(error_box(notice.clone())).padding(Padding::from([gap::S2, gap::S8])),
            );
        }
        page = page.push(body);
        scrollable(page.padding(Padding::ZERO.bottom(gap::S12)))
            .id(PAGE_SCROLL)
            .height(Length::Fill)
            .into()
    }

    /// A page of its own (not under a hero): side and top padding.
    fn page_padded<'a>(&self, inner: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
        container(inner)
            .padding(Padding::from([0.0, gap::S8]).top(gap::S6))
            .width(Length::Fill)
            .into()
    }

    fn padded<'a>(&self, inner: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
        container(inner)
            .padding(Padding::from([0.0, gap::S8]))
            .width(Length::Fill)
            .into()
    }

    fn loading<'a>(&self) -> Element<'a, Message> {
        container(widget::muted(self.t("common.loading")))
            .padding(gap::S12)
            .center_x(Length::Fill)
            .into()
    }

    fn failure<'a>(&self, message: &str) -> Element<'a, Message> {
        container(
            column![
                text(message.to_owned()).size(font::SM).color(color::ERROR),
                widget::secondary_button(self.t("common.retry")).on_press(Message::Retry),
            ]
            .spacing(gap::S3)
            .align_x(Alignment::Center),
        )
        .padding(gap::S12)
        .center_x(Length::Fill)
        .into()
    }

    fn back_button(&self) -> Element<'_, Message> {
        button(
            row![
                widget::icon(Icon::Back, 18.0, color::TEXT_BODY),
                text(self.t("common.back")).size(font::SM),
            ]
            .spacing(gap::S2)
            .align_y(Alignment::Center),
        )
        .padding(Padding::from([gap::S1, gap::S2]))
        .style(style::button_nav(false))
        .on_press(Message::Back)
        .into()
    }

    // -- home

    fn home_view<'a>(&'a self, load: &'a Load<HomeData>) -> Element<'a, Message> {
        let data = match load {
            Load::Loading => return self.loading(),
            Load::Failed(e) => return self.failure(e),
            Load::Ready(data) => data,
        };
        let feed = &data.feed;
        let empty = feed.hero.is_none()
            && feed.top10.is_empty()
            && feed.recently_added.is_empty()
            && data.continue_watching.is_empty()
            && data.continue_listening.is_empty()
            && data.continue_reading.is_empty();
        if empty {
            return container(
                column![
                    widget::icon(Icon::Film, 48.0, color::GOLD),
                    text(self.t("home.empty_title"))
                        .size(font::LG)
                        .font(widget::semibold()),
                ]
                .spacing(gap::S3)
                .align_x(Alignment::Center),
            )
            .padding(gap::S12)
            .center_x(Length::Fill)
            .into();
        }
        let mut page = Column::new().spacing(gap::S8);
        if let Some(hero) = &feed.hero {
            page = page.push(self.hero(hero));
        }
        if !data.continue_watching.is_empty() {
            page = page.push(
                self.section(
                    self.t("home.row_continue"),
                    carousel(
                        data.continue_watching
                            .iter()
                            .map(|entry| self.continue_card(entry)),
                    ),
                ),
            );
        }
        if !data.continue_listening.is_empty() {
            page = page.push(self.section(
                self.t("home.row_continue_listening"),
                carousel(data.continue_listening.iter().map(|b| {
                    crate::books::book_card(
                        &self.images,
                        b.cover_url(),
                        Shape::Square,
                        &b.title,
                        b.author.clone().unwrap_or_default(),
                        b.fraction(),
                        Message::OpenAudiobook(b.library_id.clone(), b.id.clone()),
                    )
                })),
            ));
        }
        if !data.continue_reading.is_empty() {
            page = page.push(self.section(
                self.t("home.row_continue_reading"),
                carousel(data.continue_reading.iter().map(|b| {
                    crate::books::book_card(
                        &self.images,
                        b.cover_url(),
                        Shape::Poster,
                        &b.title,
                        b.author.clone().unwrap_or_default(),
                        b.progress(),
                        Message::OpenEbook(b.library_id.clone(), b.id.clone()),
                    )
                })),
            ));
        }
        for (key, items) in [
            ("home.row_top10", &feed.top10),
            ("home.row_recently_added", &feed.recently_added),
            ("home.row_recommended", &feed.recommended),
            ("home.row_popular", &feed.popular),
        ] {
            if !items.is_empty() {
                page = page.push(self.poster_row(self.t(key).to_owned(), items));
            }
        }
        page.into()
    }

    fn hero<'a>(&'a self, item: &'a MediaItem) -> Element<'a, Message> {
        let backdrop = self.backdrop(&item.backdrop_url);
        let title: Element<'a, Message> = match self.images.get(&item.logo_url) {
            Some(picture) => image(picture.handle.clone())
                .content_fit(ContentFit::Contain)
                .width(Length::Fixed(360.0))
                .height(Length::Fixed(120.0))
                .into(),
            None => text(item.title.as_str())
                .size(font::XL4)
                .font(widget::semibold())
                .into(),
        };
        let mut info = column![title, self.meta_line(item)].spacing(gap::S3);
        if let Some(overview) = item.overview.as_deref().filter(|o| !o.is_empty()) {
            info = info.push(
                container(
                    text(clip_text(overview, 260))
                        .size(font::BASE)
                        .color(color::TEXT_SECONDARY),
                )
                .max_width(560),
            );
        }
        info = info.push(
            row![
                widget::primary_button(self.t("home.more_info")).on_press(self.open_message(item)),
            ]
            .spacing(gap::S2),
        );
        let overlay = container(
            container(info)
                .padding(Padding::from([gap::S8, gap::S8]))
                .align_bottom(Length::Fill),
        )
        .width(Length::Fill)
        .height(Length::Fixed(self.hero_height()))
        .style(style::container_hero_scrim);
        stack![backdrop, overlay]
            .clip(true)
            .height(Length::Fixed(self.hero_height()))
            .into()
    }

    /// Height of a hero or detail header: the backdrop's own aspect ratio
    /// at the window's width, so it is never cropped or stretched on screen.
    fn hero_height(&self) -> f32 {
        // Whole pixels: a fractional edge leaves a thin bright seam
        // between the backdrop and the page below it.
        (self.width / BACKDROP_ASPECT).max(160.0).round()
    }

    /// Full-width backdrop of a hero or detail header.
    fn backdrop<'a>(&'a self, path: &str) -> Element<'a, Message> {
        match self.images.get(path) {
            Some(picture) => image(picture.handle.clone())
                .content_fit(ContentFit::Fill)
                .width(Length::Fill)
                .height(Length::Fixed(self.hero_height()))
                .into(),
            None => Space::new()
                .width(Length::Fill)
                .height(Length::Fixed(self.hero_height()))
                .into(),
        }
    }

    fn section<'a>(
        &self,
        title: impl Into<String>,
        content: Element<'a, Message>,
    ) -> Element<'a, Message> {
        column![
            self.padded(widget::section_title(title.into())),
            container(content).padding(Padding::from([0.0, gap::S8 - 4.0])),
        ]
        .spacing(gap::S3)
        .into()
    }

    fn poster_row<'a>(&'a self, title: String, items: &'a [MediaItem]) -> Element<'a, Message> {
        self.section(
            title,
            carousel(items.iter().map(|item| self.poster_card(item))),
        )
    }

    /// Message for clicking a card.
    fn open_message(&self, item: &MediaItem) -> Message {
        if item.is_collection() {
            Message::OpenCollection(item.id.clone())
        } else {
            Message::OpenItem(item.id.clone())
        }
    }

    fn picture<'a>(
        &self,
        path: &str,
        width: f32,
        height: f32,
        fit: ContentFit,
    ) -> Element<'a, Message> {
        match self.images.get(path) {
            // Images arrive cropped to their box (see `images.rs`), so `Fill`
            // neither stretches nor overflows.
            Some(picture) => image(picture.handle.clone())
                .content_fit(if fit == ContentFit::Cover {
                    ContentFit::Fill
                } else {
                    fit
                })
                .width(Length::Fixed(width))
                .height(Length::Fixed(height))
                .border_radius(6.0)
                .into(),
            None => {
                let placeholder = container(widget::icon(Icon::Film, 32.0, color::TEXT_DISABLED))
                    .width(Length::Fixed(width))
                    .height(Length::Fixed(height))
                    .center(Length::Fixed(width))
                    .style(style::container_placeholder);
                if path.is_empty() {
                    return placeholder.into();
                }
                // Not loaded yet: ask for it once the card is near the screen.
                // Asking again for a loading or failed one is a no-op.
                let shape = if width < height {
                    Shape::Poster
                } else {
                    Shape::Wide
                };
                let wanted = path.to_owned();
                sensor(placeholder)
                    .key(wanted.clone())
                    .anticipate(LOAD_AHEAD)
                    .on_show(move |_| Message::ImageWanted(wanted.clone(), shape))
                    .into()
            }
        }
    }

    fn poster_card<'a>(&'a self, item: &'a MediaItem) -> Element<'a, Message> {
        let mut poster: Vec<Element<'a, Message>> =
            vec![self.picture(&item.poster_url, POSTER_W, POSTER_H, ContentFit::Cover)];
        if let Some(badge) = item.badge.as_deref().and_then(|b| self.badge_text(b)) {
            poster.push(
                container(
                    container(text(badge).size(font::XS))
                        .padding(Padding::from([2.0, gap::S1_5]))
                        .style(style::container_badge),
                )
                .padding(gap::S1_5)
                .into(),
            );
        }
        let mut caption = column![
            text(item.title.as_str())
                .size(font::SM)
                .color(color::TEXT_PRIMARY)
                .wrapping(text::Wrapping::None),
        ]
        .spacing(2)
        .width(Length::Fixed(POSTER_W))
        .clip(true);
        if let Some(sub) = self.card_subtitle(item) {
            caption = caption.push(text(sub).size(font::XS).color(color::TEXT_MUTED));
        }
        button(column![stack(poster), caption].spacing(gap::S1_5))
            .padding(4)
            .style(style::button_card)
            .on_press(self.open_message(item))
            .into()
    }

    fn continue_card<'a>(&'a self, entry: &'a WatchState) -> Element<'a, Message> {
        let picture = self.picture(&continue_image(entry), WIDE_W, WIDE_H, ContentFit::Cover);
        let mut lines = column![
            text(entry.title.as_str())
                .size(font::SM)
                .wrapping(text::Wrapping::None),
        ]
        .width(Length::Fixed(WIDE_W))
        .clip(true)
        .spacing(2);
        let mut sub = Vec::new();
        if let (Some(s), Some(e)) = (entry.season, entry.episode) {
            sub.push(
                self.t("home.episode_short")
                    .replace("{season}", &s.to_string())
                    .replace("{episode}", &e.to_string()),
            );
        }
        if let Some(duration) = entry.duration_seconds {
            let left = ((duration - entry.position_seconds).max(0.0) / 60.0).ceil() as i64;
            sub.push(
                self.t("home.minutes_left")
                    .replace("{minutes}", &left.to_string()),
            );
        }
        if !sub.is_empty() {
            lines = lines.push(
                text(sub.join(" · "))
                    .size(font::XS)
                    .color(color::TEXT_MUTED),
            );
        }
        let mut card = column![picture].spacing(gap::S1_5);
        if let Some(progress) = entry.progress() {
            card = card.push(progress_bar(progress, WIDE_W));
        }
        card = card.push(lines);
        button(card)
            .padding(4)
            .style(style::button_card)
            .on_press(Message::OpenItem(entry.id.clone()))
            .into()
    }

    fn badge_text(&self, badge: &str) -> Option<String> {
        let key = match badge {
            "new_series" => "home.badge_new_series",
            "new_season" => "home.badge_new_season",
            "new_episodes" => "home.badge_new_episodes",
            "new_movie" | "new" => "home.badge_new_movie",
            _ => return None,
        };
        Some(self.t(key).to_owned())
    }

    fn card_subtitle(&self, item: &MediaItem) -> Option<String> {
        if item.is_collection() {
            return item
                .item_count
                .map(|n| format!("{} {n}", self.t("browse.films")));
        }
        if let (Some(s), Some(e)) = (item.season, item.episode) {
            return Some(
                self.t("home.episode_short")
                    .replace("{season}", &s.to_string())
                    .replace("{episode}", &e.to_string()),
            );
        }
        item.year.map(|y| y.to_string())
    }

    /// "2021 · Serial · 16+".
    fn meta_line<'a>(&self, item: &MediaItem) -> Element<'a, Message> {
        let mut parts = Vec::new();
        if let Some(year) = item.year {
            parts.push(year.to_string());
        }
        parts.push(
            if item.is_series() {
                self.t("home.type_series")
            } else if item.is_collection() {
                self.t("search.collections")
            } else if item.item_type == "episode" {
                self.t("search.episodes")
            } else {
                self.t("home.type_movie")
            }
            .to_owned(),
        );
        if let Some(cert) = item
            .certification
            .clone()
            .or(item.age_rating.map(|a| format!("{a}+")))
        {
            parts.push(cert);
        }
        text(parts.join(" · "))
            .size(font::SM)
            .color(color::TEXT_BODY)
            .into()
    }

    // -- library

    fn library_view<'a>(&'a self, state: &'a LibraryState) -> Element<'a, Message> {
        let name = state.library.name.as_str();
        let mut page = Column::new()
            .spacing(gap::S8)
            .padding(Padding::ZERO.top(gap::S6));
        let mut title = column![widget::page_title(name)].spacing(gap::S1);
        if let Some(sub) = state.library.subtitle.as_deref() {
            title = title.push(widget::muted(sub));
        }
        page = page.push(self.padded(title));

        // The rows only make sense on the unfiltered first page.
        let plain = state.query.page <= 1 && state.query.letter.is_none();
        if plain && let Some(rows) = state.rows.ready() {
            for (key, items) in [
                ("library.row_recently_added", &rows.recent),
                ("library.row_recommended", &rows.recommended),
                ("library.row_popular", &rows.popular),
            ] {
                if !items.is_empty() {
                    page = page.push(self.poster_row(self.t(key).replace("{name}", name), items));
                }
            }
        }

        let mut all = Column::new().spacing(gap::S4);
        all = all.push(widget::section_title(
            self.t("library.all_items_title").replace("{name}", name),
        ));
        all = all.push(self.library_controls(state));
        match &state.page {
            Load::Loading => all = all.push(self.loading()),
            Load::Failed(e) => all = all.push(self.failure(e)),
            Load::Ready(result) if result.items.is_empty() => {
                all = all.push(widget::muted(self.t("library.empty")));
            }
            Load::Ready(result) => {
                all = all.push(
                    Row::with_children(result.items.iter().map(|i| self.poster_card(i)))
                        .spacing(gap::S2)
                        .wrap()
                        .vertical_spacing(gap::S4),
                );
                all = all.push(self.pager(result));
            }
        }
        page = page.push(self.padded(all));
        page.into()
    }

    fn library_controls<'a>(&'a self, state: &'a LibraryState) -> Element<'a, Message> {
        let sorts = Row::with_children(
            [
                (LibrarySort::TitleAsc, "library.sort_title_asc"),
                (LibrarySort::TitleDesc, "library.sort_title_desc"),
                (LibrarySort::Recent, "library.sort_recent"),
            ]
            .into_iter()
            .map(|(sort, key)| chip(self.t(key), state.query.sort == sort, Message::Sort(sort))),
        )
        .spacing(gap::S2);

        let mut letters = Row::new().spacing(gap::S1).push(chip(
            self.t("browse.all_letters"),
            state.query.letter.is_none(),
            Message::Letter(None),
        ));
        for entry in &state.letters {
            let active = state.query.letter.as_deref() == Some(entry.letter.as_str());
            letters = letters.push(chip(
                &entry.letter,
                active,
                Message::Letter(Some(entry.letter.clone())),
            ));
        }
        column![sorts, letters.wrap().vertical_spacing(gap::S1)]
            .spacing(gap::S3)
            .into()
    }

    fn pager<'a>(&self, page: &LibraryPage) -> Element<'a, Message> {
        let size = u64::from(page.page_size.max(1));
        let from = (u64::from(page.page.max(1)) - 1) * size + 1;
        let to = (from + page.items.len() as u64).saturating_sub(1);
        let range = self
            .t("library.showing_range")
            .replace("{from}", &from.to_string())
            .replace("{to}", &to.to_string())
            .replace("{total}", &page.total.to_string());
        let current = page.page.max(1);
        row![
            widget::secondary_button(self.t("library.prev"))
                .on_press_maybe((current > 1).then_some(Message::PageTo(current - 1))),
            text(range).size(font::SM).color(color::TEXT_MUTED),
            widget::secondary_button(self.t("library.next"))
                .on_press_maybe(page.has_more().then_some(Message::PageTo(current + 1))),
        ]
        .spacing(gap::S4)
        .align_y(Alignment::Center)
        .into()
    }

    // -- item

    fn item_view<'a>(&'a self, state: &'a ItemState) -> Element<'a, Message> {
        let item = match &state.item {
            Load::Loading => return self.loading(),
            Load::Failed(e) => {
                return column![self.padded(self.back_button()), self.failure(e)].into();
            }
            Load::Ready(item) => item,
        };
        let mut page = Column::new().spacing(gap::S8);
        page = page.push(self.item_header(item, state.details.as_ref(), state.flags));
        if let Some(details) = &state.details {
            page = page.push(self.padded(self.details_block(details)));
            if !details.chapters.is_empty() && !item.is_series() {
                page = page.push(self.chapters_row(item, &details.chapters));
            }
        }
        if !state.seasons.is_empty() {
            page = page.push(self.padded(self.seasons_block(state)));
        }
        if let Some(collection) = &state.collection
            && collection.items.len() > 1
        {
            page = page.push(self.poster_row(
                format!("{}: {}", self.t("browse.from_collection"), collection.name),
                &collection.items,
            ));
        }
        if !state.people.is_empty() {
            page = page.push(self.padded(self.people_block(&state.people)));
        }
        page.into()
    }

    fn item_header<'a>(
        &'a self,
        item: &'a MediaItem,
        details: Option<&'a ItemDetails>,
        flags: Option<ItemFlags>,
    ) -> Element<'a, Message> {
        let backdrop = self.backdrop(&item.backdrop_url);
        let title: Element<'a, Message> = match self.images.get(&item.logo_url) {
            Some(picture) => image(picture.handle.clone())
                .content_fit(ContentFit::Contain)
                .width(Length::Fixed(360.0))
                .height(Length::Fixed(110.0))
                .into(),
            None => text(item.title.as_str())
                .size(font::XL4)
                .font(widget::semibold())
                .into(),
        };
        let mut meta = vec![];
        if let Some(year) = item.year {
            meta.push(year.to_string());
        }
        if let Some(d) = details {
            if let Some(minutes) = d.runtime_minutes.filter(|m| *m > 0) {
                meta.push(format_runtime(minutes));
            }
            if let Some(rating) = d.rating.filter(|r| *r > 0.0) {
                meta.push(format!("★ {rating:.1}"));
            }
            if let Some(video) = &d.video
                && !video.label.is_empty()
            {
                meta.push(video.label.clone());
            }
        }
        if let Some(cert) = item
            .certification
            .clone()
            .or(item.age_rating.map(|a| format!("{a}+")))
        {
            meta.push(cert);
        }
        if let (Some(s), Some(e)) = (item.season, item.episode) {
            meta.push(
                self.t("home.episode_short")
                    .replace("{season}", &s.to_string())
                    .replace("{episode}", &e.to_string()),
            );
        }
        let mut info = column![title].spacing(gap::S3);
        if let Some(tagline) = details
            .and_then(|d| d.tagline.as_deref())
            .filter(|t| !t.is_empty())
        {
            info = info.push(
                text(tagline)
                    .size(font::BASE)
                    .color(color::TEXT_MUTED)
                    .font(widget::semibold()),
            );
        }
        info = info.push(
            text(meta.join(" · "))
                .size(font::SM)
                .color(color::TEXT_BODY),
        );
        if let Some(overview) = item.overview.as_deref().filter(|o| !o.is_empty()) {
            info = info.push(
                container(text(overview).size(font::BASE).color(color::TEXT_SECONDARY))
                    .max_width(680),
            );
        }
        let mut actions = Row::new().spacing(gap::S3).align_y(Alignment::Center);
        if !item.is_series() && !item.is_collection() {
            let play = |from_start| {
                Message::Play(crate::watch::PlayRequest {
                    item_id: item.id.clone(),
                    title: item.title.clone(),
                    from_start,
                    start_at: None,
                })
            };
            actions = actions
                .push(widget::primary_button(self.t("home.play")).on_press(play(false)))
                .push(widget::secondary_button(self.t("player.start_over")).on_press(play(true)))
                .push(self.download_button(item));
        }
        if let Some(flags) = flags.filter(|_| !item.is_collection()) {
            actions = actions
                .push(flag_button(
                    Icon::Check,
                    self.t(if flags.watched {
                        "item.watched"
                    } else {
                        "item.mark_watched"
                    }),
                    flags.watched,
                    Message::ToggleWatched,
                ))
                .push(flag_button(
                    if flags.favorite {
                        Icon::HeartFilled
                    } else {
                        Icon::Heart
                    },
                    self.t(if flags.favorite {
                        "item.favorite"
                    } else {
                        "item.add_favorite"
                    }),
                    flags.favorite,
                    Message::ToggleFavorite,
                ));
        }
        info = info.push(actions);
        let overlay = container(
            column![
                self.back_button(),
                container(info).align_bottom(Length::Fill)
            ]
            .spacing(gap::S2),
        )
        .padding(Padding::from([gap::S4, gap::S8]))
        .width(Length::Fill)
        .height(Length::Fixed(self.hero_height()))
        .style(style::container_hero_scrim);
        stack![backdrop, overlay]
            .clip(true)
            .height(Length::Fixed(self.hero_height()))
            .into()
    }

    fn details_block<'a>(&self, details: &'a ItemDetails) -> Element<'a, Message> {
        let mut lines: Vec<Element<'a, Message>> = Vec::new();
        let mut add = |label: &'static str, value: String| {
            if !value.is_empty() {
                lines.push(
                    row![
                        text(self.t(label))
                            .size(font::SM)
                            .color(color::TEXT_MUTED)
                            .width(Length::Fixed(140.0)),
                        text(value).size(font::SM).color(color::TEXT_BODY),
                    ]
                    .spacing(gap::S3)
                    .into(),
                );
            }
        };
        add("details.genres", details.genres.join(", "));
        add(
            "details.director",
            details
                .directors
                .iter()
                .map(|c| c.name.as_str())
                .collect::<Vec<_>>()
                .join(", "),
        );
        add(
            "details.writers",
            details
                .writers
                .iter()
                .map(|c| c.name.as_str())
                .collect::<Vec<_>>()
                .join(", "),
        );
        add("details.studios", details.studios.join(", "));
        add(
            "browse.original_title",
            details.original_title.clone().unwrap_or_default(),
        );
        add(
            "browse.audio",
            details
                .audio_tracks
                .iter()
                .map(|a| {
                    a.title
                        .clone()
                        .or(a.language.clone())
                        .unwrap_or_else(|| format!("#{}", a.index))
                })
                .collect::<Vec<_>>()
                .join(", "),
        );
        add(
            "browse.subtitles",
            details
                .subtitle_tracks
                .iter()
                .map(|s| {
                    s.title
                        .clone()
                        .or(s.language.clone())
                        .unwrap_or_else(|| s.id.clone())
                })
                .collect::<Vec<_>>()
                .join(", "),
        );
        Column::with_children(lines).spacing(gap::S2).into()
    }

    fn seasons_block<'a>(&'a self, state: &'a ItemState) -> Element<'a, Message> {
        let selected = state.season.as_ref().map(|s| s.0);
        let tabs = Row::with_children(state.seasons.iter().map(|card| {
            let label = card.name.clone().unwrap_or_else(|| {
                self.t("detail.season_label")
                    .replace("{number}", &card.season.to_string())
            });
            chip(
                &label,
                selected == Some(card.season),
                Message::SelectSeason(card.season),
            )
        }))
        .spacing(gap::S2)
        .wrap()
        .vertical_spacing(gap::S2);

        let mut heading = row![
            container(widget::section_title(self.t("detail.seasons_title"))).width(Length::Fill)
        ]
        .align_y(Alignment::Center);
        if let Some(season) = selected {
            heading = heading.push(
                widget::secondary_button(self.t("item.season_watched"))
                    .on_press(Message::SeasonWatched(season)),
            );
        }
        let series = match &state.item {
            Load::Ready(item) => Some(item),
            _ => None,
        };
        if let Some((number, Load::Ready(season))) = &state.season {
            let missing: Vec<_> = season
                .episodes
                .iter()
                .filter(|e| !self.downloaded.contains_key(&e.id))
                .map(|e| episode_request(series, *number, e))
                .collect();
            heading = heading.push(
                widget::secondary_button(self.t("downloads.season"))
                    .on_press_maybe((!missing.is_empty()).then_some(Message::DownloadAll(missing))),
            );
        }
        let mut block = column![heading.spacing(gap::S2), tabs].spacing(gap::S4);
        match state.season.as_ref().map(|s| &s.1) {
            Some(Load::Loading) => block = block.push(self.loading()),
            Some(Load::Failed(e)) => block = block.push(self.failure(e)),
            Some(Load::Ready(season)) => {
                if let Some(overview) = season.overview.as_deref().filter(|o| !o.is_empty()) {
                    block = block.push(
                        container(text(overview).size(font::SM).color(color::TEXT_BODY))
                            .max_width(760),
                    );
                }
                block = block.push(
                    Column::with_children(
                        season
                            .episodes
                            .iter()
                            .map(|e| self.episode_row(series, season.season, e)),
                    )
                    .spacing(gap::S3),
                );
            }
            None => {}
        }
        block.into()
    }

    /// The download button of a film or episode page: "Download", or where
    /// its download stands (opens the downloads page).
    fn download_button<'a>(&self, item: &'a MediaItem) -> Element<'a, Message> {
        let (label, message) = match self.downloaded.get(&item.id) {
            Some(true) => ("downloads.downloaded", Message::OpenDownloads),
            Some(false) => ("downloads.downloading", Message::OpenDownloads),
            None => {
                let mut title = item.title.clone();
                if let (Some(s), Some(e)) = (item.season, item.episode) {
                    title = format!("S{s}E{e} · {title}");
                }
                let poster = Some(item.poster_url.clone()).filter(|p| !p.is_empty());
                (
                    "downloads.download",
                    Message::Download(crate::downloads::Request {
                        item_id: item.id.clone(),
                        title,
                        poster,
                    }),
                )
            }
        };
        flag_button(
            Icon::Download,
            self.t(label),
            self.downloaded.get(&item.id) == Some(&true),
            message,
        )
    }

    /// The small download button of an episode row.
    fn episode_download<'a>(
        &self,
        series: Option<&'a MediaItem>,
        season: i32,
        episode: &'a Episode,
    ) -> Element<'a, Message> {
        let (label, message, color) = match self.downloaded.get(&episode.id) {
            Some(true) => (
                "downloads.downloaded",
                Message::OpenDownloads,
                color::SUCCESS,
            ),
            Some(false) => ("downloads.downloading", Message::OpenDownloads, color::GOLD),
            None => (
                "downloads.download",
                Message::Download(episode_request(series, season, episode)),
                color::TEXT_BODY,
            ),
        };
        tooltip(
            button(widget::icon(Icon::Download, 18.0, color))
                .padding(gap::S2)
                .style(style::button_icon)
                .on_press(message),
            tip(self.t(label)),
            tooltip::Position::Top,
        )
        .into()
    }

    fn episode_row<'a>(
        &'a self,
        series: Option<&'a MediaItem>,
        season: i32,
        episode: &'a Episode,
    ) -> Element<'a, Message> {
        let mut thumb = column![self.picture(&episode.thumb_url, 240.0, 135.0, ContentFit::Cover)]
            .spacing(gap::S1);
        if let Some(progress) = episode.progress() {
            thumb = thumb.push(progress_bar(progress, 240.0));
        }
        let title = match &episode.title {
            Some(t) if !t.is_empty() => {
                format!("{}. {t}", episode.number().trim_start_matches('E'))
            }
            _ => episode.number(),
        };
        let mut meta = Vec::new();
        if let Some(minutes) = episode.runtime_minutes.filter(|m| *m > 0) {
            meta.push(format_runtime(minutes));
        }
        if let Some(date) = episode.air_date.as_deref() {
            meta.push(date.to_owned());
        }
        if episode.watched {
            meta.push(self.t("browse.watched").to_owned());
        }
        let mut info = column![
            text(title.clone())
                .size(font::BASE)
                .font(widget::semibold()),
            text(meta.join(" · "))
                .size(font::XS)
                .color(color::TEXT_MUTED),
        ]
        .spacing(gap::S1);
        if let Some(overview) = episode.overview.as_deref().filter(|o| !o.is_empty()) {
            info = info.push(
                text(clip_text(overview, 240))
                    .size(font::SM)
                    .color(color::TEXT_BODY),
            );
        }
        let play =
            widget::icon_button(Icon::Play).on_press(Message::Play(crate::watch::PlayRequest {
                item_id: episode.id.clone(),
                title: title.clone(),
                from_start: false,
                start_at: None,
            }));
        let download = self.episode_download(series, season, episode);
        button(
            row![thumb, container(info).width(Length::Fill), download, play]
                .spacing(gap::S4)
                .align_y(Alignment::Center),
        )
        .padding(gap::S2)
        .width(Length::Fill)
        .style(style::button_card)
        .on_press(Message::OpenItem(episode.id.clone()))
        .into()
    }

    fn people_block<'a>(&self, people: &'a [Credit]) -> Element<'a, Message> {
        let names = Row::with_children(people.iter().take(30).map(|credit| {
            let role = credit
                .character
                .clone()
                .filter(|c| !c.is_empty())
                .unwrap_or_else(|| credit.role.clone());
            button(
                column![
                    text(credit.name.as_str())
                        .size(font::SM)
                        .color(color::TEXT_PRIMARY),
                    text(role).size(font::XS).color(color::TEXT_MUTED),
                ]
                .spacing(2)
                .width(Length::Fixed(150.0)),
            )
            .padding(gap::S2)
            .style(style::button_card)
            .on_press_maybe(
                (!credit.person_id.is_empty())
                    .then(|| Message::OpenPerson(credit.person_id.clone())),
            )
            .into()
        }))
        .spacing(gap::S2)
        .wrap()
        .vertical_spacing(gap::S2);
        column![widget::section_title(self.t("people.cast_title")), names]
            .spacing(gap::S3)
            .into()
    }

    fn chapters_row<'a>(
        &'a self,
        item: &'a MediaItem,
        chapters: &'a [Chapter],
    ) -> Element<'a, Message> {
        let cards = chapters.iter().map(|chapter| {
            let name = chapter
                .title
                .clone()
                .unwrap_or_else(|| format!("{} {}", self.t("item.chapter"), chapter.index + 1));
            let time =
                crate::watch::format_time(Duration::from_secs_f64(chapter.start_seconds.max(0.0)));
            button(
                column![
                    self.picture(&chapter.image_url, 200.0, 112.0, ContentFit::Cover),
                    text(name).size(font::SM).wrapping(text::Wrapping::None),
                    text(time).size(font::XS).color(color::TEXT_MUTED),
                ]
                .spacing(gap::S1)
                .width(Length::Fixed(200.0))
                .clip(true),
            )
            .padding(4)
            .style(style::button_card)
            .on_press(Message::Play(crate::watch::PlayRequest {
                item_id: item.id.clone(),
                title: item.title.clone(),
                from_start: false,
                start_at: Some(chapter.start_seconds),
            }))
            .into()
        });
        self.section(self.t("item.chapters").to_owned(), carousel(cards))
    }

    // -- my list and people

    fn my_list_view<'a>(&'a self, load: &'a Load<Vec<WatchState>>) -> Element<'a, Message> {
        let list = match load {
            Load::Loading => return self.loading(),
            Load::Failed(e) => return self.failure(e),
            Load::Ready(list) => list,
        };
        let mut page = column![widget::page_title(self.t("my_list.title"))].spacing(gap::S6);
        if list.is_empty() {
            page = page.push(widget::muted(self.t("my_list.empty")));
        } else {
            let cards = Row::with_children(list.iter().map(|entry| {
                let poster = format!("/api/media/{}/poster", entry.id);
                let mut caption = column![
                    text(entry.title.as_str())
                        .size(font::SM)
                        .color(color::TEXT_PRIMARY)
                        .wrapping(text::Wrapping::None),
                ]
                .spacing(2)
                .width(Length::Fixed(POSTER_W))
                .clip(true);
                if entry.watched {
                    caption = caption.push(
                        text(self.t("browse.watched"))
                            .size(font::XS)
                            .color(color::TEXT_MUTED),
                    );
                }
                button(
                    column![
                        self.picture(&poster, POSTER_W, POSTER_H, ContentFit::Cover),
                        caption
                    ]
                    .spacing(gap::S1_5),
                )
                .padding(4)
                .style(style::button_card)
                .on_press(Message::OpenItem(entry.id.clone()))
                .into()
            }))
            .spacing(gap::S3)
            .wrap()
            .vertical_spacing(gap::S4);
            page = page.push(cards);
        }
        self.page_padded(page)
    }

    fn person_view<'a>(&'a self, load: &'a Load<Person>) -> Element<'a, Message> {
        let person = match load {
            Load::Loading => return self.loading(),
            Load::Failed(e) => {
                return column![self.padded(self.back_button()), self.failure(e)].into();
            }
            Load::Ready(p) => p,
        };
        let mut facts = Vec::new();
        if let Some(born) = person.birth_date.as_deref() {
            let mut line = format!("{} {born}", self.t("person.born"));
            if let Some(place) = person.birth_place.as_deref().filter(|p| !p.is_empty()) {
                line.push_str(&format!(", {place}"));
            }
            facts.push(line);
        }
        if let Some(died) = person.death_date.as_deref() {
            facts.push(format!("{} {died}", self.t("person.died")));
        }
        if let Some(age) = person.age {
            facts.push(format!("{} {age}", self.t("person.age")));
        }
        let mut info = column![
            widget::page_title(person.name.as_str()),
            text(facts.join(" · "))
                .size(font::SM)
                .color(color::TEXT_BODY),
        ]
        .spacing(gap::S3);
        if let Some(bio) = person.biography.as_deref().filter(|b| !b.is_empty()) {
            info = info.push(
                container(text(bio).size(font::SM).color(color::TEXT_SECONDARY)).max_width(760),
            );
        }
        let header = row![
            self.picture(
                &person_image(&person.id),
                POSTER_W,
                POSTER_H,
                ContentFit::Cover
            ),
            info
        ]
        .spacing(gap::S6);
        let films = Row::with_children(person.filmography.iter().map(|entry| {
            let role = entry
                .character
                .as_deref()
                .filter(|c| !c.is_empty())
                .map(|c| format!("{} {c}", self.t("person.as")))
                .unwrap_or_else(|| entry.roles.join(", "));
            column![
                self.poster_card(&entry.item),
                text(role)
                    .size(font::XS)
                    .color(color::TEXT_MUTED)
                    .width(Length::Fixed(POSTER_W)),
            ]
            .into()
        }))
        .spacing(gap::S3)
        .wrap()
        .vertical_spacing(gap::S4);
        self.page_padded(
            column![
                self.back_button(),
                header,
                widget::section_title(self.t("person.filmography")),
                films
            ]
            .spacing(gap::S6),
        )
    }

    // -- collection

    fn collection_view<'a>(&'a self, load: &'a Load<Collection>) -> Element<'a, Message> {
        let collection = match load {
            Load::Loading => return self.loading(),
            Load::Failed(e) => return self.failure(e),
            Load::Ready(c) => c,
        };
        let mut years = String::new();
        if let Some(first) = collection.first_year {
            years = first.to_string();
            if let Some(last) = collection.last_year.filter(|l| *l != first) {
                years = format!("{first}–{last}");
            }
        }
        let header = column![
            self.back_button(),
            widget::page_title(collection.name.as_str()),
            widget::muted(format!(
                "{} {}{}",
                self.t("browse.films"),
                collection.items.len(),
                if years.is_empty() {
                    String::new()
                } else {
                    format!(" · {years}")
                }
            )),
        ]
        .spacing(gap::S2);
        let grid = Row::with_children(collection.items.iter().map(|i| self.poster_card(i)))
            .spacing(gap::S2)
            .wrap()
            .vertical_spacing(gap::S4);
        self.padded(
            column![header, grid]
                .spacing(gap::S6)
                .padding(Padding::ZERO.top(gap::S6)),
        )
    }

    // -- search

    fn search_view<'a>(&'a self, state: &'a SearchState) -> Element<'a, Message> {
        let input = text_input(self.t("search.placeholder"), &state.query)
            .id(SEARCH_INPUT)
            .on_input(Message::SearchInput)
            .on_submit(Message::SearchFire(state.seq))
            .padding(Padding::from([gap::S3, gap::S4]))
            .size(font::LG)
            .style(style::input);
        let mut page = column![widget::page_title(self.t("search.title")), input].spacing(gap::S4);
        page = page.push(match &state.results {
            None => widget::muted(self.t("search.hint")).into(),
            Some(Load::Loading) => widget::muted(self.t("search.searching")).into(),
            Some(Load::Failed(e)) => self.failure(e),
            Some(Load::Ready(results)) if results.is_empty() => widget::muted(
                self.t("search.nothing")
                    .replace("{query}", state.query.trim()),
            )
            .into(),
            Some(Load::Ready(results)) => self.search_results(results),
        });
        self.padded(page.padding(Padding::ZERO.top(gap::S6)))
    }

    fn search_results<'a>(&'a self, results: &'a SearchResults) -> Element<'a, Message> {
        let mut out = Column::new().spacing(gap::S6);
        for (key, items) in [
            ("search.movies", &results.movies),
            ("search.series", &results.series),
            ("search.collections", &results.collections),
        ] {
            if !items.is_empty() {
                out = out.push(
                    column![
                        widget::section_title(self.t(key)),
                        Row::with_children(items.iter().map(|i| self.poster_card(i)))
                            .spacing(gap::S2)
                            .wrap()
                            .vertical_spacing(gap::S4),
                    ]
                    .spacing(gap::S3),
                );
            }
        }
        if !results.episodes.is_empty() {
            let cards = Row::with_children(results.episodes.iter().map(|hit| {
                let label = format!(
                    "{} · {}",
                    hit.series_title,
                    self.t("home.episode_short")
                        .replace("{season}", &hit.season.to_string())
                        .replace("{episode}", &hit.episode.to_string())
                );
                button(
                    column![
                        self.picture(&hit.thumb_url, WIDE_W, WIDE_H, ContentFit::Cover),
                        text(hit.title.as_str()).size(font::SM),
                        text(label).size(font::XS).color(color::TEXT_MUTED),
                    ]
                    .spacing(gap::S1)
                    .width(Length::Fixed(WIDE_W)),
                )
                .padding(4)
                .style(style::button_card)
                .on_press(Message::OpenItem(hit.id.clone()))
                .into()
            }))
            .spacing(gap::S2)
            .wrap()
            .vertical_spacing(gap::S4);
            out = out.push(
                column![widget::section_title(self.t("search.episodes")), cards].spacing(gap::S3),
            );
        }
        if !results.people.is_empty() {
            let people = Row::with_children(results.people.iter().map(|p| {
                button(
                    column![
                        text(p.name.as_str()).size(font::SM),
                        text(p.character.clone().unwrap_or_else(|| p.role.clone()))
                            .size(font::XS)
                            .color(color::TEXT_MUTED),
                    ]
                    .spacing(2)
                    .width(Length::Fixed(150.0)),
                )
                .padding(gap::S2)
                .style(style::button_card)
                .on_press_maybe(
                    (!p.person_id.is_empty()).then(|| Message::OpenPerson(p.person_id.clone())),
                )
                .into()
            }))
            .spacing(gap::S2)
            .wrap()
            .vertical_spacing(gap::S2);
            out = out.push(
                column![widget::section_title(self.t("search.people")), people].spacing(gap::S3),
            );
        }
        out.into()
    }

    /// Whether Escape should go back (anything but the home page).
    pub fn can_go_back(&self) -> bool {
        !matches!(self.page, Page::Home(_)) || !self.history.is_empty()
    }
}

/// Id of the search field.
const SEARCH_INPUT: &str = "browse-search";

fn to_top() -> Task<Message> {
    operation::snap_to(PAGE_SCROLL, operation::RelativeOffset::START)
}

/// Image for a "Continue watching" card: an episode still or a backdrop.
fn continue_image(entry: &WatchState) -> String {
    let kind = if entry.item_type == "episode" {
        "thumb"
    } else {
        "backdrop"
    };
    format!("/api/media/{}/{kind}", entry.id)
}

fn carousel<'a>(cards: impl Iterator<Item = Element<'a, Message>>) -> Element<'a, Message> {
    scrollable(Row::with_children(cards).spacing(gap::S2))
        .direction(scrollable::Direction::Horizontal(
            scrollable::Scrollbar::new()
                .width(4)
                .scroller_width(4)
                .margin(2),
        ))
        .spacing(gap::S2)
        .width(Length::Fill)
        .into()
}

/// `/api/people/{id}/image`.
/// The account's picture, or its initial on gold, in a circle.
pub fn avatar<'a>(images: &'a Images, me: &Me, px: f32) -> Element<'a, Message> {
    if let Some(picture) = me.avatar_url.as_deref().and_then(|url| images.get(url)) {
        return image(picture.handle.clone())
            .content_fit(ContentFit::Cover)
            .width(Length::Fixed(px))
            .height(Length::Fixed(px))
            .border_radius(px / 2.0)
            .into();
    }
    let initial = me
        .user
        .username
        .chars()
        .next()
        .map(|c| c.to_uppercase().to_string())
        .unwrap_or_default();
    container(
        text(initial)
            .size(px * 0.45)
            .font(widget::semibold())
            .color(color::TEXT_ON_GOLD),
    )
    .center(Length::Fixed(px))
    .style(move |_| container::Style {
        background: Some(iced::Background::Color(color::GOLD)),
        border: iced::Border::default().rounded(px / 2.0),
        ..container::Style::default()
    })
    .into()
}

fn person_image(id: &str) -> String {
    format!("/api/people/{id}/image")
}

/// A toggle on the detail page: icon and label, gold when on.
fn flag_button<'a>(glyph: Icon, label: &str, on: bool, message: Message) -> Element<'a, Message> {
    let tint = if on { color::GOLD } else { color::TEXT_STRONG };
    button(
        row![
            widget::icon(glyph, 18.0, tint),
            text(label.to_owned()).size(font::SM)
        ]
        .spacing(gap::S2)
        .align_y(Alignment::Center),
    )
    .padding(Padding::from([gap::S2, gap::S3]))
    .style(style::button_secondary)
    .on_press(message)
    .into()
}

fn chip<'a>(label: &str, active: bool, message: Message) -> Element<'a, Message> {
    button(text(label.to_owned()).size(font::SM))
        .padding(Padding::from([gap::S1, gap::S3]))
        .style(style::button_chip(active))
        .on_press(message)
        .into()
}

/// What to download for an episode: "Series · S1E2 · Title" with the
/// series poster.
fn episode_request(
    series: Option<&MediaItem>,
    season: i32,
    episode: &Episode,
) -> crate::downloads::Request {
    let mut title = format!("S{season}{}", episode.number());
    if let Some(series) = series {
        title = format!("{} · {title}", series.title);
    }
    if let Some(name) = episode.title.as_deref().filter(|t| !t.is_empty()) {
        title = format!("{title} · {name}");
    }
    crate::downloads::Request {
        item_id: episode.id.clone(),
        title,
        poster: series
            .map(|s| s.poster_url.clone())
            .filter(|p| !p.is_empty()),
    }
}

/// A small tooltip label.
fn tip<'a>(label: &'a str) -> Element<'a, Message> {
    container(text(label).size(font::XS))
        .padding(gap::S1_5)
        .style(style::container_raised)
        .into()
}

fn nav_link<'a>(label: &str, active: bool, message: Message) -> Element<'a, Message> {
    button(
        text(label.to_owned())
            .size(font::SM)
            .font(widget::semibold())
            .wrapping(text::Wrapping::None),
    )
    .padding(Padding::from([gap::S1_5, gap::S2]))
    .style(style::button_nav(active))
    .on_press(message)
    .into()
}

fn progress_bar<'a>(progress: f32, width: f32) -> Element<'a, Message> {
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

fn error_box<'a>(message: String) -> Element<'a, Message> {
    container(text(message).size(font::SM))
        .padding(Padding::from([gap::S2, gap::S3]))
        .width(Length::Fill)
        .style(style::container_error)
        .into()
}

fn error_text(lang: Lang, error: &ApiError) -> String {
    crate::app::api_error_text(lang, error)
}

/// "1 h 52 min" / "48 min".
fn format_runtime(minutes: i64) -> String {
    if minutes >= 60 {
        format!("{} h {} min", minutes / 60, minutes % 60)
    } else {
        format!("{minutes} min")
    }
}

/// Cuts long text at a word boundary and adds an ellipsis.
fn clip_text(value: &str, max_chars: usize) -> String {
    if value.chars().count() <= max_chars {
        return value.to_owned();
    }
    let cut: String = value.chars().take(max_chars).collect();
    let cut = cut.rsplit_once(' ').map(|(a, _)| a).unwrap_or(&cut);
    format!("{}…", cut.trim_end_matches([',', '.', ';', ':']))
}

/// Runs two futures at once (no extra dependency).
async fn futures_join<A, B>(a: A, b: B) -> (A::Output, B::Output)
where
    A: std::future::Future,
    B: std::future::Future,
{
    iced::futures::join!(a, b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_and_clipping() {
        assert_eq!(format_runtime(112), "1 h 52 min");
        assert_eq!(format_runtime(48), "48 min");
        assert_eq!(clip_text("short", 10), "short");
        assert_eq!(clip_text("one two three four", 10), "one two…");
    }

    #[test]
    fn continue_images() {
        let mut entry = WatchState {
            id: "abc".into(),
            item_type: "episode".into(),
            ..Default::default()
        };
        assert_eq!(continue_image(&entry), "/api/media/abc/thumb");
        entry.item_type = "movie".into();
        assert_eq!(continue_image(&entry), "/api/media/abc/backdrop");
    }
}
