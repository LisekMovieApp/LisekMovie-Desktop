//! Signing in and out, and the password change.

use iced::widget::{column, operation, row, space};
use iced::{Element, Length, Task};

use lisek_core::{ApiError, ErrorKind, LoginResponse, Me};
use lisek_ui::theme::tokens::space as gap;
use lisek_ui::widget;

use super::helpers::{api_error_text, error_box};
use super::{App, CertContext, LoginForm, Message, PasswordForm, Screen};
use crate::i18n::tr;

impl App {
    pub(super) fn on_session_checked(
        &mut self,
        id: String,
        result: Result<Me, ApiError>,
    ) -> Task<Message> {
        match result {
            Ok(me) if me.user.must_change_password => self.show_password_change(id),
            Ok(me) => {
                let mut task = Task::none();
                if let Screen::Browse(browser) = &mut self.screen
                    && browser.server_id == id
                {
                    if let Some(url) = me.avatar_url.clone() {
                        task = browser
                            .request_images(vec![(url, crate::images::Shape::Square)])
                            .map(Message::Browse);
                    }
                    browser.me = Some(me);
                }
                self.apply_lang();
                task
            }
            Err(ApiError::Certificate(issue)) => {
                self.screen = Screen::Certificate {
                    context: CertContext::Saved { server_id: id },
                    issue,
                    busy: false,
                    error: None,
                };
                Task::none()
            }
            Err(e) if e.kind() == ErrorKind::SessionExpired => {
                if let Some(services) = &mut self.services {
                    let _ = services.clear_session(&id);
                }
                let task = self.show_login(id);
                let message = self.t("auth.session_expired").to_owned();
                if let Screen::Login(form) = &mut self.screen {
                    form.error = Some(message);
                }
                task
            }
            Err(e) if e.kind() == ErrorKind::PasswordChangeRequired => {
                self.show_password_change(id)
            }
            Err(e) => {
                // Offline or server trouble: stay signed in, say what happened.
                let text = api_error_text(self.lang, &e);
                match &mut self.screen {
                    Screen::Browse(browser) => browser.notice = Some(text),
                    _ => self.notice = Some(text),
                }
                Task::none()
            }
        }
    }

    pub(super) fn show_login(&mut self, server_id: String) -> Task<Message> {
        let username = self
            .services
            .as_ref()
            .and_then(|s| s.store.get(&server_id))
            .and_then(|r| {
                r.account
                    .as_ref()
                    .map(|a| a.username.clone())
                    .or_else(|| r.last_username.clone())
            })
            .unwrap_or_default();
        self.screen = Screen::Login(LoginForm {
            server_id,
            username,
            password: String::new(),
            error: None,
            busy: false,
        });
        operation::focus_next()
    }

    pub(super) fn submit_login(&mut self) -> Task<Message> {
        let lang = self.lang;
        let Some(services) = &self.services else {
            return Task::none();
        };
        let Screen::Login(form) = &mut self.screen else {
            return Task::none();
        };
        if form.busy {
            return Task::none();
        }
        if form.username.trim().is_empty() || form.password.is_empty() {
            form.error = Some(tr(lang, "auth.fields_required").to_owned());
            return Task::none();
        }
        let mut client = match services.client(&form.server_id) {
            Ok(client) => client,
            Err(e) => {
                form.error = Some(api_error_text(lang, &e));
                return Task::none();
            }
        };
        form.busy = true;
        form.error = None;
        let username = form.username.clone();
        // The password leaves the form here and is not kept anywhere.
        let password = std::mem::take(&mut form.password);
        Task::perform(
            async move { client.login(&username, &password).await },
            |r| Message::LoggedIn(Box::new(r)),
        )
    }

    pub(super) fn on_logged_in(
        &mut self,
        result: Result<LoginResponse, ApiError>,
    ) -> Task<Message> {
        let lang = self.lang;
        let Screen::Login(form) = &mut self.screen else {
            return Task::none();
        };
        form.busy = false;
        let id = form.server_id.clone();
        match result {
            Ok(login) => {
                let saved = self.services.as_mut().map(|s| s.save_session(&id, &login));
                if let Some(Err(e)) = saved {
                    let message = self.save_failed(&e);
                    if let Screen::Login(form) = &mut self.screen {
                        form.error = Some(message);
                    }
                    return Task::none();
                }
                if login.user.must_change_password {
                    self.show_password_change(id)
                } else {
                    self.open_server(id)
                }
            }
            Err(ApiError::Certificate(issue)) => {
                self.screen = Screen::Certificate {
                    context: CertContext::Saved { server_id: id },
                    issue,
                    busy: false,
                    error: None,
                };
                Task::none()
            }
            Err(e) => {
                form.error = Some(api_error_text(lang, &e));
                Task::none()
            }
        }
    }

    fn show_password_change(&mut self, server_id: String) -> Task<Message> {
        self.screen = Screen::ChangePassword(PasswordForm {
            server_id,
            current: String::new(),
            new: String::new(),
            repeat: String::new(),
            error: None,
            busy: false,
        });
        operation::focus_next()
    }

    pub(super) fn edit_password(&mut self, edit: impl FnOnce(&mut PasswordForm)) {
        if let Screen::ChangePassword(form) = &mut self.screen {
            edit(form);
            form.error = None;
        }
    }

    pub(super) fn submit_password_change(&mut self) -> Task<Message> {
        let lang = self.lang;
        let Some(services) = &self.services else {
            return Task::none();
        };
        let Screen::ChangePassword(form) = &mut self.screen else {
            return Task::none();
        };
        if form.busy {
            return Task::none();
        }
        if form.new.is_empty() || form.new != form.repeat {
            form.error = Some(tr(lang, "auth.passwords_differ").to_owned());
            return Task::none();
        }
        let mut client = match services.client(&form.server_id) {
            Ok(client) => client,
            Err(e) => {
                form.error = Some(api_error_text(lang, &e));
                return Task::none();
            }
        };
        form.busy = true;
        let current = std::mem::take(&mut form.current);
        let new = std::mem::take(&mut form.new);
        form.repeat.clear();
        Task::perform(
            async move {
                let current = (!current.is_empty()).then_some(current);
                client.change_password(current.as_deref(), &new).await
            },
            |r| Message::PasswordChangeDone(Box::new(r)),
        )
    }

    pub(super) fn on_password_changed(
        &mut self,
        result: Result<LoginResponse, ApiError>,
    ) -> Task<Message> {
        let lang = self.lang;
        let Screen::ChangePassword(form) = &mut self.screen else {
            return Task::none();
        };
        form.busy = false;
        let id = form.server_id.clone();
        match result {
            Ok(login) => {
                let saved = self.services.as_mut().map(|s| s.save_session(&id, &login));
                if let Some(Err(e)) = saved {
                    let message = self.save_failed(&e);
                    if let Screen::ChangePassword(form) = &mut self.screen {
                        form.error = Some(message);
                    }
                    return Task::none();
                }
                self.open_server(id)
            }
            Err(e) => {
                form.error = Some(api_error_text(lang, &e));
                Task::none()
            }
        }
    }

    pub(super) fn logout(&mut self) -> Task<Message> {
        let Screen::Browse(browser) = &self.screen else {
            return Task::none();
        };
        let id = browser.server_id.clone();
        let Some(Ok(mut client)) = self.services.as_ref().map(|s| s.client(&id)) else {
            return Task::done(Message::LoggedOut(id, Box::new(Ok(()))));
        };
        Task::perform(async move { client.logout().await }, move |r| {
            Message::LoggedOut(id.clone(), Box::new(r))
        })
    }

    pub(super) fn login_view<'a>(&'a self, form: &'a LoginForm) -> Element<'a, Message> {
        let mut card = column![
            widget::page_title(self.t("auth.sign_in")),
            widget::muted(self.server_name(&form.server_id)),
            self.field(
                "auth.username",
                "auth.username",
                &form.username,
                Message::UsernameChanged,
                Message::SubmitLogin,
                false,
            ),
            self.field(
                "auth.password",
                "auth.password",
                &form.password,
                Message::PasswordChanged,
                Message::SubmitLogin,
                true,
            ),
        ]
        .spacing(gap::S4);
        if let Some(error) = &form.error {
            card = card.push(error_box(error.clone()));
        }
        let submit = widget::primary_button(if form.busy {
            self.t("auth.signing_in")
        } else {
            self.t("auth.sign_in")
        })
        .on_press_maybe((!form.busy).then_some(Message::SubmitLogin));
        card = card.push(
            row![
                space().width(Length::Fill),
                widget::secondary_button(self.t("common.back")).on_press(Message::OpenServers),
                submit,
            ]
            .spacing(gap::S2),
        );
        self.card(card)
    }

    pub(super) fn password_view<'a>(&'a self, form: &'a PasswordForm) -> Element<'a, Message> {
        let mut card = column![
            widget::page_title(self.t("auth.change_password")),
            widget::muted(self.t("auth.change_password_required")),
            self.field(
                "auth.current_password",
                "auth.current_password",
                &form.current,
                Message::CurrentPasswordChanged,
                Message::SubmitPasswordChange,
                true,
            ),
            self.field(
                "auth.new_password",
                "auth.new_password",
                &form.new,
                Message::NewPasswordChanged,
                Message::SubmitPasswordChange,
                true,
            ),
            self.field(
                "auth.repeat_password",
                "auth.repeat_password",
                &form.repeat,
                Message::RepeatPasswordChanged,
                Message::SubmitPasswordChange,
                true,
            ),
        ]
        .spacing(gap::S4);
        if let Some(error) = &form.error {
            card = card.push(error_box(error.clone()));
        }
        card = card.push(
            row![
                space().width(Length::Fill),
                widget::secondary_button(self.t("common.cancel")).on_press(Message::OpenServers),
                widget::primary_button(self.t("auth.save_password"))
                    .on_press_maybe((!form.busy).then_some(Message::SubmitPasswordChange)),
            ]
            .spacing(gap::S2),
        );
        self.card(card)
    }
}
