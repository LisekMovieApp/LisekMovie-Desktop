//! Watching together (server feature `syncplay`): a room plays one film or
//! episode for everyone in it. Play, pause and seek of any member reach
//! every other player.
//!
//! The server keeps the room's state and repeats it every 10 seconds, so
//! players that drifted apart are brought back together. [`join`] keeps one
//! member's connection; what to do with the player is the application's part.

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use reqwest::Method;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::mpsc;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message as Frame;
use tokio_tungstenite::tungstenite::protocol::{Role, WebSocketConfig};

use crate::client::{ApiClient, segment};
use crate::error::ApiError;
use crate::plain;

/// Server feature that has to be there.
pub const FEATURE: &str = "syncplay";

/// Letters and digits of a room code: without `I`, `O`, `0` and `1`.
const CODE_ALPHABET: &str = "ABCDEFGHJKLMNPQRSTUVWXYZ23456789";
const CODE_LENGTH: usize = 6;

/// How far (seconds) a player may drift before it is corrected.
const DRIFT: f64 = 2.5;
/// The same when somebody played, paused or joined.
const DRIFT_ON_COMMAND: f64 = 0.75;

const NAME_CHARS: usize = 40;
const MAX_FRAME: usize = 64 * 1024;
/// The first answer comes within this time.
const HELLO: Duration = Duration::from_secs(15);
/// The state comes every 10 seconds.
const SILENCE: Duration = Duration::from_secs(45);
const DELAYS: [u64; 5] = [1, 2, 4, 8, 15];

/// A code as people type it (case, spaces and dashes do not matter), or the
/// whole link to a room.
pub fn normalize_code(typed: &str) -> Option<String> {
    let typed = typed.trim();
    let typed = match typed.rsplit_once("/together/") {
        Some((_, code)) => code.split(['/', '?', '#']).next().unwrap_or_default(),
        None => typed,
    };
    let code: String = typed
        .chars()
        .filter(|c| !c.is_whitespace() && *c != '-')
        .map(|c| c.to_ascii_uppercase())
        .collect();
    let fits =
        code.chars().count() == CODE_LENGTH && code.chars().all(|c| CODE_ALPHABET.contains(c));
    fits.then_some(code)
}

/// Whether a player at `here` seconds has to jump to the room's `there`.
/// `commanded`: somebody has just done something, so less is tolerated.
pub fn out_of_step(here: f64, there: f64, commanded: bool) -> bool {
    (here - there).abs() > if commanded { DRIFT_ON_COMMAND } else { DRIFT }
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct Member {
    #[serde(default)]
    pub username: String,
}

/// A room, its members and where it is.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Room {
    pub code: String,
    pub item_id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub members: Vec<Member>,
    #[serde(default)]
    pub playing: bool,
    #[serde(default)]
    pub position: f64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Action {
    Play,
    Pause,
    Seek,
}

/// Something this member says to the room.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Say {
    /// Done by the user of this player, at this position.
    Did(Action, f64),
    /// Asks where the room is now.
    WhereAreWe,
}

impl Say {
    fn frame(self) -> Option<String> {
        Some(match self {
            Say::Did(action, position) => {
                if !position.is_finite() {
                    return None;
                }
                json!({ "type": action, "position": position.max(0.0) }).to_string()
            }
            Say::WhereAreWe => json!({ "type": "state" }).to_string(),
        })
    }
}

/// Why the room cannot be entered. There is no use in trying again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    NotFound,
    Full,
    SignedOut,
}

/// Something for the application.
#[derive(Debug, Clone, PartialEq)]
pub enum Event {
    /// In the room (also after a lost connection).
    Joined(Room),
    Members(Vec<Member>),
    /// Another member did this.
    Did {
        action: Action,
        position: f64,
        by: String,
    },
    State {
        playing: bool,
        position: f64,
    },
    /// The connection is gone and is tried again.
    Lost,
    Refused(Refusal),
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Incoming {
    Joined(Room),
    Members {
        members: Vec<Member>,
    },
    Command {
        action: Action,
        position: f64,
        #[serde(default)]
        by: String,
    },
    State {
        playing: bool,
        position: f64,
    },
    Error {
        code: String,
    },
    #[serde(other)]
    Other,
}

fn tidy(members: Vec<Member>) -> Vec<Member> {
    members
        .into_iter()
        .map(|m| Member {
            username: plain::line(&m.username, NAME_CHARS),
        })
        .collect()
}

/// `None` for what this version does not know, or a position that is none.
fn read(text: &str) -> Option<Event> {
    let good = |position: f64| position.is_finite() && position >= 0.0;
    match serde_json::from_str(text).ok()? {
        Incoming::Joined(mut room) if good(room.position) => {
            room.members = tidy(room.members);
            Some(Event::Joined(room))
        }
        Incoming::Members { members } => Some(Event::Members(tidy(members))),
        Incoming::Command {
            action,
            position,
            by,
        } if good(position) => Some(Event::Did {
            action,
            position,
            by: plain::line(&by, NAME_CHARS),
        }),
        Incoming::State { playing, position } if good(position) => {
            Some(Event::State { playing, position })
        }
        Incoming::Error { code } => Some(Event::Refused(match code.as_str() {
            "room_full" => Refusal::Full,
            "unauthorized" => Refusal::SignedOut,
            _ => Refusal::NotFound,
        })),
        _ => None,
    }
}

impl ApiClient {
    /// Opens a room for a film or an episode and returns its code.
    pub async fn open_room(&self, item_id: &str, position: f64) -> Result<String, ApiError> {
        #[derive(Deserialize)]
        struct Created {
            code: String,
        }
        let body = json!({ "item_id": item_id, "position": position });
        let created: Created = self
            .send(self.authed(Method::POST, "api/syncplay/rooms")?.json(&body))
            .await?;
        Ok(created.code)
    }

    /// `GET /api/syncplay/rooms/{code}`: what a room plays.
    pub async fn room(&self, code: &str) -> Result<Room, ApiError> {
        self.get_json(&format!("api/syncplay/rooms/{}", segment(code)))
            .await
    }

    /// The link to share: opens the player of the web page in this room.
    pub fn room_link(&self, code: &str) -> String {
        self.stream_url(&format!("/together/{code}")).to_string()
    }
}

/// How a connection ended.
enum End {
    /// The application left the room.
    Left,
    Lost,
    Refused(Refusal),
}

/// Stays in the room until the application drops one of its ends of the
/// channels, or the room refuses this member.
pub async fn join(
    client: ApiClient,
    code: String,
    mut says: mpsc::UnboundedReceiver<Say>,
    events: mpsc::Sender<Event>,
) {
    let mut tries = 0;
    let mut renewed = false;
    loop {
        // Renews a token that has expired: the socket cannot.
        let end = match client.me().await {
            Ok(_) => connection(&client, &code, &mut says, &events, &mut tries).await,
            Err(error) if error.status() == Some(401) => Ok(End::Refused(Refusal::SignedOut)),
            Err(error) => Err(error),
        };
        match end {
            Ok(End::Left) => return,
            // The token may have been renewed between the two questions.
            Ok(End::Refused(Refusal::SignedOut)) if !renewed => {
                renewed = true;
                continue;
            }
            Ok(End::Refused(refusal)) => {
                let _ = events.send(Event::Refused(refusal)).await;
                return;
            }
            Ok(End::Lost) => {}
            Err(error) => tracing::debug!(%error, "watching together: no connection"),
        }
        renewed = false;
        if events.send(Event::Lost).await.is_err() {
            return;
        }
        let delay = DELAYS[tries.min(DELAYS.len() - 1)];
        tries += 1;
        tokio::select! {
            () = tokio::time::sleep(Duration::from_secs(delay)) => {}
            () = events.closed() => return,
        }
        // What was done without the room is not told to it afterwards: the
        // room's state counts.
        while says.try_recv().is_ok() {}
        if says.is_closed() {
            return;
        }
    }
}

async fn connection(
    client: &ApiClient,
    code: &str,
    says: &mut mpsc::UnboundedReceiver<Say>,
    events: &mpsc::Sender<Event>,
    tries: &mut usize,
) -> Result<End, ApiError> {
    let stream = client.upgrade("api/syncplay/socket").await?;
    let config = WebSocketConfig::default()
        .max_message_size(Some(MAX_FRAME))
        .max_frame_size(Some(MAX_FRAME));
    let mut socket = WebSocketStream::from_raw_socket(stream, Role::Client, Some(config)).await;
    let token = client.token().ok_or(ApiError::NotSignedIn)?;
    let hello = json!({ "token": token.expose(), "code": code });
    if socket.send(Frame::text(hello.to_string())).await.is_err() {
        return Ok(End::Lost);
    }
    let mut patience = HELLO;
    loop {
        let frame = tokio::select! {
            () = events.closed() => {
                let _ = socket.close(None).await;
                return Ok(End::Left);
            }
            say = says.recv() => {
                let Some(say) = say else {
                    let _ = socket.close(None).await;
                    return Ok(End::Left);
                };
                if let Some(frame) = say.frame()
                    && socket.send(Frame::text(frame)).await.is_err()
                {
                    return Ok(End::Lost);
                }
                continue;
            }
            frame = tokio::time::timeout(patience, socket.next()) => frame,
        };
        let text = match frame {
            Ok(Some(Ok(Frame::Text(text)))) => text,
            Ok(Some(Ok(Frame::Close(_)) | Err(_)) | None) | Err(_) => return Ok(End::Lost),
            Ok(Some(Ok(_))) => continue,
        };
        let Some(event) = read(&text) else { continue };
        match &event {
            Event::Refused(refusal) => return Ok(End::Refused(*refusal)),
            Event::Joined(_) => {
                patience = SILENCE;
                *tries = 0;
            }
            _ => {}
        }
        if events.send(event).await.is_err() {
            let _ = socket.close(None).await;
            return Ok(End::Left);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_as_people_type_them() {
        for typed in [
            "ABC234",
            " abc 234 ",
            "abc-234",
            "http://192.168.1.20:8096/together/ABC234",
            "https://kino.example/together/abc234/?x=1",
        ] {
            assert_eq!(normalize_code(typed).as_deref(), Some("ABC234"), "{typed}");
        }
        for wrong in [
            "",
            "ABC23",
            "ABC2345",
            "ABC10I",
            "ąbc234",
            "http://x/watch/ABC234",
        ] {
            assert_eq!(normalize_code(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn small_drift_is_left_alone() {
        assert!(!out_of_step(10.0, 12.0, false));
        assert!(out_of_step(10.0, 12.0, true));
        assert!(out_of_step(10.0, 13.0, false));
        assert!(!out_of_step(10.0, 10.5, true));
    }

    #[test]
    fn frames_are_checked() {
        assert_eq!(
            read(r#"{"type":"command","action":"seek","position":12.5,"by":"Ola\u0007"}"#),
            Some(Event::Did {
                action: Action::Seek,
                position: 12.5,
                by: "Ola".into()
            })
        );
        assert_eq!(
            read(r#"{"type":"state","playing":true,"position":3}"#),
            Some(Event::State {
                playing: true,
                position: 3.0
            })
        );
        assert_eq!(
            read(r#"{"type":"error","code":"room_full"}"#),
            Some(Event::Refused(Refusal::Full))
        );
        for unknown in [
            r#"{"type":"chat","text":"x"}"#,
            r#"{"type":"command","action":"dance","position":1}"#,
            r#"{"type":"state","playing":true,"position":-1}"#,
            "hello",
        ] {
            assert_eq!(read(unknown), None, "{unknown}");
        }
    }

    #[test]
    fn what_is_said() {
        assert_eq!(
            Say::Did(Action::Pause, -0.5).frame().as_deref(),
            Some(r#"{"position":0.0,"type":"pause"}"#)
        );
        assert_eq!(Say::Did(Action::Seek, f64::NAN).frame(), None);
        assert_eq!(
            Say::WhereAreWe.frame().as_deref(),
            Some(r#"{"type":"state"}"#)
        );
    }
}
