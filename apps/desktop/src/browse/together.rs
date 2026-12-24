//! "Watch with others": opening a room for a title, and joining one by its
//! code (web `WatchTogetherModal` and `/together`).

use iced::widget::{
    column, container, mouse_area, opaque, operation, row, stack, text, text_input,
};
use iced::{Alignment, Element, Length, Padding, Task};

use lisek_core::together::{Room, normalize_code};
use lisek_core::{ApiError, ErrorKind};
use lisek_ui::theme::tokens::{color, space as gap, text as font};
use lisek_ui::{style, widget};

use super::widgets::error_text;
use super::{Browser, Load};
use crate::i18n::tr;
use crate::watch::PlayRequest;

/// Id of the field for the code.
const CODE_INPUT: &str = "together-code";

#[derive(Debug, Clone)]
pub enum Message {
    /// Opens a room for this title.
    Open(Box<PlayRequest>),
    Opened(Box<Result<String, ApiError>>),
    CopyLink,
    Start,
    /// Asks for the code of a room.
    AskCode,
    Typed(String),
    Join,
    Found(Box<Result<Room, ApiError>>),
    Close,
}

#[derive(Debug)]
pub(super) enum Dialog {
    Share {
        request: Box<PlayRequest>,
        code: Load<String>,
        copied: bool,
    },
    Join {
        typed: String,
        busy: bool,
        error: Option<String>,
    },
}

impl Browser {
    pub(super) fn load_can_share(&self) -> Task<super::Message> {
        let client = self.client.clone();
        Task::perform(
            async move { client.has_feature(lisek_core::together::FEATURE).await },
            super::Message::CanShare,
        )
    }

    pub(super) fn on_together(&mut self, message: Message) -> Task<super::Message> {
        let lang = self.lang;
        match message {
            Message::Open(request) => {
                let (client, item) = (self.client.clone(), request.item_id.clone());
                self.dialog = Some(Dialog::Share {
                    request,
                    code: Load::Loading,
                    copied: false,
                });
                return Task::perform(async move { client.open_room(&item, 0.0).await }, |r| {
                    super::Message::Together(Message::Opened(Box::new(r)))
                });
            }
            Message::Opened(result) => {
                let lost = lost_session(&result);
                if let Some(Dialog::Share { code, .. }) = &mut self.dialog {
                    *code = match *result {
                        Ok(value) => Load::Ready(value),
                        Err(ApiError::Http { code: Some(c), .. }) if c == "too_many_rooms" => {
                            Load::Failed(tr(lang, "together.too_many").to_owned())
                        }
                        Err(error) => Load::Failed(error_text(lang, &error)),
                    };
                }
                return self.leave_if(lost);
            }
            Message::CopyLink => {
                if let Some(Dialog::Share {
                    code: Load::Ready(code),
                    copied,
                    ..
                }) = &mut self.dialog
                {
                    *copied = true;
                    return iced::clipboard::write(self.client.room_link(code));
                }
            }
            Message::Start => {
                if let Some(Dialog::Share {
                    request,
                    code: Load::Ready(code),
                    ..
                }) = self.dialog.take()
                {
                    let request = PlayRequest {
                        room: Some(code),
                        start_at: Some(0.0),
                        ..*request
                    };
                    return Task::done(super::Message::Play(request));
                }
            }
            Message::AskCode => {
                self.dialog = Some(Dialog::Join {
                    typed: String::new(),
                    busy: false,
                    error: None,
                });
                return operation::focus(CODE_INPUT);
            }
            Message::Typed(value) => {
                if let Some(Dialog::Join { typed, error, .. }) = &mut self.dialog {
                    *typed = value;
                    *error = None;
                }
            }
            Message::Join => {
                let client = self.client.clone();
                let Some(Dialog::Join { typed, busy, error }) = &mut self.dialog else {
                    return Task::none();
                };
                if *busy {
                    return Task::none();
                }
                let Some(code) = normalize_code(typed) else {
                    *error = Some(tr(lang, "together.wrong_code").to_owned());
                    return Task::none();
                };
                *busy = true;
                *error = None;
                return Task::perform(async move { client.room(&code).await }, |r| {
                    super::Message::Together(Message::Found(Box::new(r)))
                });
            }
            Message::Found(result) => {
                let lost = lost_session(&result);
                let Some(Dialog::Join { busy, error, .. }) = &mut self.dialog else {
                    return Task::none();
                };
                *busy = false;
                match *result {
                    Ok(room) => {
                        self.dialog = None;
                        return Task::done(super::Message::Play(PlayRequest {
                            item_id: room.item_id,
                            title: room.title,
                            start_at: Some(room.position.max(0.0)),
                            room: Some(room.code),
                            ..PlayRequest::default()
                        }));
                    }
                    Err(e) if e.kind() == ErrorKind::NotFound => {
                        *error = Some(tr(lang, "together.not_found").to_owned());
                    }
                    Err(e) => *error = Some(error_text(lang, &e)),
                }
                return self.leave_if(lost);
            }
            Message::Close => self.dialog = None,
        }
        Task::none()
    }

    fn leave_if(&mut self, lost: bool) -> Task<super::Message> {
        if !lost {
            return Task::none();
        }
        self.dialog = None;
        Task::done(super::Message::SessionLost)
    }

    pub(super) fn dialog_view<'a>(&'a self, dialog: &'a Dialog) -> Element<'a, super::Message> {
        let send = |m: Message| super::Message::Together(m);
        let mut body = column![widget::section_title(self.t("together.title"))].spacing(gap::S4);
        let close =
            widget::secondary_button(self.t("common.cancel")).on_press(send(Message::Close));
        let action = match dialog {
            Dialog::Share {
                request,
                code,
                copied,
            } => {
                body = body.push(widget::muted(request.title.as_str()));
                body = match code {
                    Load::Loading => body.push(widget::muted(self.t("together.opening"))),
                    Load::Failed(error) => {
                        body.push(text(error.as_str()).size(font::SM).color(color::ERROR))
                    }
                    Load::Ready(code) => body
                        .push(note(self.t("together.share")))
                        .push(
                            container(
                                text(code.as_str())
                                    .size(font::XL4)
                                    .font(widget::semibold())
                                    .color(color::GOLD),
                            )
                            .center_x(Length::Fill),
                        )
                        .push(
                            row![
                                container(
                                    text(self.client.room_link(code))
                                        .size(font::SM)
                                        .color(color::TEXT_BODY)
                                )
                                .width(Length::Fill),
                                widget::secondary_button(self.t(if *copied {
                                    "together.copied"
                                } else {
                                    "together.copy"
                                }))
                                .on_press(send(Message::CopyLink)),
                            ]
                            .spacing(gap::S3)
                            .align_y(Alignment::Center),
                        )
                        .push(note(self.t("together.how"))),
                };
                widget::primary_button(self.t("together.start"))
                    .on_press_maybe(code.ready().map(|_| send(Message::Start)))
            }
            Dialog::Join { typed, busy, error } => {
                body = body.push(note(self.t("together.ask_code"))).push(
                    text_input(self.t("together.code"), typed)
                        .id(CODE_INPUT)
                        .on_input(|v| super::Message::Together(Message::Typed(v)))
                        .on_submit(send(Message::Join))
                        .padding(Padding::from([gap::S3, gap::S4]))
                        .size(font::LG)
                        .style(style::input),
                );
                if let Some(error) = error {
                    body = body.push(text(error.as_str()).size(font::SM).color(color::ERROR));
                }
                widget::primary_button(self.t(if *busy {
                    "together.joining"
                } else {
                    "together.join"
                }))
                .on_press_maybe((!busy).then(|| send(Message::Join)))
            }
        };
        body = body.push(container(row![close, action].spacing(gap::S2)).align_right(Length::Fill));
        let card = container(body)
            .padding(gap::S6)
            .max_width(520)
            .style(style::container_card);
        opaque(stack![
            mouse_area(
                container(text(""))
                    .width(Length::Fill)
                    .height(Length::Fill)
                    .style(|_| container::Style {
                        background: Some(color::REMOTE_SCRIM.into()),
                        ..container::Style::default()
                    })
            )
            .on_press(send(Message::Close)),
            container(opaque(card))
                .center(Length::Fill)
                .padding(gap::S8),
        ])
    }
}

fn note<'a>(value: &'a str) -> Element<'a, super::Message> {
    text(value).size(font::SM).color(color::TEXT_BODY).into()
}

fn lost_session<T>(result: &Result<T, ApiError>) -> bool {
    matches!(result, Err(error) if error.kind() == ErrorKind::SessionExpired)
}
