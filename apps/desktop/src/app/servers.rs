//! Saved servers, adding a server and its certificate warnings.

use iced::widget::{Column, button, column, container, row, space, text};
use iced::{Alignment, Element, Length, Task};

use lisek_core::tls::display_fingerprint;
use lisek_core::{ApiError, CertificateIssue, ConnectError, Security, ServerProbe};
use lisek_storage::ServerRecord;
use lisek_ui::theme::tokens::{color, size, space as gap, text as font};
use lisek_ui::{Icon, style, widget};

use super::helpers::{api_error_text, connect_error_text, error_box};
use super::{AddServerForm, App, CertContext, Message, Screen};
use crate::browse::Browser;
use crate::i18n::tr;
use crate::images::Images;

impl App {
    pub(super) fn submit_server(&mut self) -> Task<Message> {
        let lang = self.lang;
        let Some(services) = &self.services else {
            return Task::none();
        };
        let Screen::AddServer(form) = &mut self.screen else {
            return Task::none();
        };
        if form.busy {
            return Task::none();
        }
        if form.address.trim().is_empty() {
            form.error = Some(tr(lang, "servers.address_required").to_owned());
            return Task::none();
        }
        form.busy = true;
        form.error = None;
        let input = form.address.clone();
        let info = services.info.clone();
        Task::perform(
            async move { lisek_core::connect(&input, &info).await },
            |r| Message::Connected(Box::new(r)),
        )
    }

    pub(super) fn on_connected(
        &mut self,
        result: Result<ServerProbe, ConnectError>,
    ) -> Task<Message> {
        let lang = self.lang;
        let Screen::AddServer(form) = &mut self.screen else {
            return Task::none();
        };
        form.busy = false;
        let name = form.name.clone();
        match result {
            Ok(probe) if !probe.is_ready() => {
                form.error = Some(tr(lang, "servers.not_ready").to_owned());
                Task::none()
            }
            Ok(probe) if probe.security() == Security::PublicUnencrypted => {
                self.screen = Screen::ConfirmUnencrypted {
                    probe: Box::new(probe),
                    name,
                };
                Task::none()
            }
            Ok(probe) => self.save_server(&probe, name, None),
            Err(error) => {
                if let (Some(ApiError::Certificate(issue)), ConnectError::NotFound { attempts }) =
                    (error.main_error(), &error)
                    && let Some(last) = attempts.last()
                {
                    self.screen = Screen::Certificate {
                        context: CertContext::Adding {
                            address: last.address.clone(),
                            name,
                        },
                        issue: issue.clone(),
                        busy: false,
                        error: None,
                    };
                    return Task::none();
                }
                form.error = Some(connect_error_text(lang, &error));
                Task::none()
            }
        }
    }

    /// Saves a found server and continues to its login.
    pub(super) fn save_server(
        &mut self,
        probe: &ServerProbe,
        name: String,
        pin: Option<String>,
    ) -> Task<Message> {
        let Some(services) = &mut self.services else {
            return Task::none();
        };
        let mut record = ServerRecord::new(name, &probe.identity);
        record.cert_sha256 = pin;
        match services.add_server(record) {
            Ok(id) => self.show_login(id),
            Err(error) => {
                self.notice = Some(self.save_failed(&error));
                self.screen = Screen::Servers;
                Task::none()
            }
        }
    }

    pub(super) fn trust_certificate(&mut self) -> Task<Message> {
        let Some(services) = &self.services else {
            return Task::none();
        };
        let Screen::Certificate {
            context,
            issue,
            busy,
            error,
        } = &mut self.screen
        else {
            return Task::none();
        };
        let sha = accepted_fingerprint(issue);
        let address = match context {
            CertContext::Adding { address, .. } => address.clone(),
            CertContext::Saved { server_id } => match services.store.get(server_id) {
                Some(record) => record.address.clone(),
                None => return Task::none(),
            },
        };
        *busy = true;
        *error = None;
        let info = services.info.clone();
        Task::perform(
            async move { lisek_core::probe_pinned(&address, &info, &sha).await },
            |r| Message::CertificateProbed(Box::new(r)),
        )
    }

    pub(super) fn on_certificate_probed(
        &mut self,
        result: Result<ServerProbe, ApiError>,
    ) -> Task<Message> {
        let lang = self.lang;
        let Screen::Certificate {
            context,
            issue,
            busy,
            error,
        } = &mut self.screen
        else {
            return Task::none();
        };
        *busy = false;
        let sha = accepted_fingerprint(issue);
        let probe = match result {
            Ok(probe) if probe.is_ready() => probe,
            Ok(_) => {
                *error = Some(tr(lang, "servers.not_ready").to_owned());
                return Task::none();
            }
            Err(e) => {
                *error = Some(api_error_text(lang, &e));
                return Task::none();
            }
        };
        match context.clone() {
            CertContext::Adding { name, .. } => self.save_server(&probe, name, Some(sha)),
            CertContext::Saved { server_id } => {
                let pinned = self
                    .services
                    .as_mut()
                    .map(|s| s.pin_certificate(&server_id, sha));
                if let Some(Err(e)) = pinned {
                    self.notice = Some(self.save_failed(&e));
                }
                self.open_server(server_id)
            }
        }
    }

    pub(super) fn open_server(&mut self, id: String) -> Task<Message> {
        let Some(services) = &mut self.services else {
            return Task::none();
        };
        self.notice = None;
        services.store.touch(&id);
        if !services.has_session(&id) {
            return self.show_login(id);
        }
        let Ok(client) = services.client(&id) else {
            return self.show_login(id);
        };
        let images = Images::new(services.image_dir(&id));
        let name = self.server_name(&id);
        let check = {
            let client = client.clone();
            let id = id.clone();
            Task::perform(async move { client.me().await }, move |r| {
                Message::SessionChecked(id.clone(), Box::new(r))
            })
        };
        let (mut browser, task) = Browser::open(self.lang, id, name, client, images);
        browser.width = self.width;
        browser.height = self.height;
        browser.downloaded = self.downloads.states();
        self.screen = Screen::Browse(Box::new(browser));
        Task::batch([check, task.map(Message::Browse)])
    }

    pub(super) fn servers_view(&self) -> Element<'_, Message> {
        let header = column![
            widget::page_title(self.t("servers.title")),
            widget::muted(self.t("servers.subtitle")),
        ]
        .spacing(gap::S1);

        let records: Vec<&ServerRecord> = self
            .services
            .as_ref()
            .map(|s| s.store.servers())
            .unwrap_or_default();

        let list: Element<'_, Message> = if records.is_empty() {
            container(
                column![
                    widget::icon(Icon::Tv, 48.0, color::GOLD),
                    text(self.t("servers.empty_title"))
                        .size(font::LG)
                        .font(widget::semibold()),
                    widget::muted(self.t("servers.empty_message")),
                ]
                .spacing(gap::S3)
                .align_x(Alignment::Center),
            )
            .padding(gap::S8)
            .width(Length::Fill)
            .center_x(Length::Fill)
            .style(style::container_surface)
            .into()
        } else {
            Column::with_children(records.into_iter().map(|server| self.server_row(server)))
                .spacing(gap::S2)
                .into()
        };

        let mut page = column![header, list].spacing(gap::S6);
        if let Some(error) = &self.storage_error {
            page = page.push(error_box(format!(
                "{} {error}",
                self.t("storage.unavailable")
            )));
        } else if self
            .services
            .as_ref()
            .is_some_and(|s| !s.persistent_secrets)
        {
            page = page.push(widget::muted(self.t("storage.no_keyring")));
        }
        if let Some(notice) = &self.notice {
            page = page.push(error_box(notice.clone()));
        }
        if self.services.is_some() {
            page = page.push(
                widget::primary_button(self.t("servers.add")).on_press(Message::OpenAddServer),
            );
        }
        self.content(page)
    }

    fn server_row<'a>(&self, server: &'a ServerRecord) -> Element<'a, Message> {
        let status = match &server.account {
            Some(account) => format!("{} {}", self.t("servers.signed_in_as"), account.username),
            None => self.t("servers.signed_out").to_owned(),
        };
        let mut details = column![
            text(server.name.as_str())
                .size(font::BASE)
                .font(widget::semibold()),
            text(server.address.as_str())
                .size(font::SM)
                .color(color::TEXT_MUTED),
            text(status).size(font::XS).color(color::TEXT_SUBTLE),
        ]
        .spacing(2);
        if server.address.security() == Security::PublicUnencrypted {
            details = details.push(
                text(self.t("servers.unencrypted_badge"))
                    .size(font::XS)
                    .color(color::WARNING),
            );
        }
        let open = button(
            row![widget::icon(Icon::Tv, size::ICON, color::GOLD), details]
                .spacing(gap::S4)
                .align_y(Alignment::Center),
        )
        .width(Length::Fill)
        .padding(gap::S4)
        .style(style::button_row(false))
        .on_press(Message::OpenServer(server.id.clone()));
        let remove =
            widget::icon_button(Icon::Trash).on_press(Message::RemoveServer(server.id.clone()));
        row![open, remove]
            .spacing(gap::S2)
            .align_y(Alignment::Center)
            .into()
    }

    pub(super) fn add_server_view<'a>(&'a self, form: &'a AddServerForm) -> Element<'a, Message> {
        let mut card = column![
            widget::page_title(self.t("servers.add_title")),
            self.field(
                "servers.field_address",
                "servers.field_address_hint",
                &form.address,
                Message::AddressChanged,
                Message::SubmitServer,
                false,
            ),
            self.field(
                "servers.field_name",
                "servers.field_name_hint",
                &form.name,
                Message::NameChanged,
                Message::SubmitServer,
                false,
            ),
        ]
        .spacing(gap::S4);
        if self.settings.find_servers {
            card = card.push(self.found_servers(form));
        }
        if let Some(error) = &form.error {
            card = card.push(error_box(error.clone()));
        }
        let submit = widget::primary_button(if form.busy {
            self.t("servers.connecting")
        } else {
            self.t("servers.save")
        })
        .on_press_maybe((!form.busy).then_some(Message::SubmitServer));
        card = card.push(
            row![
                space().width(Length::Fill),
                widget::secondary_button(self.t("common.cancel")).on_press(Message::OpenServers),
                submit,
            ]
            .spacing(gap::S2),
        );
        self.card(card)
    }

    /// Servers that answered on the local network; one click connects.
    fn found_servers<'a>(&'a self, form: &'a AddServerForm) -> Element<'a, Message> {
        let title = text(self.t("servers.found_title"))
            .size(font::SM)
            .color(color::TEXT_BODY);
        if form.found.is_empty() {
            return column![title, widget::muted(self.t("servers.found_none"))]
                .spacing(gap::S1)
                .into();
        }
        let rows = form.found.iter().map(|found| {
            button(
                row![
                    widget::icon(Icon::Tv, size::ICON, color::GOLD),
                    column![
                        text(found.name.as_str())
                            .size(font::BASE)
                            .font(widget::semibold()),
                        text(found.address.as_str())
                            .size(font::SM)
                            .color(color::TEXT_MUTED),
                    ]
                    .spacing(2),
                ]
                .spacing(gap::S4)
                .align_y(Alignment::Center),
            )
            .width(Length::Fill)
            .padding(gap::S3)
            .style(style::button_row(false))
            .on_press_maybe((!form.busy).then(|| Message::PickFound(found.clone())))
            .into()
        });
        column![title, Column::with_children(rows).spacing(gap::S2)]
            .spacing(gap::S2)
            .into()
    }

    pub(super) fn unencrypted_view<'a>(&'a self, probe: &'a ServerProbe) -> Element<'a, Message> {
        let card = column![
            row![
                widget::icon(Icon::Alert, size::ICON, color::WARNING),
                widget::page_title(self.t("security.unencrypted_title")),
            ]
            .spacing(gap::S3)
            .align_y(Alignment::Center),
            text(probe.identity.address.as_str())
                .size(font::SM)
                .color(color::TEXT_MUTED),
            text(self.t("security.unencrypted_body"))
                .size(font::SM)
                .color(color::TEXT_BODY),
            row![
                space().width(Length::Fill),
                widget::secondary_button(self.t("common.cancel")).on_press(Message::OpenServers),
                widget::primary_button(self.t("security.continue_anyway"))
                    .on_press(Message::AcceptUnencrypted),
            ]
            .spacing(gap::S2),
        ]
        .spacing(gap::S4);
        self.card(card)
    }

    pub(super) fn certificate_view<'a>(
        &'a self,
        issue: &'a CertificateIssue,
        busy: bool,
        error: Option<&'a str>,
    ) -> Element<'a, Message> {
        let (title, body) = match issue {
            CertificateIssue::Untrusted { .. } => (
                "security.cert_untrusted_title",
                "security.cert_untrusted_body",
            ),
            CertificateIssue::Changed { .. } => {
                ("security.cert_changed_title", "security.cert_changed_body")
            }
        };
        let mut card = column![
            row![
                widget::icon(Icon::Shield, size::ICON, color::WARNING),
                widget::page_title(self.t(title)),
            ]
            .spacing(gap::S3)
            .align_y(Alignment::Center),
            text(self.t(body)).size(font::SM).color(color::TEXT_BODY),
        ]
        .spacing(gap::S4);
        match issue {
            CertificateIssue::Untrusted { sha256, .. } => {
                card = card.push(self.fingerprint_block("security.fingerprint", sha256));
            }
            CertificateIssue::Changed { expected, found } => {
                card = card.push(self.fingerprint_block("security.fingerprint_old", expected));
                card = card.push(self.fingerprint_block("security.fingerprint_new", found));
            }
        }
        card = card.push(widget::muted(self.t("security.cert_compare_hint")));
        if let Some(error) = error {
            card = card.push(error_box(error.to_owned()));
        }
        let trust = widget::primary_button(if busy {
            self.t("servers.connecting")
        } else {
            self.t("security.trust")
        })
        .on_press_maybe((!busy).then_some(Message::TrustCertificate));
        card = card.push(
            row![
                space().width(Length::Fill),
                widget::secondary_button(self.t("common.cancel")).on_press(Message::OpenServers),
                trust,
            ]
            .spacing(gap::S2),
        );
        self.card(card)
    }

    fn fingerprint_block<'a>(&self, label: &'static str, sha: &str) -> Element<'a, Message> {
        column![
            text(self.t(label)).size(font::XS).color(color::TEXT_MUTED),
            text(display_fingerprint(sha))
                .size(font::SM)
                .font(iced::Font::MONOSPACE)
                .color(color::TEXT_PRIMARY),
        ]
        .spacing(gap::S1)
        .into()
    }

    pub(super) fn server_name(&self, id: &str) -> String {
        self.services
            .as_ref()
            .and_then(|s| s.store.get(id))
            .map(|r| r.name.clone())
            .unwrap_or_default()
    }
}

/// The fingerprint the user accepts on the certificate screen.
fn accepted_fingerprint(issue: &CertificateIssue) -> String {
    match issue {
        CertificateIssue::Untrusted { sha256, .. } => sha256.clone(),
        CertificateIssue::Changed { found, .. } => found.clone(),
    }
}
