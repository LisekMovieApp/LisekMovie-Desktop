//! Message handling of the browser.

use iced::widget::operation;
use iced::{Subscription, Task};

use lisek_core::{ApiError, ErrorKind, FlagsUpdate, LibraryQuery};

use super::home::hero_items;
use super::widgets::{self, error_text, person_image, to_top};
use super::{
    Browser, HERO_ROTATE, ItemExtras, Load, Message, Page, RowScroll, SEARCH_DELAY, SEARCH_INPUT,
    SEARCH_LIMIT, SUBTITLES_AUTO, SearchState,
};
use crate::images::Shape;
use lisek_ui::theme::tokens::space as gap;

impl Browser {
    // ---- update ------------------------------------------------------------

    /// Handles a message. `SwitchServer`, `Logout` and `SessionLost` are
    /// handled by the app before they reach this.
    /// The hero's rotation timer, while the home page shows several slides.
    pub fn subscription(&self) -> Subscription<Message> {
        let rotating = match &self.page {
            Page::Home(Load::Ready(data)) => hero_items(&data.feed).len() > 1,
            _ => false,
        };
        let hero = if rotating && !self.hero_paused && !self.menu_open {
            iced::time::every(HERO_ROTATE).map(|_| Message::HeroTick)
        } else {
            Subscription::none()
        };
        let retry = if self.auto_retry {
            iced::time::every(super::AUTO_RETRY).map(|_| Message::AutoRetry)
        } else {
            Subscription::none()
        };
        let live = if matches!(self.page, Page::Live(_)) {
            iced::time::every(crate::live::REFRESH)
                .map(|_| Message::Live(super::live::Message::Refresh))
        } else {
            Subscription::none()
        };
        Subscription::batch([hero, retry, live])
    }

    /// Loads the pictures of the hero slide shown and of the next one.
    fn hero_images(&mut self) -> Task<Message> {
        let paths = match &self.page {
            Page::Home(Load::Ready(data)) => {
                let items = hero_items(&data.feed);
                let mut paths = Vec::new();
                if !items.is_empty() {
                    for offset in 0..2 {
                        let item = items[(self.hero_index + offset) % items.len()];
                        paths.push((item.backdrop_url.clone(), Shape::Backdrop));
                        paths.push((item.logo_url.clone(), Shape::Logo));
                    }
                }
                paths
            }
            _ => Vec::new(),
        };
        self.images(paths)
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::SwitchServer
            | Message::Logout
            | Message::SessionLost
            | Message::About
            | Message::AdminPanel
            | Message::Play(_)
            | Message::PlayLive(..)
            | Message::Download(_)
            | Message::DownloadAll(_)
            | Message::OpenDownloads => Task::none(),
            Message::Home => {
                if matches!(self.page, Page::Home(_)) {
                    return to_top();
                }
                self.history.clear();
                self.page = Page::Home(Load::Loading);
                Task::batch([to_top(), self.load_home(), self.refresh_marks()])
            }
            Message::Back if self.dialog.is_some() => {
                self.dialog = None;
                Task::none()
            }
            Message::Back if matches!(&self.page, Page::Books(p) if p.has_detail() && !p.leaves_on_back()) => {
                Task::done(Message::Books(crate::books::Message::CloseDetail))
            }
            Message::Back if self.menu_open => {
                self.menu_open = false;
                Task::none()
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
            Message::OpenLive => self.open_live(),
            Message::Live(message) => self.on_live(message),
            Message::Together(message) => self.on_together(message),
            Message::CanShare(can) => {
                self.can_share = can;
                Task::none()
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
            Message::RowScrolled(key, x, max, width) => {
                self.rows.insert(key, RowScroll { x, max, width });
                Task::none()
            }
            Message::RowPage(key, direction) => {
                // Web Carousel: 90 % of the visible width per press.
                let width = self
                    .rows
                    .get(&key)
                    .map_or(self.width - 2.0 * gap::S8, |row| row.width);
                operation::scroll_by(
                    widgets::row_id(&key),
                    operation::AbsoluteOffset {
                        x: direction * width * 0.9,
                        y: 0.0,
                    },
                )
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
            Message::Scrolled(y) => {
                self.scrolled = y > 24.0;
                Task::none()
            }
            Message::ToggleMenu => {
                self.menu_open = !self.menu_open;
                Task::none()
            }
            Message::CloseMenu => {
                self.menu_open = false;
                Task::none()
            }
            Message::MenuPick(inner) => {
                self.menu_open = false;
                Task::done(*inner)
            }
            Message::HeroShow(index) => {
                self.hero_index = index;
                self.hero_images()
            }
            Message::HeroTick => {
                let count = match &self.page {
                    Page::Home(Load::Ready(data)) => hero_items(&data.feed).len(),
                    _ => 0,
                };
                if count > 1 && !self.hero_paused {
                    self.hero_index = (self.hero_index + 1) % count;
                }
                self.hero_images()
            }
            Message::HeroPause => {
                self.hero_paused = !self.hero_paused;
                Task::none()
            }
            Message::PickAudio(choice) => {
                if let Page::Item(state) = &mut self.page {
                    state.audio_pick = choice.id.parse().ok();
                }
                Task::none()
            }
            Message::PickSubtitle(choice) => {
                if let Page::Item(state) = &mut self.page {
                    state.subtitle_pick = (choice.id != SUBTITLES_AUTO).then_some(choice.id);
                }
                Task::none()
            }
            Message::Retry => {
                self.auto_retry = false;
                self.reload()
            }
            Message::AutoRetry => {
                if !std::mem::take(&mut self.auto_retry) {
                    return Task::none();
                }
                self.reload()
            }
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
                        self.hero_index = 0;
                        for item in hero_items(&data.feed).into_iter().take(2) {
                            paths.push((item.backdrop_url.clone(), Shape::Backdrop));
                            paths.push((item.logo_url.clone(), Shape::Logo));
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
                            (item.poster_url.clone(), Shape::Poster),
                        ];
                        if let Page::Item(state) = &mut self.page {
                            state.item = Load::Ready(item);
                        }
                        Task::batch([kind, self.images(paths)])
                    }
                    Err(e) => {
                        state.item = Load::Failed(error_text(self.lang, &e));
                        if e.status() == Some(404) {
                            self.forget(&id);
                        }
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
                if extras.file.is_some() {
                    state.file = extras.file;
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
            Message::MarksLoaded(marks) => {
                if let Some(marks) = marks {
                    self.marks = marks;
                }
                Task::none()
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
            Message::SortPicked(choice) => self.update(Message::Sort(choice.sort)),
            Message::Density(compact) => {
                self.compact = compact;
                Task::none()
            }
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

    /// Takes an item the server no longer has out of the pages kept for
    /// "back" (an item removed and scanned again gets a new id).
    fn forget(&mut self, id: &str) {
        for page in &mut self.history {
            match page {
                Page::Home(Load::Ready(data)) => {
                    data.continue_watching.retain(|e| e.id != id);
                    let feed = &mut data.feed;
                    if feed.hero.as_ref().is_some_and(|i| i.id == id) {
                        feed.hero = None;
                    }
                    for row in [
                        &mut feed.top10,
                        &mut feed.recently_added,
                        &mut feed.recommended,
                        &mut feed.popular,
                    ] {
                        row.retain(|i| i.id != id);
                    }
                }
                Page::Library(state) => {
                    if let Load::Ready(page) = &mut state.page {
                        page.items.retain(|i| i.id != id);
                    }
                    if let Load::Ready(rows) = &mut state.rows {
                        for row in [&mut rows.recent, &mut rows.recommended, &mut rows.popular] {
                            row.retain(|i| i.id != id);
                        }
                    }
                }
                Page::Collection(_, Load::Ready(collection)) => {
                    collection.items.retain(|i| i.id != id);
                }
                Page::MyList(Load::Ready(list)) => list.retain(|e| e.id != id),
                Page::Search(state) => {
                    if let Some(Load::Ready(results)) = &mut state.results {
                        results.movies.retain(|i| i.id != id);
                        results.series.retain(|i| i.id != id);
                        results.episodes.retain(|i| i.id != id);
                    }
                }
                _ => {}
            }
        }
    }

    /// Reports an error: an expired session goes back to the app.
    pub(super) fn failed(&mut self, error: ApiError) -> Task<Message> {
        if error.kind() == ErrorKind::SessionExpired {
            return Task::done(Message::SessionLost);
        }
        tracing::warn!(?error, "browse request failed");
        if error.is_temporary() {
            self.auto_retry = true;
        }
        Task::none()
    }
}
