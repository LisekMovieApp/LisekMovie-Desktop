//! Remote control from the administrator's panel (server feature
//! `remote_commands`, protocol 1; docs/API_KLIENTOW.md, section 9).
//!
//! Commands come only through the notification socket of the app's own
//! session. [`listen`] keeps that socket open and hands each command to the
//! application, which carries it out and answers what really happened.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use futures_util::{SinkExt, StreamExt};
use serde::Deserialize;
use serde_json::{Value, json};
use tokio::sync::mpsc;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message as Frame;
use tokio_tungstenite::tungstenite::protocol::{Role, WebSocketConfig};

use crate::client::ApiClient;
use crate::error::ApiError;
use crate::plain;

/// Server feature that has to be there.
pub const FEATURE: &str = "remote_commands";

/// The commands this client carries out, announced in the first frame.
pub const SUPPORTED: [&str; 7] = [
    "pause",
    "resume",
    "stop",
    "seek",
    "goto_home",
    "message",
    "reload",
];

const PROTOCOL: i64 = 1;
const TITLE_CHARS: usize = 80;
const TEXT_CHARS: usize = 500;
const NOTE_CHARS: usize = 120;
const MAX_SEEK: i64 = 3600;
const MAX_MESSAGE_SECONDS: i64 = 300;
const DEFAULT_MESSAGE_SECONDS: i64 = 10;
/// How long a note that comes with another command stays.
const NOTE_SECONDS: u32 = 8;

/// The server says something at least once a minute.
const SILENCE: Duration = Duration::from_secs(150);
/// The server says it is ready within this time.
const HELLO: Duration = Duration::from_secs(15);
/// Library news in the same socket are longer than commands.
const MAX_FRAME: usize = 1024 * 1024;

/// A message shown over everything, also over the player. Plain text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub title: String,
    pub text: String,
    pub warning: bool,
    /// Closes by itself after this time; 0: only by the user.
    pub seconds: u32,
    /// The video waits until the message is closed.
    pub pause_video: bool,
}

impl Notice {
    /// "The administrator stopped playback", sent with another command.
    fn note(params: &Value) -> Option<Self> {
        let text = plain::line(params["note"].as_str().unwrap_or_default(), NOTE_CHARS);
        (!text.is_empty()).then_some(Self {
            title: String::new(),
            text,
            warning: false,
            seconds: NOTE_SECONDS,
            pause_video: false,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Command {
    Pause,
    Resume,
    Stop(Option<Notice>),
    /// Seconds forward (negative: back), never 0.
    Seek(i64),
    GotoHome(Option<Notice>),
    Message(Notice),
    Reload,
}

/// What the app is doing after a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    Paused,
    Playing,
    Stopped,
    Home,
    Shown,
    Reloading,
}

impl State {
    fn name(self) -> &'static str {
        match self {
            State::Paused => "paused",
            State::Playing => "playing",
            State::Stopped => "stopped",
            State::Home => "home",
            State::Shown => "shown",
            State::Reloading => "reloading",
        }
    }
}

/// Why a command was not carried out.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    NothingPlaying,
    Unsupported,
    BadParameters,
    Failed,
}

impl Refusal {
    fn name(self) -> &'static str {
        match self {
            Refusal::NothingPlaying => "nothing_playing",
            Refusal::Unsupported => "unsupported",
            Refusal::BadParameters => "bad_parameters",
            Refusal::Failed => "failed",
        }
    }
}

pub type Outcome = Result<State, Refusal>;

fn ack(id: &str, outcome: Outcome) -> String {
    let mut frame = json!({ "type": "remote_ack", "id": id, "ok": outcome.is_ok() });
    match outcome {
        Ok(state) => frame["state"] = state.name().into(),
        Err(refusal) => {
            frame["error"] = refusal.name().into();
            if refusal == Refusal::NothingPlaying {
                frame["state"] = "idle".into();
            }
        }
    }
    frame.to_string()
}

/// A frame from the server.
#[derive(Debug, PartialEq, Eq)]
enum Incoming {
    Ready,
    SignedOut,
    Command {
        id: String,
        command: Result<Command, Refusal>,
    },
    /// Something for others: library news, broken text.
    Other,
}

fn read(text: &str) -> Incoming {
    #[derive(Deserialize)]
    struct Head {
        #[serde(rename = "type")]
        kind: String,
    }
    let Ok(head) = serde_json::from_str::<Head>(text) else {
        return Incoming::Other;
    };
    match head.kind.as_str() {
        "ready" => Incoming::Ready,
        "signed_out" => Incoming::SignedOut,
        "remote_command" => {
            let Ok(frame) = serde_json::from_str::<Value>(text) else {
                return Incoming::Other;
            };
            match frame["id"].as_str().filter(|id| is_uuid(id)) {
                Some(id) => Incoming::Command {
                    id: id.to_owned(),
                    command: read_command(&frame),
                },
                // Nothing to answer to.
                None => Incoming::Other,
            }
        }
        _ => Incoming::Other,
    }
}

/// Whole seconds; the server writes some of them as `20.0`.
fn whole(value: &Value) -> Option<i64> {
    value.as_i64().or_else(|| {
        let number = value.as_f64()?.round();
        (number.abs() < 1e9).then_some(number as i64)
    })
}

fn is_uuid(id: &str) -> bool {
    id.len() == 36 && id.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-')
}

fn read_command(frame: &Value) -> Result<Command, Refusal> {
    if frame["v"].as_i64() != Some(PROTOCOL) {
        return Err(Refusal::Unsupported);
    }
    Ok(match frame["command"].as_str().unwrap_or_default() {
        "pause" => Command::Pause,
        "resume" => Command::Resume,
        "stop" => Command::Stop(Notice::note(frame)),
        "seek" => Command::Seek(
            whole(&frame["seconds"])
                .filter(|s| *s != 0 && (-MAX_SEEK..=MAX_SEEK).contains(s))
                .ok_or(Refusal::BadParameters)?,
        ),
        "goto_home" => Command::GotoHome(Notice::note(frame)),
        "message" => {
            let text = plain::lines(frame["text"].as_str().unwrap_or_default(), TEXT_CHARS);
            if text.is_empty() {
                return Err(Refusal::BadParameters);
            }
            let seconds = match &frame["duration_seconds"] {
                Value::Null => DEFAULT_MESSAGE_SECONDS,
                value => whole(value).ok_or(Refusal::BadParameters)?,
            };
            Command::Message(Notice {
                title: plain::line(frame["title"].as_str().unwrap_or_default(), TITLE_CHARS),
                text,
                warning: frame["level"] == "warning",
                seconds: seconds.clamp(0, MAX_MESSAGE_SECONDS) as u32,
                pause_video: frame["pause_video"] == true,
            })
        }
        "reload" => Command::Reload,
        _ => return Err(Refusal::Unsupported),
    })
}

/// Ids of the last commands: one that comes again is not carried out twice.
#[derive(Debug, Default)]
struct Seen(VecDeque<String>);

impl Seen {
    const KEPT: usize = 256;

    /// Whether this id is new.
    fn add(&mut self, id: &str) -> bool {
        if self.0.iter().any(|seen| seen == id) {
            return false;
        }
        if self.0.len() == Self::KEPT {
            self.0.pop_front();
        }
        self.0.push_back(id.to_owned());
        true
    }
}

/// The wait before the next try: 2, 4, 8… up to 60 seconds.
#[derive(Debug, Default)]
struct Backoff(u32);

impl Backoff {
    fn next(&mut self) -> Duration {
        self.0 = (self.0 + 1).min(6);
        Duration::from_secs((1u64 << self.0).min(60))
    }

    fn reset(&mut self) {
        self.0 = 0;
    }
}

/// Something for the application.
#[derive(Debug, Clone)]
pub enum Event {
    Command(Request),
    /// The server ended this session.
    SignedOut,
}

/// A command waiting for its answer. The server waits about 5 seconds.
#[derive(Debug, Clone)]
pub struct Request {
    id: String,
    pub command: Command,
    answers: mpsc::UnboundedSender<String>,
}

impl Request {
    pub fn answer(&self, outcome: Outcome) {
        // The connection may have ended meanwhile: nobody waits any more.
        let _ = self.answers.send(ack(&self.id, outcome));
    }
}

/// How a connection ended.
enum End {
    /// The application stopped listening.
    Unwanted,
    Lost,
    /// The server no longer takes the token this connection began with.
    Refused,
}

/// Listens for commands to `client`'s session until the application drops
/// the receiver, the session ends, or the server turns out not to have the
/// feature. `app` names the kind of application (`desktop`).
pub async fn listen(client: ApiClient, app: &'static str, events: mpsc::Sender<Event>) {
    let mut backoff = Backoff::default();
    let mut seen = Seen::default();
    let mut known = false;
    while !events.is_closed() {
        if !known {
            match client.hello().await {
                Ok(Some(hello)) if hello.features.iter().any(|f| f == FEATURE) => known = true,
                Ok(_) => return,
                Err(error) => tracing::debug!(%error, "remote control: server not reached"),
            }
        }
        if known {
            // Renews a token that has expired, and tells a session that has
            // ended from one that goes on with a newer token.
            match client.me().await {
                Ok(_) => {
                    let started = Instant::now();
                    match connection(&client, app, &events, &mut seen, &mut backoff).await {
                        Ok(End::Unwanted) => return,
                        // The usual end after a token was renewed.
                        Ok(End::Refused) if started.elapsed() > Duration::from_secs(30) => continue,
                        Ok(_) => {}
                        Err(error) => tracing::debug!(%error, "remote control: no connection"),
                    }
                }
                Err(error) if error.status() == Some(401) => {
                    let _ = events.send(Event::SignedOut).await;
                    return;
                }
                Err(error) => tracing::debug!(%error, "remote control: server not reached"),
            }
        }
        tokio::select! {
            () = tokio::time::sleep(backoff.next()) => {}
            () = events.closed() => return,
        }
    }
}

async fn connection(
    client: &ApiClient,
    app: &str,
    events: &mpsc::Sender<Event>,
    seen: &mut Seen,
    backoff: &mut Backoff,
) -> Result<End, ApiError> {
    let stream = client.upgrade("api/notifications/socket").await?;
    let config = WebSocketConfig::default()
        .max_message_size(Some(MAX_FRAME))
        .max_frame_size(Some(MAX_FRAME));
    let mut socket = WebSocketStream::from_raw_socket(stream, Role::Client, Some(config)).await;
    let token = client.token().ok_or(ApiError::NotSignedIn)?;
    let login = json!({ "token": token.expose(), "remote": SUPPORTED, "app": app });
    if socket.send(Frame::text(login.to_string())).await.is_err() {
        return Ok(End::Lost);
    }
    let (answers, mut outgoing) = mpsc::unbounded_channel::<String>();
    let mut patience = HELLO;
    loop {
        let frame = tokio::select! {
            () = events.closed() => {
                let _ = socket.close(None).await;
                return Ok(End::Unwanted);
            }
            Some(answer) = outgoing.recv() => {
                if socket.send(Frame::text(answer)).await.is_err() {
                    return Ok(End::Lost);
                }
                continue;
            }
            frame = tokio::time::timeout(patience, socket.next()) => frame,
        };
        let text = match frame {
            Ok(Some(Ok(Frame::Text(text)))) => text,
            Ok(Some(Ok(Frame::Close(_)) | Err(_)) | None) | Err(_) => return Ok(End::Lost),
            // Pings are answered by the library.
            Ok(Some(Ok(_))) => continue,
        };
        match read(&text) {
            Incoming::Ready => {
                patience = SILENCE;
                backoff.reset();
                tracing::debug!("remote control: ready");
            }
            Incoming::SignedOut => return Ok(End::Refused),
            Incoming::Command { id, .. } if !seen.add(&id) => {
                tracing::warn!("remote control: a repeated command was ignored");
            }
            Incoming::Command { id, command } => match command {
                Ok(command) => {
                    tracing::info!(?command, "remote control");
                    let request = Request {
                        id,
                        command,
                        answers: answers.clone(),
                    };
                    if events.send(Event::Command(request)).await.is_err() {
                        return Ok(End::Unwanted);
                    }
                }
                Err(refusal) => {
                    let _ = answers.send(ack(&id, Err(refusal)));
                }
            },
            Incoming::Other => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "1a2b3c4d-0000-4000-8000-000000000001";

    fn command(params: Value) -> Result<Command, Refusal> {
        let mut frame = json!({ "type": "remote_command", "v": 1, "id": ID });
        for (key, value) in params.as_object().unwrap() {
            frame[key] = value.clone();
        }
        match read(&frame.to_string()) {
            Incoming::Command { id, command } => {
                assert_eq!(id, ID);
                command
            }
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn simple_commands() {
        assert_eq!(command(json!({"command": "pause"})), Ok(Command::Pause));
        assert_eq!(command(json!({"command": "resume"})), Ok(Command::Resume));
        assert_eq!(command(json!({"command": "reload"})), Ok(Command::Reload));
        assert_eq!(command(json!({"command": "stop"})), Ok(Command::Stop(None)));
        let Ok(Command::GotoHome(Some(note))) =
            command(json!({"command": "goto_home", "note": "Przerwa\u{7}"}))
        else {
            panic!("no note");
        };
        assert_eq!(
            (note.text.as_str(), note.seconds, note.pause_video),
            ("Przerwa", 8, false)
        );
    }

    #[test]
    fn parameters_are_checked() {
        let seek = |seconds: Value| command(json!({"command": "seek", "seconds": seconds}));
        assert_eq!(seek(json!(-30)), Ok(Command::Seek(-30)));
        assert_eq!(seek(json!(20.0)), Ok(Command::Seek(20)));
        for bad in [
            json!(0),
            json!(3601),
            json!(-3601),
            json!(0.2),
            json!(1e300),
            json!("10"),
            Value::Null,
        ] {
            assert_eq!(seek(bad), Err(Refusal::BadParameters));
        }
        assert_eq!(
            command(json!({"command": "message", "text": " \n"})),
            Err(Refusal::BadParameters)
        );
    }

    #[test]
    fn messages_are_plain_and_bounded() {
        let Ok(Command::Message(notice)) = command(json!({
            "command": "message", "title": "t\u{202e}".repeat(200), "text": "ż".repeat(900),
            "level": "warning", "duration_seconds": 9999, "pause_video": true
        })) else {
            panic!("no message");
        };
        assert_eq!(notice.title, "t".repeat(80));
        assert_eq!(notice.text.chars().count(), 500);
        assert!(notice.warning && notice.pause_video);
        assert_eq!(notice.seconds, 300);
        let Ok(Command::Message(plain)) =
            command(json!({"command": "message", "text": "<b>x</b>"}))
        else {
            panic!("no message");
        };
        assert_eq!(
            plain,
            Notice {
                title: String::new(),
                text: "<b>x</b>".into(),
                warning: false,
                seconds: 10,
                pause_video: false
            }
        );
    }

    #[test]
    fn unknown_things() {
        assert_eq!(
            command(json!({"command": "format_disk"})),
            Err(Refusal::Unsupported)
        );
        assert_eq!(
            command(json!({"v": 2, "command": "pause"})),
            Err(Refusal::Unsupported)
        );
        for text in [
            "",
            "[]",
            "{}",
            r#"{"type":"library_changed","items":[]}"#,
            r#"{"type":"remote_command","v":1,"id":"x","command":"pause"}"#,
        ] {
            assert_eq!(read(text), Incoming::Other, "{text}");
        }
    }

    #[test]
    fn answers() {
        let done: Value = serde_json::from_str(&ack(ID, Ok(State::Paused))).unwrap();
        assert_eq!(
            done,
            json!({"type": "remote_ack", "id": ID, "ok": true, "state": "paused"})
        );
        let refused: Value = serde_json::from_str(&ack(ID, Err(Refusal::NothingPlaying))).unwrap();
        assert_eq!(
            refused,
            json!({"type": "remote_ack", "id": ID, "ok": false, "state": "idle", "error": "nothing_playing"})
        );
    }

    #[test]
    fn repeated_ids_and_waits() {
        let mut seen = Seen::default();
        assert!(seen.add("a"));
        assert!(!seen.add("a"));
        for i in 0..Seen::KEPT {
            assert!(seen.add(&i.to_string()));
        }
        assert_eq!(seen.0.len(), Seen::KEPT);

        let mut backoff = Backoff::default();
        let waits: Vec<u64> = (0..7).map(|_| backoff.next().as_secs()).collect();
        assert_eq!(waits, [2, 4, 8, 16, 32, 60, 60]);
        backoff.reset();
        assert_eq!(backoff.next().as_secs(), 2);
    }
}
