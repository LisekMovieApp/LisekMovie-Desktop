//! Remote control from the administrator's panel: carries the commands out
//! and shows the administrator's messages over everything.

use std::hash::{Hash, Hasher};
use std::time::Duration;

use iced::futures::{SinkExt, Stream};
use iced::keyboard::Key;
use iced::keyboard::key::Named;
use iced::widget::{column, container, opaque, scrollable, text};
use iced::{Alignment, Element, Length, Subscription, Task, keyboard, window};

use lisek_core::remote::{self, Command, Event, Notice, Outcome, Refusal, State};
use lisek_ui::theme::tokens::{color, space as gap, text as font};
use lisek_ui::{style, widget};

use super::helpers::sleep;
use super::{App, Message, Screen};
use crate::{browse, media};

/// A message on the screen.
#[derive(Debug)]
pub(super) struct Shown {
    /// Tells its own timer from the one of an earlier message.
    number: u64,
    notice: Notice,
    /// The video was paused for it and goes on afterwards.
    resume: bool,
}

/// The signed-in session to listen for.
struct Listener {
    server_id: String,
    client: lisek_core::ApiClient,
}

impl Hash for Listener {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.server_id.hash(state);
        self.client.address().as_str().hash(state);
    }
}

fn listen(listener: &Listener) -> impl Stream<Item = Event> + use<> {
    let client = listener.client.clone();
    iced::stream::channel(8, async move |mut out| {
        let (events, mut received) = tokio::sync::mpsc::channel(8);
        let forward = async {
            while let Some(event) = received.recv().await {
                if out.send(event).await.is_err() {
                    break;
                }
            }
        };
        iced::futures::join!(remote::listen(client, "desktop", events), forward);
    })
}

impl App {
    /// The socket stays open while signed in, whatever the screen.
    pub(super) fn remote_subscription(&self) -> Option<Subscription<Message>> {
        let browser = self.browser()?;
        let listener = Listener {
            server_id: browser.server_id.clone(),
            client: browser.client(),
        };
        Some(Subscription::run_with(listener, listen).map(Message::Remote))
    }

    pub(super) fn on_remote(&mut self, event: Event) -> Task<Message> {
        match event {
            Event::SignedOut => self.on_signed_out(),
            Event::Command(request) => {
                let (outcome, task) = self.carry_out(request.command.clone());
                request.answer(outcome);
                task
            }
        }
    }

    /// The administrator ended this session.
    fn on_signed_out(&mut self) -> Task<Message> {
        if matches!(self.screen, Screen::Watch(_)) {
            return self.on_watch(crate::watch::Message::SessionLost);
        }
        if matches!(self.screen, Screen::Live(_)) {
            return self.on_live(crate::live::Message::SessionLost);
        }
        let leave = self.leave_reader();
        Task::batch([
            leave,
            Task::done(Message::Browse(browse::Message::SessionLost)),
        ])
    }

    fn carry_out(&mut self, command: Command) -> (Outcome, Task<Message>) {
        match command {
            Command::Pause => self.control(media::Command::Pause, State::Paused),
            Command::Resume => self.control(media::Command::Play, State::Playing),
            // A channel is watched as it is on air.
            Command::Seek(_) if matches!(self.screen, Screen::Live(_)) => {
                (Err(Refusal::Unsupported), Task::none())
            }
            Command::Seek(seconds) => {
                let state = match self.playing() {
                    Some(true) => State::Playing,
                    _ => State::Paused,
                };
                self.control(media::Command::SeekBy(seconds as f64), state)
            }
            Command::Stop(note) => {
                if self.playing().is_none() {
                    return (Err(Refusal::NothingPlaying), Task::none());
                }
                let stop = if self.in_player() {
                    self.close_player()
                } else {
                    Task::batch([self.stop_book(), self.stop_audio()])
                };
                (Ok(State::Stopped), Task::batch([stop, self.show(note)]))
            }
            Command::GotoHome(note) => {
                let pause = match self.playing() {
                    Some(true) if !self.in_player() => self.on_media(media::Command::Pause),
                    _ => Task::none(),
                };
                let leave = match self.screen {
                    Screen::Watch(_) | Screen::Live(_) => self.close_player(),
                    _ => self.leave_reader(),
                };
                let home = self.on_browse(browse::Message::Home);
                if !matches!(self.screen, Screen::Browse(_)) {
                    return (Err(Refusal::Failed), Task::batch([pause, leave, home]));
                }
                let show = self.show(note);
                (Ok(State::Home), Task::batch([pause, leave, home, show]))
            }
            Command::Message(notice) => (Ok(State::Shown), self.show(Some(notice))),
            Command::Reload => {
                // The page under a video or a book is loaded again as well;
                // what plays goes on.
                let task = match self.browser_mut() {
                    Some(browser) => browser.update(browse::Message::Retry).map(Message::Browse),
                    None => return (Err(Refusal::Failed), Task::none()),
                };
                (Ok(State::Reloading), task)
            }
        }
    }

    /// `None` when nothing plays, else whether it plays or is paused.
    fn playing(&self) -> Option<bool> {
        if let Screen::Watch(watch) = &self.screen
            && !watch.has_picture()
        {
            return None;
        }
        if let Screen::Live(live) = &self.screen
            && !live.is_on()
        {
            return None;
        }
        self.now_playing().map(|now| now.playing)
    }

    fn control(&mut self, command: media::Command, after: State) -> (Outcome, Task<Message>) {
        if self.playing().is_none() {
            return (Err(Refusal::NothingPlaying), Task::none());
        }
        (Ok(after), self.on_media(command))
    }

    /// Closes the reader (it saves the place first).
    fn leave_reader(&mut self) -> Task<Message> {
        if matches!(self.screen, Screen::Read(_)) {
            self.on_reader(crate::reader::Message::Close)
        } else {
            Task::none()
        }
    }

    // ---- messages ----------------------------------------------------------

    fn show(&mut self, notice: Option<Notice>) -> Task<Message> {
        let Some(notice) = notice else {
            return Task::none();
        };
        let mut tasks = Vec::new();
        // A message in place of another: the video still waits for the last.
        let mut resume = self.remote_notice.take().is_some_and(|s| s.resume);
        if notice.pause_video && self.in_player() && self.playing() == Some(true) {
            tasks.push(self.on_media(media::Command::Pause));
            resume = true;
        }
        self.remote_notices += 1;
        let number = self.remote_notices;
        if notice.seconds > 0 {
            let wait = Duration::from_secs(notice.seconds.into());
            tasks.push(Task::perform(sleep(wait), move |()| {
                Message::RemoteNoticeOver(number)
            }));
        }
        // Enter belongs to the message now, not to a field under it.
        tasks.push(iced::widget::operation::focus(NOTICE));
        tasks.push(window::latest().and_then(|id| {
            window::request_user_attention(id, Some(window::UserAttention::Informational))
        }));
        self.remote_notice = Some(Shown {
            number,
            notice,
            resume,
        });
        Task::batch(tasks)
    }

    /// Closes the message; `number` when its own time is over.
    pub(super) fn close_notice(&mut self, number: Option<u64>) -> Task<Message> {
        let wanted = |shown: &Shown| number.is_none_or(|n| n == shown.number);
        if !self.remote_notice.as_ref().is_some_and(wanted) {
            return Task::none();
        }
        let resume = self.remote_notice.take().is_some_and(|s| s.resume);
        if resume && self.in_player() {
            return self.on_media(media::Command::Play);
        }
        Task::none()
    }

    /// Keys while a message is shown: OK and Back close it, the rest is not
    /// passed on.
    pub(super) fn on_notice_key(&mut self, event: &keyboard::Event) -> Task<Message> {
        match event {
            keyboard::Event::KeyPressed {
                key: Key::Named(Named::Enter | Named::Escape | Named::Space | Named::BrowserBack),
                repeat: false,
                ..
            } => self.close_notice(None),
            _ => Task::none(),
        }
    }

    pub(super) fn notice_view(&self) -> Option<Element<'_, Message>> {
        let notice = &self.remote_notice.as_ref()?.notice;
        let accent = if notice.warning {
            color::WARNING
        } else {
            color::GOLD
        };
        let title = if notice.title.is_empty() {
            self.t(if notice.warning {
                "remote.warning"
            } else {
                "remote.message"
            })
        } else {
            notice.title.as_str()
        };
        let card = column![
            widget::page_title(title).color(accent).center(),
            container(scrollable(
                text(notice.text.as_str()).size(font::XL).center()
            ))
            .max_height(self.height * 0.5),
            widget::primary_button(self.t("remote.ok")).on_press(Message::CloseRemoteNotice),
        ]
        .spacing(gap::S6)
        .align_x(Alignment::Center);
        Some(opaque(
            container(
                container(card)
                    .padding(gap::S8)
                    .max_width(720)
                    .style(style::container_card),
            )
            .center(Length::Fill)
            .padding(gap::S8)
            .style(|_| container::Style {
                background: Some(color::REMOTE_SCRIM.into()),
                ..container::Style::default()
            }),
        ))
    }
}

/// No widget has this name: focusing it takes the focus from the others.
const NOTICE: &str = "remote-notice";
