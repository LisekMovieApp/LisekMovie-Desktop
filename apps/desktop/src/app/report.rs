//! "Report a problem" in Settings: a bug report sent to the server
//! (`POST /api/reports`), shown only when the server has the `bug_reports`
//! feature. See `proposals/BUG_REPORTS.md`.

use iced::widget::{Row, button, column, row, text, text_editor, toggler};
use iced::{Alignment, Element, Length, Padding, Task};

use lisek_core::reports::{self, BugReport, ReportCategory, Screenshot};
use lisek_core::{ApiError, ErrorKind, ReportCreated};
use lisek_ui::theme::tokens::{color, space as gap, text as font};
use lisek_ui::{Icon, style, widget};

use super::{App, Message, api_error_text};

/// The report form.
#[derive(Debug)]
pub(super) struct ReportState {
    /// Whether the server takes reports, and which server that was
    /// (`None` until asked).
    available: Option<(String, bool)>,
    /// The server known to have games on its web page.
    pub(super) games: Option<String>,
    /// The form is open (the card shows only a button before).
    open: bool,
    description: text_editor::Content,
    category: ReportCategory,
    attach_log: bool,
    screenshot: Option<Screenshot>,
    busy: bool,
    sent: bool,
    error: Option<String>,
}

impl Default for ReportState {
    fn default() -> Self {
        Self {
            available: None,
            games: None,
            open: false,
            description: text_editor::Content::new(),
            category: ReportCategory::Other,
            attach_log: true,
            screenshot: None,
            busy: false,
            sent: false,
            error: None,
        }
    }
}

/// Messages of the report form.
#[derive(Debug, Clone)]
pub enum ReportMessage {
    /// The server's features (asked when Settings opens).
    Features(String, Vec<String>),
    Open,
    Close,
    Edit(text_editor::Action),
    Category(ReportCategory),
    AttachLog(bool),
    PickPicture,
    /// The chosen picture, `None` when cancelled, or an i18n key.
    Picked(Result<Option<Screenshot>, &'static str>),
    RemovePicture,
    Send,
    Sent(Box<Result<ReportCreated, ApiError>>),
}

impl App {
    /// Asks the server once whether it takes reports.
    pub(super) fn ask_report_feature(&self) -> Task<Message> {
        let Some(browser) = self.browser() else {
            return Task::none();
        };
        if self
            .report
            .available
            .as_ref()
            .is_some_and(|(server, _)| *server == browser.server_id)
        {
            return Task::none();
        }
        let server = browser.server_id.clone();
        let client = browser.client();
        Task::perform(async move { client.features().await }, move |features| {
            Message::Report(ReportMessage::Features(server.clone(), features))
        })
    }

    pub(super) fn on_report(&mut self, message: ReportMessage) -> Task<Message> {
        let state = &mut self.report;
        match message {
            ReportMessage::Features(server, features) => {
                // Games are older than `image_variants` and have no feature of their own.
                state.games = features
                    .iter()
                    .any(|f| f == "image_variants")
                    .then(|| server.clone());
                state.available = Some((server, features.iter().any(|f| f == reports::FEATURE)));
            }
            ReportMessage::Open => {
                state.open = true;
                state.sent = false;
                state.error = None;
            }
            ReportMessage::Close => {
                // The text stays until it is sent.
                state.open = false;
                state.sent = false;
            }
            ReportMessage::Edit(action) => {
                state.description.perform(action);
                state.error = None;
            }
            ReportMessage::Category(category) => state.category = category,
            ReportMessage::AttachLog(on) => state.attach_log = on,
            ReportMessage::PickPicture => {
                if !state.busy {
                    return Task::perform(pick_picture(), |r| {
                        Message::Report(ReportMessage::Picked(r))
                    });
                }
            }
            ReportMessage::Picked(result) => match result {
                Ok(Some(shot)) => state.screenshot = Some(shot),
                Ok(None) => {}
                Err(key) => state.error = Some(super::tr(self.lang, key).to_owned()),
            },
            ReportMessage::RemovePicture => state.screenshot = None,
            ReportMessage::Send => return self.send_report(),
            ReportMessage::Sent(result) => {
                let state = &mut self.report;
                state.busy = false;
                match *result {
                    Ok(created) => {
                        tracing::info!(id = %created.id, "bug report sent");
                        state.description = text_editor::Content::new();
                        state.screenshot = None;
                        state.category = ReportCategory::Other;
                        state.sent = true;
                        state.open = false;
                    }
                    Err(error) => {
                        let line = if error.kind() == ErrorKind::RateLimited {
                            super::tr(self.lang, "report.rate_limited").to_owned()
                        } else {
                            api_error_text(self.lang, &error)
                        };
                        state.error = Some(line);
                    }
                }
            }
        }
        Task::none()
    }

    fn send_report(&mut self) -> Task<Message> {
        let description = self.report.description.text().trim().to_owned();
        if description.is_empty() {
            self.report.error = Some(self.t("report.empty").to_owned());
            return Task::none();
        }
        if description.chars().count() > reports::MAX_DESCRIPTION {
            self.report.error = Some(self.t("report.too_long").to_owned());
            return Task::none();
        }
        let Some(client) = self.browser().map(|b| b.client()) else {
            return Task::none();
        };
        if self.report.busy {
            return Task::none();
        }
        let info = self.client_info();
        let report = BugReport {
            description,
            category: self.report.category,
            app_version: Some(lisek_core::VERSION.to_owned()),
            platform: Some(format!("{} {}", info.platform, info.arch)),
            os_version: info.os_version.clone(),
            device: (!info.device.is_empty()).then(|| info.device.clone()),
            language: Some(
                match self.lang {
                    crate::i18n::Lang::Pl => "pl",
                    crate::i18n::Lang::En => "en",
                }
                .to_owned(),
            ),
            screen: Some("desktop".to_owned()),
            media_id: None,
            log: self
                .report
                .attach_log
                .then(|| reports::redact_log(&crate::log_buffer::snapshot())),
        };
        let screenshot = self.report.screenshot.clone();
        self.report.busy = true;
        self.report.error = None;
        Task::perform(
            async move { client.send_bug_report(&report, screenshot.as_ref()).await },
            |r| Message::Report(ReportMessage::Sent(Box::new(r))),
        )
    }

    /// Whether this server takes problem reports ("Report a problem" card).
    pub(super) fn reports_available(&self) -> bool {
        match (self.browser(), &self.report.available) {
            (Some(browser), Some((server, true))) => *server == browser.server_id,
            _ => false,
        }
    }

    /// The card body, `None` when the server does not take reports.
    pub(super) fn report_view(&self) -> Option<Element<'_, Message>> {
        if !self.reports_available() {
            return None;
        }
        let state = &self.report;
        let message = |m| Message::Report(m);
        let intro = widget::muted(self.t("report.intro"));
        if !state.open {
            let mut body = column![intro].spacing(gap::S3);
            if state.sent {
                body = body.push(
                    text(self.t("report.thanks"))
                        .size(font::SM)
                        .color(color::SUCCESS),
                );
            }
            body = body.push(
                widget::primary_button(self.t("report.open"))
                    .on_press(message(ReportMessage::Open)),
            );
            return Some(body.into());
        }

        let mut chips = Row::new().spacing(gap::S2);
        for category in ReportCategory::ALL {
            chips = chips.push(
                button(text(self.t(category_key(category))).size(font::SM))
                    .padding(Padding::from([gap::S1, gap::S3]))
                    .style(style::button_chip(category == state.category))
                    .on_press(message(ReportMessage::Category(category))),
            );
        }
        let editor = text_editor(&state.description)
            .placeholder(self.t("report.placeholder"))
            .height(Length::Fixed(160.0))
            .padding(gap::S3)
            .size(font::SM)
            .style(style::editor)
            .on_action(|a| Message::Report(ReportMessage::Edit(a)));

        let log_switch = row![
            text(self.t("report.attach_log"))
                .size(font::SM)
                .color(color::TEXT_BODY)
                .width(Length::Fill),
            toggler(state.attach_log).on_toggle(|on| Message::Report(ReportMessage::AttachLog(on))),
        ]
        .align_y(Alignment::Center);

        let picture: Element<'_, Message> = match &state.screenshot {
            None => widget::secondary_button(self.t("report.add_picture"))
                .on_press_maybe((!state.busy).then_some(message(ReportMessage::PickPicture)))
                .into(),
            Some(shot) => row![
                widget::icon(Icon::Check, 16.0, color::SUCCESS),
                text(format!(
                    "{} ({:.1} MB)",
                    self.t("report.picture_added"),
                    shot.bytes.len() as f64 / 1_048_576.0
                ))
                .size(font::SM)
                .color(color::TEXT_BODY),
                widget::secondary_button(self.t("report.remove_picture"))
                    .on_press_maybe((!state.busy).then_some(message(ReportMessage::RemovePicture))),
            ]
            .spacing(gap::S2)
            .align_y(Alignment::Center)
            .into(),
        };

        let send = widget::primary_button(if state.busy {
            self.t("report.sending")
        } else {
            self.t("report.send")
        })
        .on_press_maybe((!state.busy).then_some(message(ReportMessage::Send)));
        let cancel = widget::secondary_button(self.t("common.cancel"))
            .on_press_maybe((!state.busy).then_some(message(ReportMessage::Close)));

        let mut body = column![
            intro,
            column![
                text(self.t("report.category"))
                    .size(font::SM)
                    .color(color::TEXT_BODY),
                chips.wrap(),
            ]
            .spacing(gap::S2),
            editor,
            log_switch,
            widget::muted(self.t("report.privacy")),
            picture,
        ]
        .spacing(gap::S4);
        if let Some(error) = &state.error {
            body = body.push(text(error.clone()).size(font::SM).color(color::ERROR));
        }
        body = body.push(row![send, cancel].spacing(gap::S2));
        Some(body.into())
    }
}

fn category_key(category: ReportCategory) -> &'static str {
    match category {
        ReportCategory::Playback => "report.cat_playback",
        ReportCategory::Ui => "report.cat_ui",
        ReportCategory::Account => "report.cat_account",
        ReportCategory::Downloads => "report.cat_downloads",
        ReportCategory::Other => "report.cat_other",
    }
}

/// Lets the user choose a picture (system file dialog). Errors are i18n keys.
async fn pick_picture() -> Result<Option<Screenshot>, &'static str> {
    let Some(file) = rfd::AsyncFileDialog::new()
        .add_filter("Images", &["png", "jpg", "jpeg", "webp"])
        .pick_file()
        .await
    else {
        return Ok(None);
    };
    let bytes = file.read().await;
    if bytes.len() > reports::MAX_SCREENSHOT_BYTES {
        return Err("report.picture_too_large");
    }
    let content_type = reports::screenshot_type(&bytes).ok_or("report.picture_bad_type")?;
    Ok(Some(Screenshot {
        bytes,
        content_type: content_type.to_owned(),
    }))
}
