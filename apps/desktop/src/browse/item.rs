//! The details page: header, tracks, seasons, episodes, cast and chapters.

use std::time::Duration;

use iced::widget::{
    Column, Row, Space, Stack, button, column, container, image, pick_list, row, text, tooltip,
};
use iced::{Alignment, ContentFit, Element, Length, Padding};

use lisek_core::{
    Chapter, Credit, Episode, FileDifference, FileMark, FileStatus, ItemDetails, MediaItem,
};
use lisek_ui::theme::tokens::{color, space as gap, text as font};
use lisek_ui::{Icon, style, widget};

use super::widgets::{
    audio_label, chip, clip_text, episode_request, file_size, fit_box, fit_line, format_runtime,
    info_chip, initials, play_off, progress_bar, round_action, subtitle_label, tip,
};
use super::{
    BAND_H, Browser, Choice, DETAIL_OVERLAP, DETAIL_POSTER_H, DETAIL_POSTER_W, ItemState, Load,
    Message, NAV_H, PERSON_H, PERSON_W, SUBTITLES_AUTO,
};

impl Browser {
    // -- item

    pub(super) fn item_view<'a>(&'a self, state: &'a ItemState) -> Element<'a, Message> {
        let item = match &state.item {
            Load::Loading => return self.loading(),
            Load::Failed(e) => {
                return column![self.padded(self.back_button()), self.failure(e)].into();
            }
            Load::Ready(item) => item,
        };
        let mut page = Column::new().spacing(gap::S8);
        page = page.push(self.item_header(state, item));
        if let Some(details) = &state.details {
            page = page.push(self.padded(self.details_block(details)));
            if !details.chapters.is_empty() && !item.is_series() && !self.file_missing(state) {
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
            page = page.push(self.people_block(&state.people));
        }
        page.into()
    }

    /// Detail page header (web `/media/[id]`): a dimmed backdrop band with
    /// the title logo, the poster reaching up into it, and beside the poster
    /// the title, info chips, round actions, track pickers and the overview.
    fn item_header<'a>(
        &'a self,
        state: &'a ItemState,
        item: &'a MediaItem,
    ) -> Element<'a, Message> {
        let details = state.details.as_ref();
        let wide = self.width >= 1024.0;
        let (poster_w, poster_h, overlap) = if wide {
            (DETAIL_POSTER_W, DETAIL_POSTER_H, DETAIL_OVERLAP)
        } else if self.width >= 720.0 {
            (192.0, 288.0, 112.0)
        } else {
            (112.0, 168.0, 80.0)
        };

        // The band: backdrop at 40 %, fades, the logo right of centre.
        let mut band = Stack::new()
            .push(self.cover_backdrop(&item.backdrop_url, BAND_H, 0.4))
            .push(
                container(
                    Space::new()
                        .width(Length::Fill)
                        .height(Length::Fixed(112.0)),
                )
                .style(style::container_top_scrim),
            )
            .push(
                container(Space::new().width(Length::Fill).height(Length::Fill))
                    .style(style::container_bottom_scrim),
            );
        if let Some(picture) = self.images.get(&item.logo_url) {
            let (w, h) = fit_box(picture.width, picture.height, 560.0, BAND_H - 80.0 - 24.0);
            band = band.push(
                row![
                    Space::new().width(Length::FillPortion(38)),
                    container(
                        image(picture.handle.clone())
                            .content_fit(ContentFit::Fill)
                            .width(Length::Fixed(w))
                            .height(Length::Fixed(h)),
                    )
                    .center(Length::Fill)
                    .width(Length::FillPortion(54)),
                    Space::new().width(Length::FillPortion(8)),
                ]
                .padding(Padding::ZERO.top(80.0).bottom(gap::S6))
                .height(Length::Fill),
            );
        }
        band = band.push(
            container(self.back_button())
                .padding(Padding::ZERO.top(NAV_H).left(gap::S12 - gap::S2)),
        );
        let band = container(band)
            .width(Length::Fill)
            .height(Length::Fixed(BAND_H))
            .clip(true);

        // Title, original title and chips.
        let mut heading = column![
            text(item.title.as_str())
                .size(font::XL4)
                .font(widget::semibold())
                .line_height(1.15)
                .color(color::TEXT_STRONG),
        ]
        .spacing(gap::S1);
        if let Some(original) = details
            .and_then(|d| d.original_title.as_deref())
            .filter(|o| !o.is_empty() && *o != item.title)
        {
            heading = heading.push(
                text(original)
                    .size(font::BASE)
                    .font(widget::semibold())
                    .color(color::TEXT_BODY),
            );
        }
        let mut chips = Row::new().spacing(gap::S2).align_y(Alignment::Center);
        if let Some(year) = item.year {
            chips = chips.push(info_chip(year.to_string()));
        }
        if let Some(minutes) = details
            .and_then(|d| d.runtime_minutes)
            .filter(|m| *m > 0 && !item.is_series())
        {
            chips = chips.push(info_chip(format_runtime(minutes)));
        }
        if let (Some(s), Some(e)) = (item.season, item.episode) {
            chips = chips.push(info_chip(
                self.t("home.episode_short")
                    .replace("{season}", &s.to_string())
                    .replace("{episode}", &e.to_string()),
            ));
        }
        if let Some(cert) = item
            .certification
            .clone()
            .or(item.age_rating.map(|a| format!("{a}+")))
        {
            chips = chips.push(
                container(text(cert).size(font::XS).font(widget::semibold()))
                    .padding(Padding::from([2.0, gap::S2]))
                    .style(style::container_badge_outline),
            );
        }
        if let Some(rating) = details.and_then(|d| d.rating).filter(|r| *r > 0.0) {
            chips = chips.push(
                container(
                    row![
                        widget::icon(Icon::Star, 15.0, color::GOLD),
                        text(format!("{rating:.1}")).size(font::SM),
                    ]
                    .spacing(gap::S1)
                    .align_y(Alignment::Center),
                )
                .padding(Padding::from([2.0, gap::S2]))
                .style(style::container_chip),
            );
        }
        // Web "Koniec o 0:02": now plus the film's length.
        if let Some(minutes) = details
            .and_then(|d| d.runtime_minutes)
            .filter(|m| *m > 0 && !item.is_series())
        {
            let end = chrono::Local::now() + chrono::Duration::minutes(minutes);
            chips = chips.push(info_chip(
                self.t("details.ends_at")
                    .replace("{time}", &end.format("%-H:%M").to_string()),
            ));
        }
        heading = heading.push(
            container(chips.wrap().vertical_spacing(gap::S2)).padding(Padding::ZERO.top(gap::S2)),
        );

        // Round actions (web `actionButton`, `MediaActions`).
        let missing = self.file_missing(state);
        let mut actions = Row::new().spacing(gap::S1).align_y(Alignment::Center);
        if !item.is_series() && !item.is_collection() {
            let play = |from_start| {
                Message::Play(crate::watch::PlayRequest {
                    item_id: item.id.clone(),
                    title: item.title.clone(),
                    from_start,
                    audio: state.audio_pick,
                    subtitle: state.subtitle_pick.clone(),
                    subheading: item.year.map(|y| y.to_string()),
                    ..Default::default()
                })
            };
            if missing {
                actions = actions.push(play_off(self.t("files.play_unavailable"), 52.0));
            } else {
                actions = actions
                    .push(round_action(
                        Icon::Play,
                        self.t("home.play"),
                        true,
                        false,
                        play(false),
                    ))
                    .push(round_action(
                        Icon::Replay,
                        self.t("player.start_over"),
                        false,
                        false,
                        play(true),
                    ));
            }
            if self.can_share && !missing {
                let request = crate::watch::PlayRequest {
                    item_id: item.id.clone(),
                    title: item.title.clone(),
                    subheading: item.year.map(|y| y.to_string()),
                    ..Default::default()
                };
                actions = actions.push(round_action(
                    Icon::Users,
                    self.t("together.watch"),
                    false,
                    false,
                    Message::Together(super::together::Message::Open(Box::new(request))),
                ));
            }
            if let Some(download) = self
                .download_action(item)
                .filter(|_| !missing || self.downloaded.contains_key(&item.id))
            {
                actions = actions.push(download);
            }
        }
        if let Some(flags) = state.flags.filter(|_| !item.is_collection()) {
            actions = actions
                .push(round_action(
                    Icon::Check,
                    self.t(if flags.watched {
                        "item.watched"
                    } else {
                        "item.mark_watched"
                    }),
                    false,
                    flags.watched,
                    Message::ToggleWatched,
                ))
                .push(round_action(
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
                    false,
                    flags.favorite,
                    Message::ToggleFavorite,
                ));
        }
        let top: Element<'a, Message> = if self.width >= 720.0 {
            row![container(heading).width(Length::Fill), actions]
                .spacing(gap::S4)
                .align_y(Alignment::Center)
                .into()
        } else {
            // No room beside the title: the buttons under it, in as many lines
            // as they need.
            column![heading, actions.wrap().vertical_spacing(gap::S1)]
                .spacing(gap::S3)
                .into()
        };

        let mut right = column![
            top,
            container(Space::new().width(Length::Fill).height(Length::Fixed(1.0)))
                .style(style::container_tab_line_dim),
        ]
        .spacing(20.0);
        if missing {
            right = right.push(self.file_note(
                FileMark::Missing,
                vec![self.t("files.missing_note").to_owned()],
            ));
        } else if let Some(file) = state.file.as_ref().filter(|f| f.reuploaded_at.is_some()) {
            right = right.push(self.file_note(FileMark::Reuploaded, self.reupload_facts(file)));
        }
        if let Some(pickers) = details
            .filter(|_| !item.is_series() && !item.is_collection())
            .and_then(|d| self.track_pickers(state, d))
        {
            right = right.push(pickers);
        }
        let mut about = column![].spacing(gap::S3).max_width(1024);
        if let Some(tagline) = details
            .and_then(|d| d.tagline.as_deref())
            .filter(|t| !t.is_empty())
        {
            about = about.push(
                text(tagline)
                    .size(font::LG)
                    .font(widget::semibold())
                    .color(color::TEXT_STRONG),
            );
        }
        if let Some(overview) = item.overview.as_deref().filter(|o| !o.is_empty()) {
            about = about.push(
                text(overview)
                    .size(15.0)
                    .line_height(1.75)
                    .color(color::TEXT_BODY),
            );
        }
        if let Some(tags) = details.map(|d| &d.tags).filter(|t| !t.is_empty()) {
            about = about.push(
                row![
                    text(self.t("details.tags"))
                        .size(font::SM)
                        .color(color::TEXT_SECONDARY),
                    text(tags.join(", ")).size(font::SM).color(color::GOLD),
                ]
                .spacing(gap::S1)
                .wrap(),
            );
        }
        right = right.push(about);

        let poster =
            container(self.picture(&item.poster_url, poster_w, poster_h, ContentFit::Cover))
                .style(style::container_poster_frame);
        let body = row![
            column![poster].width(Length::Fixed(poster_w)),
            container(right)
                .padding(Padding::ZERO.top(overlap - gap::S2))
                .width(Length::Fill),
        ]
        .spacing(if wide { 40.0 } else { gap::S6 })
        .padding(Padding::from([0.0, if wide { gap::S12 } else { gap::S8 }]));
        Stack::new()
            .push(
                column![Space::new().height(Length::Fixed(BAND_H - overlap)), body]
                    .width(Length::Fill),
            )
            .push_under(band)
            .into()
    }

    /// The shown item has no file to play.
    fn file_missing(&self, state: &ItemState) -> bool {
        match &state.file {
            Some(file) => file.is_missing(),
            None => self.marks.of(&state.id) == Some(FileMark::Missing),
        }
    }

    /// The file's mark with what it means, or what changed (web
    /// `FileStatusBar`).
    fn file_note<'a>(&self, mark: FileMark, facts: Vec<String>) -> Element<'a, Message> {
        let mut line = Row::new()
            .spacing(gap::S3)
            .align_y(Alignment::Center)
            .push(self.file_chip(mark));
        for fact in facts {
            line = line.push(text(fact).size(font::SM).color(color::TEXT_BODY));
        }
        line.wrap().vertical_spacing(gap::S1).into()
    }

    /// The day the file was replaced, then "Rozdzielczość: 720p → 1080p"
    /// for each known fact that changed.
    fn reupload_facts(&self, file: &FileStatus) -> Vec<String> {
        let mut facts = Vec::new();
        if let Some(day) = file
            .reuploaded_at
            .as_deref()
            .and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok())
        {
            let day = day.with_timezone(&chrono::Local);
            facts.push(day.format("%d.%m.%Y").to_string());
        }
        let changes = file
            .reupload_change
            .as_ref()
            .map(lisek_core::ReuploadChange::differences)
            .unwrap_or_default();
        facts.extend(changes.into_iter().map(|change| {
            let (key, before, after) = match change {
                FileDifference::Height(b, a) => {
                    ("files.resolution", format!("{b}p"), format!("{a}p"))
                }
                FileDifference::Size(b, a) => ("files.size", file_size(b), file_size(a)),
                FileDifference::Codec(b, a) => ("files.codec", b, a),
                FileDifference::Duration(b, a) => {
                    let time = |s| crate::watch::format_time(Duration::from_secs_f64(s));
                    ("files.duration", time(b), time(a))
                }
            };
            format!("{}: {before} → {after}", self.t(key))
        }));
        facts
    }

    /// Video line and audio/subtitle pickers before playing (web `StreamPicker`).
    fn track_pickers<'a>(
        &'a self,
        state: &'a ItemState,
        details: &'a ItemDetails,
    ) -> Option<Element<'a, Message>> {
        if details.video.is_none() && details.audio_tracks.is_empty() {
            return None;
        }
        let label = |key| {
            text(self.t(key))
                .size(font::SM)
                .color(color::TEXT_BODY)
                .width(Length::Fixed(104.0))
        };
        let mut lines = column![].spacing(10.0).max_width(524.0);
        if let Some(video) = details.video.as_ref().filter(|v| !v.label.is_empty()) {
            lines = lines.push(
                row![
                    label("details.video"),
                    text(video.label.as_str())
                        .size(font::SM)
                        .color(color::TEXT_SECONDARY),
                ]
                .align_y(Alignment::Center),
            );
        }
        if !details.audio_tracks.is_empty() {
            let options: Vec<Choice> = details
                .audio_tracks
                .iter()
                .map(|a| Choice {
                    id: a.index.to_string(),
                    label: audio_label(self.lang, a),
                })
                .collect();
            let current = state
                .audio_pick
                .map(i64::from)
                .or(details.default_audio_index)
                .or(details
                    .audio_tracks
                    .iter()
                    .find(|a| a.is_default)
                    .map(|a| a.index))
                .or(details.audio_tracks.first().map(|a| a.index))
                .and_then(|index| options.iter().find(|c| c.id == index.to_string()).cloned());
            lines = lines.push(
                row![
                    label("details.audio"),
                    pick_list(options, current, Message::PickAudio)
                        .text_size(font::SM)
                        .padding(Padding::from([gap::S2, gap::S3]))
                        .width(Length::Fill)
                        .style(style::pick_list),
                ]
                .align_y(Alignment::Center),
            );
        }
        let mut options = vec![
            Choice {
                id: SUBTITLES_AUTO.to_owned(),
                label: self.t("details.subtitles_auto").to_owned(),
            },
            Choice {
                id: String::new(),
                label: self.t("details.subtitles_off").to_owned(),
            },
        ];
        options.extend(details.subtitle_tracks.iter().map(|s| Choice {
            id: s.id.clone(),
            label: subtitle_label(self.lang, s),
        }));
        let current = match &state.subtitle_pick {
            Some(id) => options.iter().find(|c| &c.id == id).cloned(),
            None => options.first().cloned(),
        };
        lines = lines.push(
            row![
                label("details.subtitles"),
                pick_list(options, current, Message::PickSubtitle)
                    .text_size(font::SM)
                    .padding(Padding::from([gap::S2, gap::S3]))
                    .width(Length::Fill)
                    .style(style::pick_list),
            ]
            .align_y(Alignment::Center),
        );
        Some(lines.into())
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
                    crate::names::track(self.lang, a.language.as_deref(), a.title.as_deref())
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
                    crate::names::track(self.lang, s.language.as_deref(), s.title.as_deref())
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
                .filter(|e| self.marks.of(&e.id) != Some(FileMark::Missing))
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
    /// Round download action of the detail page; gold once downloaded.
    fn download_action<'a>(&self, item: &'a MediaItem) -> Option<Element<'a, Message>> {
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
        Some(round_action(
            Icon::Download,
            self.t(label),
            false,
            self.downloaded.get(&item.id) == Some(&true),
            message,
        ))
    }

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
        let mark = self.marks.of(&episode.id);
        let missing = mark == Some(FileMark::Missing);
        let mut heading = row![
            text(title.clone())
                .size(font::BASE)
                .font(widget::semibold())
        ]
        .spacing(gap::S2)
        .align_y(Alignment::Center);
        if let Some(mark) = mark {
            heading = heading.push(self.file_chip(mark));
        }
        let mut info = column![
            heading.wrap(),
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
        let play: Element<'a, Message> = if missing {
            play_off(self.t("files.play_unavailable"), 36.0)
        } else {
            widget::icon_button(Icon::Play)
                .on_press(Message::Play(crate::watch::PlayRequest {
                    item_id: episode.id.clone(),
                    title: title.clone(),
                    from_start: false,
                    start_at: None,
                    subheading: Some(meta.join(" · ")).filter(|m| !m.is_empty()),
                    ..Default::default()
                }))
                .into()
        };
        let download = if missing && !self.downloaded.contains_key(&episode.id) {
            Space::new().into()
        } else {
            self.episode_download(series, season, episode)
        };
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

    /// Cast and crew as photo cards (web `CastRow`, `PersonCard`).
    fn people_block<'a>(&'a self, people: &'a [Credit]) -> Element<'a, Message> {
        let cards = people.iter().take(30).map(|credit| {
            let role = credit
                .character
                .clone()
                .filter(|c| !c.is_empty())
                .unwrap_or_else(|| crate::names::role(self.lang, &credit.role));
            let photo: Element<'a, Message> =
                match credit.image_url.as_deref().filter(|u| !u.is_empty()) {
                    Some(url) if !self.images.failed(url) => {
                        self.picture(url, PERSON_W, PERSON_H, ContentFit::Cover)
                    }
                    _ => container(
                        text(initials(&credit.name))
                            .size(font::XL2)
                            .font(widget::semibold())
                            .color(color::TEXT_SUBTLE),
                    )
                    .center(Length::Fixed(PERSON_W))
                    .height(Length::Fixed(PERSON_H))
                    .style(style::container_placeholder)
                    .into(),
                };
            let card = column![
                photo,
                text(fit_line(&credit.name, font::SM, PERSON_W))
                    .size(font::SM)
                    .color(color::TEXT_PRIMARY)
                    .wrapping(text::Wrapping::None),
                text(fit_line(&role, font::XS, PERSON_W))
                    .size(font::XS)
                    .color(color::TEXT_MUTED)
                    .wrapping(text::Wrapping::None),
            ]
            .spacing(2)
            .width(Length::Fixed(PERSON_W))
            .clip(true);
            button(card)
                .padding(3)
                .style(style::button_card)
                .on_press_maybe(
                    (!credit.person_id.is_empty())
                        .then(|| Message::OpenPerson(credit.person_id.clone())),
                )
                .into()
        });
        self.section(self.t("people.cast_title"), self.carousel("cast", cards))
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
                    text(fit_line(&name, font::SM, 200.0))
                        .size(font::SM)
                        .wrapping(text::Wrapping::None),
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
                ..Default::default()
            }))
            .into()
        });
        self.section(
            self.t("item.chapters").to_owned(),
            self.carousel("chapters", cards),
        )
    }
}
