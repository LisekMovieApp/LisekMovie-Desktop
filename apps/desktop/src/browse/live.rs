//! The "Live TV" page: the channels with what is on now, and the programme
//! guide.

use std::collections::HashMap;

use chrono::{DateTime, DurationRound, TimeDelta, Utc};
use iced::widget::{
    Column, Row, Space, Stack, button, column, container, image, pick_list, row, scrollable,
    sensor, stack, text,
};
use iced::{Alignment, ContentFit, Element, Length, Padding, Task};

use lisek_core::{ApiError, GuideRow, LiveChannel, LiveKey, LiveProgram};
use lisek_ui::theme::tokens::{color, space as gap, text as font};
use lisek_ui::{Icon, style, widget};

use super::widgets::{chip, error_text, progress_bar};
use super::{Browser, CARD_H, CARD_W, Choice, LOAD_AHEAD, Load, Page};
use crate::images::Shape;
use crate::live::{clock, clock_range, moment, next_line, on_air, progress};

/// Channels put on the page at a time: a playlist can have thousands.
const BATCH: usize = 60;

/// Up to this many groups are shown as buttons, more as a list.
const CHIPS: usize = 8;

const GUIDE_HOURS: i64 = 6;

/// How far ahead the guide can be paged.
const GUIDE_AHEAD: i64 = 48;

const MINUTE_W: f32 = 4.0;

const GUIDE_ROW_H: f32 = 60.0;

const GUIDE_HEAD_H: f32 = 28.0;

const GUIDE_NAME_W: f32 = 200.0;

/// Id of the list entry "all channels".
const ALL: &str = "";

#[derive(Debug, Clone)]
pub enum Message {
    Loaded(Box<Result<Vec<LiveChannel>, ApiError>>),
    GuideLoaded(DateTime<Utc>, Box<Result<Vec<GuideRow>, ApiError>>),
    /// What is on now, asked for again while the page is open.
    Refresh,
    ShowGuide(bool),
    /// Pages the guide by hours.
    Shift(i64),
    Group(Option<String>),
    More,
    /// A programme picked in the guide.
    Pick(LiveKey, LiveProgram),
    Watch(LiveKey),
}

#[derive(Debug, Clone)]
pub(super) struct LiveState {
    pub channels: Load<Vec<LiveChannel>>,
    group: Option<String>,
    shown: usize,
    guide_open: bool,
    /// Start of the guide's window.
    from: DateTime<Utc>,
    guide: Load<HashMap<LiveKey, Vec<LiveProgram>>>,
    picked: Option<(LiveKey, LiveProgram)>,
}

impl LiveState {
    pub fn new() -> Self {
        Self {
            channels: Load::Loading,
            group: None,
            shown: BATCH,
            guide_open: false,
            from: half_hour(Utc::now()),
            guide: Load::Loading,
            picked: None,
        }
    }

    /// The channels of the picked group.
    fn in_group<'a>(&self, channels: &'a [LiveChannel]) -> Vec<&'a LiveChannel> {
        channels
            .iter()
            .filter(|c| self.group.is_none() || c.group() == self.group.as_deref())
            .collect()
    }
}

/// The last full or half hour.
fn half_hour(at: DateTime<Utc>) -> DateTime<Utc> {
    at.duration_trunc(TimeDelta::minutes(30)).unwrap_or(at)
}

/// The groups in the order the channels name them.
fn groups(channels: &[LiveChannel]) -> Vec<&str> {
    let mut seen = std::collections::HashSet::new();
    channels
        .iter()
        .filter_map(LiveChannel::group)
        .filter(|g| seen.insert(*g))
        .collect()
}

/// Where the programmes lie in a window: minutes of nothing before each one
/// and its own length. Programmes that overlap are cut where the next starts
/// too early.
fn lay_out(
    programs: &[LiveProgram],
    from: DateTime<Utc>,
    minutes: i64,
) -> Vec<(i64, i64, &LiveProgram)> {
    let mut out = Vec::new();
    let mut at = 0;
    for program in programs {
        let (Some(start), Some(end)) = (moment(&program.starts_at), moment(&program.ends_at))
        else {
            continue;
        };
        let start = (start - from).num_minutes().max(at);
        let end = (end - from).num_minutes().min(minutes);
        if end <= start {
            continue;
        }
        out.push((start - at, end - start, program));
        at = end;
    }
    out
}

impl Browser {
    pub(super) fn load_live(&self) -> Task<super::Message> {
        let client = self.client.clone();
        Task::perform(async move { client.live_channels().await }, |r| {
            super::Message::Live(Message::Loaded(Box::new(r)))
        })
    }

    fn load_guide(&self, from: DateTime<Utc>) -> Task<super::Message> {
        let client = self.client.clone();
        Task::perform(
            async move {
                let start = from.format("%Y-%m-%dT%H:%M:%SZ").to_string();
                client.live_guide(&start, GUIDE_HOURS as u32).await
            },
            move |r| super::Message::Live(Message::GuideLoaded(from, Box::new(r))),
        )
    }

    pub(super) fn open_live(&mut self) -> Task<super::Message> {
        if matches!(self.page, Page::Live(_)) {
            return super::widgets::to_top();
        }
        let task = self.load_live();
        Task::batch([self.go(Page::Live(Box::new(LiveState::new()))), task])
    }

    /// Asks for the channels again, when their page is open.
    pub(crate) fn reload_live(&mut self) -> Task<super::Message> {
        let Page::Live(state) = &mut self.page else {
            return Task::none();
        };
        if !matches!(state.channels, Load::Ready(_)) {
            state.channels = Load::Loading;
        }
        let from = state.guide_open.then_some(state.from);
        if from.is_some() && !matches!(state.guide, Load::Ready(_)) {
            state.guide = Load::Loading;
        }
        let guide = from.map_or_else(Task::none, |from| self.load_guide(from));
        Task::batch([self.load_live(), guide])
    }

    pub(super) fn on_live(&mut self, message: Message) -> Task<super::Message> {
        if let Message::Loaded(result) = &message
            && let Ok(channels) = &**result
        {
            self.has_live = !channels.is_empty();
        }
        let Page::Live(state) = &mut self.page else {
            return Task::none();
        };
        match message {
            Message::Loaded(result) => match *result {
                Ok(channels) => {
                    if state.group.is_some() && state.in_group(&channels).is_empty() {
                        state.group = None;
                    }
                    state.channels = Load::Ready(channels);
                    Task::none()
                }
                // A failed refresh leaves what is there.
                Err(error) => {
                    if !matches!(state.channels, Load::Ready(_)) {
                        state.channels = Load::Failed(error_text(self.lang, &error));
                        return self.failed(error);
                    }
                    if error.status() == Some(401) {
                        return self.failed(error);
                    }
                    Task::none()
                }
            },
            Message::GuideLoaded(from, _) if from != state.from => Task::none(),
            Message::GuideLoaded(_, result) => {
                match *result {
                    Ok(rows) => {
                        let rows = rows.into_iter().map(|r| (r.channel, r.programs)).collect();
                        state.guide = Load::Ready(rows);
                    }
                    Err(error) => {
                        state.guide = Load::Failed(error_text(self.lang, &error));
                        return self.failed(error);
                    }
                }
                Task::none()
            }
            Message::Refresh => self.load_live(),
            Message::ShowGuide(open) => {
                state.guide_open = open;
                state.shown = BATCH;
                let from = half_hour(Utc::now());
                if !open || (matches!(state.guide, Load::Ready(_)) && state.from == from) {
                    return Task::none();
                }
                self.show_guide_from(from)
            }
            Message::Shift(hours) => {
                let first = half_hour(Utc::now());
                let last = first + TimeDelta::hours(GUIDE_AHEAD - GUIDE_HOURS);
                let from = (state.from + TimeDelta::hours(hours)).clamp(first, last);
                if from == state.from {
                    return Task::none();
                }
                self.show_guide_from(from)
            }
            Message::Group(group) => {
                state.group = group;
                state.shown = BATCH;
                Task::none()
            }
            Message::More => {
                state.shown += BATCH;
                Task::none()
            }
            Message::Pick(key, program) => {
                state.picked = Some((key, program));
                Task::none()
            }
            Message::Watch(key) => {
                let Load::Ready(channels) = &state.channels else {
                    return Task::none();
                };
                // The channels of the group on the page are zapped through.
                let list: Vec<LiveChannel> =
                    state.in_group(channels).into_iter().cloned().collect();
                match list.iter().position(|c| c.key() == key) {
                    Some(index) => Task::done(super::Message::PlayLive(list, index)),
                    None => Task::none(),
                }
            }
        }
    }

    fn show_guide_from(&mut self, from: DateTime<Utc>) -> Task<super::Message> {
        if let Page::Live(state) = &mut self.page {
            state.from = from;
            state.guide = Load::Loading;
            state.picked = None;
        }
        self.load_guide(from)
    }

    // ---- view --------------------------------------------------------------

    pub(super) fn live_view<'a>(&'a self, state: &'a LiveState) -> Element<'a, super::Message> {
        let channels = match &state.channels {
            Load::Loading => return self.loading(),
            Load::Failed(e) => return self.failure(e),
            Load::Ready(list) => list,
        };
        let live = |m: Message| super::Message::Live(m);
        let mut page = column![
            row![
                widget::page_title(self.t("live.title")),
                Space::new().width(Length::Fill),
                chip(
                    self.t("live.channels"),
                    !state.guide_open,
                    live(Message::ShowGuide(false))
                ),
                chip(
                    self.t("live.guide"),
                    state.guide_open,
                    live(Message::ShowGuide(true))
                ),
            ]
            .spacing(gap::S2)
            .align_y(Alignment::Center),
        ]
        .spacing(gap::S6);
        if channels.is_empty() {
            page = page.push(widget::muted(self.t("live.empty")));
            return self.page_padded(page);
        }
        if let Some(groups) = self.group_picker(state, &groups(channels)) {
            page = page.push(groups);
        }
        let list = state.in_group(channels);
        let more = list.len() > state.shown;
        let list = &list[..list.len().min(state.shown)];
        page = page.push(if state.guide_open {
            self.guide_view(state, list)
        } else {
            Row::with_children(list.iter().map(|c| self.channel_card(c)))
                .spacing(gap::S3)
                .wrap()
                .vertical_spacing(gap::S4)
                .into()
        });
        if more {
            page = page.push(
                container(
                    widget::secondary_button(self.t("live.more")).on_press(live(Message::More)),
                )
                .center_x(Length::Fill),
            );
        }
        self.page_padded(page)
    }

    fn group_picker<'a>(
        &self,
        state: &LiveState,
        groups: &[&str],
    ) -> Option<Element<'a, super::Message>> {
        if groups.len() < 2 {
            return None;
        }
        let pick = |group: Option<String>| super::Message::Live(Message::Group(group));
        let all = self.t("live.all");
        if groups.len() > CHIPS {
            let choice = |id: &str, label: &str| Choice {
                id: id.to_owned(),
                label: label.to_owned(),
            };
            let mut choices = vec![choice(ALL, all)];
            choices.extend(groups.iter().map(|g| choice(g, g)));
            let current = state.group.as_deref().unwrap_or(ALL);
            let selected = choices.iter().find(|c| c.id == current).cloned();
            return Some(
                pick_list(choices, selected, move |c: Choice| {
                    pick((c.id != ALL).then_some(c.id))
                })
                .text_size(font::SM)
                .padding(Padding::from([gap::S1_5, gap::S3]))
                .style(style::pick_list)
                .into(),
            );
        }
        let mut chips = vec![chip(all, state.group.is_none(), pick(None))];
        chips.extend(groups.iter().map(|g| {
            let on = state.group.as_deref() == Some(*g);
            chip(g, on, pick(Some((*g).to_owned())))
        }));
        Some(
            Row::with_children(chips)
                .spacing(gap::S2)
                .wrap()
                .vertical_spacing(gap::S2)
                .into(),
        )
    }

    fn channel_card<'a>(&'a self, channel: &'a LiveChannel) -> Element<'a, super::Message> {
        let now = Utc::now();
        let (on, next) = on_air(channel, now);
        let line = |value: String, size: f32, tint| {
            text(value)
                .size(size)
                .color(tint)
                .wrapping(text::Wrapping::None)
        };
        let mut art: Stack<'_, super::Message> = stack![
            container(self.channel_logo(channel, CARD_W - 64.0, CARD_H - 56.0))
                .center_x(Length::Fixed(CARD_W))
                .center_y(Length::Fixed(CARD_H))
                .style(style::container_placeholder)
        ];
        if let Some(done) = on.and_then(|p| progress(p, now)) {
            art = art.push(
                container(progress_bar(done, CARD_W - 2.0 * gap::S2))
                    .padding(gap::S2)
                    .align_bottom(Length::Fixed(CARD_H)),
            );
        }
        let mut caption = column![line(channel.label(), font::SM, color::TEXT_PRIMARY)]
            .spacing(2)
            .width(Length::Fixed(CARD_W))
            .clip(true);
        caption = caption.push(match on {
            Some(p) => line(
                format!("{}: {}", self.t("live.now"), p.title),
                font::XS,
                color::TEXT_MUTED,
            ),
            None => line(
                self.t("live.no_program").to_owned(),
                font::XS,
                color::TEXT_MUTED,
            ),
        });
        // Always there, so the cards of a row are equally high.
        let next = next
            .and_then(|p| Some(next_line(self.lang, moment(&p.starts_at)?, &p.title)))
            .unwrap_or_default();
        caption = caption.push(line(next, font::XS, color::TEXT_SUBTLE));
        button(column![art, caption].spacing(gap::S1_5))
            .padding(4)
            .style(style::button_card)
            .on_press(super::Message::Live(Message::Watch(channel.key())))
            .into()
    }

    /// The logo, or the name when there is none.
    fn channel_logo<'a>(
        &self,
        channel: &LiveChannel,
        width: f32,
        height: f32,
    ) -> Element<'a, super::Message> {
        let name = text(channel.name.clone())
            .size(font::BASE)
            .color(color::TEXT_BODY)
            .align_x(iced::alignment::Horizontal::Center);
        let Some(path) = channel.logo() else {
            return container(name).max_width(width).into();
        };
        match self.images.get(&path) {
            Some(picture) => image(picture.handle.clone())
                .content_fit(ContentFit::Contain)
                .width(Length::Fixed(width))
                .height(Length::Fixed(height))
                .into(),
            None => sensor(container(name).max_width(width))
                .key((path.clone(), self.images.retry_due(&path)))
                .anticipate(LOAD_AHEAD)
                .on_show(move |_| super::Message::ImageWanted(path.clone(), Shape::Logo))
                .into(),
        }
    }

    fn guide_view<'a>(
        &'a self,
        state: &'a LiveState,
        channels: &[&'a LiveChannel],
    ) -> Element<'a, super::Message> {
        let live = |m: Message| super::Message::Live(m);
        let until = state.from + TimeDelta::hours(GUIDE_HOURS);
        let first = half_hour(Utc::now());
        let step = |glyph: Icon, hours: i64, on: bool| {
            widget::icon_button(glyph).on_press_maybe(on.then(|| live(Message::Shift(hours))))
        };
        let header = row![
            step(Icon::ChevronLeft, -GUIDE_HOURS, state.from > first),
            text(format!(
                "{}, {}–{}",
                state.from.with_timezone(&chrono::Local).format("%d.%m"),
                clock(state.from),
                clock(until)
            ))
            .size(font::SM)
            .color(color::TEXT_BODY),
            step(
                Icon::ChevronRight,
                GUIDE_HOURS,
                until < first + TimeDelta::hours(GUIDE_AHEAD)
            ),
        ]
        .spacing(gap::S2)
        .align_y(Alignment::Center);
        let rows = match &state.guide {
            Load::Loading => return column![header, self.loading()].spacing(gap::S4).into(),
            Load::Failed(e) => return column![header, self.failure(e)].spacing(gap::S4).into(),
            Load::Ready(rows) => rows,
        };

        let names = channels.iter().map(|c| {
            button(
                text(c.label())
                    .size(font::SM)
                    .color(color::TEXT_PRIMARY)
                    .wrapping(text::Wrapping::None),
            )
            .width(Length::Fill)
            .height(Length::Fixed(GUIDE_ROW_H))
            .clip(true)
            .padding(Padding::from([gap::S4, gap::S2]))
            .style(style::button_row(false))
            .on_press(live(Message::Watch(c.key())))
            .into()
        });
        let names = Column::new()
            .push(Space::new().height(Length::Fixed(GUIDE_HEAD_H)))
            .extend(names)
            .spacing(gap::S1)
            .width(Length::Fixed(GUIDE_NAME_W));

        let hours = Row::with_children((0..GUIDE_HOURS * 2).map(|half| {
            container(
                text(clock(state.from + TimeDelta::minutes(30 * half)))
                    .size(font::XS)
                    .color(color::TEXT_MUTED),
            )
            .width(Length::Fixed(30.0 * MINUTE_W))
            .height(Length::Fixed(GUIDE_HEAD_H))
            .into()
        }));
        let lines = channels
            .iter()
            .map(|c| self.guide_line(state, c, rows.get(&c.key())));
        let times = scrollable(
            Column::new()
                .push(hours)
                .extend(lines)
                .spacing(gap::S1)
                // Room for the scroll bar under the last line.
                .padding(Padding::ZERO.bottom(gap::S3)),
        )
        .direction(scrollable::Direction::Horizontal(widget::thin_scrollbar()))
        .style(style::scrollable)
        .width(Length::Fill);

        let mut view = column![header].spacing(gap::S4);
        if let Some((key, program)) = &state.picked
            && let Some(channel) = channels.iter().find(|c| c.key() == *key)
        {
            view = view.push(self.picked_view(channel, program));
        }
        view.push(row![names, times].spacing(gap::S2)).into()
    }

    fn guide_line<'a>(
        &self,
        state: &LiveState,
        channel: &LiveChannel,
        programs: Option<&'a Vec<LiveProgram>>,
    ) -> Element<'a, super::Message> {
        let now = Utc::now();
        let minutes = GUIDE_HOURS * 60;
        let blocks = lay_out(
            programs.map(Vec::as_slice).unwrap_or_default(),
            state.from,
            minutes,
        );
        if blocks.is_empty() {
            return container(widget::muted(self.t("live.no_program")))
                .padding(Padding::from([gap::S4, gap::S2]))
                .width(Length::Fixed(minutes as f32 * MINUTE_W))
                .height(Length::Fixed(GUIDE_ROW_H))
                .into();
        }
        let mut line = Row::new().height(Length::Fixed(GUIDE_ROW_H));
        for (before, length, program) in blocks {
            if before > 0 {
                line = line.push(Space::new().width(Length::Fixed(before as f32 * MINUTE_W)));
            }
            let on = progress(program, now).is_some();
            let small = |value: String, size: f32, tint| {
                text(value)
                    .size(size)
                    .color(tint)
                    .wrapping(text::Wrapping::None)
            };
            line = line.push(
                container(
                    button(
                        column![
                            small(program.title.clone(), font::SM, color::TEXT_PRIMARY),
                            small(
                                clock_range(program).unwrap_or_default(),
                                font::XS,
                                color::TEXT_MUTED
                            ),
                        ]
                        .spacing(2),
                    )
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .clip(true)
                    .padding(Padding::from([gap::S2, gap::S2]))
                    .style(style::button_tile(on))
                    .on_press(super::Message::Live(Message::Pick(
                        channel.key(),
                        program.clone(),
                    ))),
                )
                .padding(Padding::ZERO.right(2.0))
                .width(Length::Fixed(length as f32 * MINUTE_W)),
            );
        }
        line.into()
    }

    /// The programme picked in the guide, with what it is about.
    fn picked_view<'a>(
        &self,
        channel: &LiveChannel,
        program: &'a LiveProgram,
    ) -> Element<'a, super::Message> {
        let mut about = column![
            text(program.title.as_str())
                .size(font::LG)
                .font(widget::semibold())
                .color(color::TEXT_STRONG),
            text(format!(
                "{} · {}",
                channel.label(),
                clock_range(program).unwrap_or_default()
            ))
            .size(font::SM)
            .color(color::TEXT_MUTED),
        ]
        .spacing(gap::S1)
        .width(Length::Fill);
        let extra = [&program.subtitle, &program.description];
        for value in extra.into_iter().flatten().filter(|v| !v.is_empty()) {
            about = about.push(text(value.as_str()).size(font::SM).color(color::TEXT_BODY));
        }
        container(
            row![
                about,
                widget::primary_button(self.t("live.watch"))
                    .on_press(super::Message::Live(Message::Watch(channel.key()))),
            ]
            .spacing(gap::S4)
            .align_y(Alignment::Center),
        )
        .padding(gap::S4)
        .width(Length::Fill)
        .style(style::container_card)
        .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn program(title: &str, start: &str, end: &str) -> LiveProgram {
        LiveProgram {
            title: title.into(),
            starts_at: format!("2026-12-22T{start}:00Z"),
            ends_at: format!("2026-12-22T{end}:00Z"),
            ..LiveProgram::default()
        }
    }

    #[test]
    fn programmes_lie_where_they_are_on() {
        let from = moment("2026-12-22T10:00:00Z").unwrap();
        let programs = [
            program("over", "08:00", "10:00"),
            program("running", "09:30", "10:30"),
            program("overlapping", "10:15", "11:00"),
            program("after a gap", "11:30", "17:30"),
            LiveProgram::default(),
        ];
        let laid: Vec<_> = lay_out(&programs, from, 360)
            .into_iter()
            .map(|(before, length, p)| (before, length, p.title.as_str()))
            .collect();
        assert_eq!(
            laid,
            [
                (0, 30, "running"),
                (0, 30, "overlapping"),
                (30, 270, "after a gap")
            ]
        );
    }

    #[test]
    fn groups_keep_their_order() {
        let of = |group: &str| LiveChannel {
            group_title: Some(group.into()),
            ..LiveChannel::default()
        };
        let list = [of("News"), of("Kids"), of(" "), of("News")];
        assert_eq!(groups(&list), ["News", "Kids"]);
        let mut state = LiveState::new();
        assert_eq!(state.in_group(&list).len(), 4);
        state.group = Some("News".into());
        assert_eq!(state.in_group(&list).len(), 2);
    }

    #[test]
    fn the_guide_starts_at_a_half_hour() {
        let at = moment("2026-12-22T10:44:59Z").unwrap();
        assert_eq!(half_hour(at), moment("2026-12-22T10:30:00Z").unwrap());
    }
}
