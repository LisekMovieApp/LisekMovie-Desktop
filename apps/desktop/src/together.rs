//! Watching together: this player's place in a room. The player asks here
//! what to do with what the room says; what the user does is told to the
//! room.

use std::hash::{Hash, Hasher};
use std::time::Instant;

use iced::Subscription;
use iced::futures::{SinkExt, Stream};
use tokio::sync::mpsc;

use lisek_core::ApiClient;
use lisek_core::together::{self, Action, Event, Refusal, Say};

#[derive(Debug, Clone)]
pub enum Message {
    /// The way to the room is open.
    Ready(mpsc::UnboundedSender<Say>),
    Heard(Event),
}

/// Where the room is.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Place {
    pub playing: bool,
    position: f64,
    known_at: Instant,
}

impl Place {
    fn new(playing: bool, position: f64) -> Self {
        Self {
            playing,
            position,
            known_at: Instant::now(),
        }
    }

    /// The position now: a playing room moves on.
    pub fn position(&self) -> f64 {
        if self.playing {
            self.position + self.known_at.elapsed().as_secs_f64()
        } else {
            self.position
        }
    }
}

#[derive(Debug)]
pub struct InRoom {
    pub code: String,
    pub members: Vec<String>,
    pub connected: bool,
    pub refused: Option<Refusal>,
    say: Option<mpsc::UnboundedSender<Say>>,
    /// Told before the player could follow.
    pub waiting: Option<Place>,
    /// The picture was stopped until it is known where the room is.
    pub held: bool,
}

impl InRoom {
    pub fn new(code: String) -> Self {
        Self {
            code,
            members: Vec::new(),
            connected: false,
            refused: None,
            say: None,
            waiting: None,
            held: false,
        }
    }

    pub fn did(&self, action: Action, position: f64) {
        self.say(Say::Did(action, position));
    }

    /// Asks where the room is (after the stream was opened again).
    pub fn ask(&self) {
        self.say(Say::WhereAreWe);
    }

    fn say(&self, what: Say) {
        // Without a connection there is nobody to tell.
        if self.connected
            && let Some(say) = &self.say
        {
            let _ = say.send(what);
        }
    }

    /// Takes a message in; returns where the player has to be, whether
    /// somebody has just done something, and who did what.
    pub fn hear(&mut self, message: Message) -> Heard {
        let names = |members: Vec<together::Member>| {
            members.into_iter().map(|m| m.username).collect::<Vec<_>>()
        };
        match message {
            Message::Ready(say) => self.say = Some(say),
            Message::Heard(Event::Joined(room)) => {
                self.connected = true;
                self.refused = None;
                self.members = names(room.members);
                return Heard::Be(Place::new(room.playing, room.position), true);
            }
            Message::Heard(Event::Members(members)) => self.members = names(members),
            Message::Heard(Event::State { playing, position }) => {
                return Heard::Be(Place::new(playing, position), false);
            }
            Message::Heard(Event::Did {
                action,
                position,
                by,
            }) => return Heard::Did(action, position, by),
            Message::Heard(Event::Lost) => self.connected = false,
            Message::Heard(Event::Refused(refusal)) => {
                self.connected = false;
                self.refused = Some(refusal);
                self.waiting = None;
                return Heard::Refused;
            }
        }
        Heard::Nothing
    }

    pub fn wait_for(&mut self, playing: bool, position: f64) {
        self.waiting = Some(Place::new(playing, position));
    }

    pub fn subscription(&self, client: &ApiClient) -> Subscription<Message> {
        if self.refused.is_some() {
            return Subscription::none();
        }
        let seat = Seat {
            code: self.code.clone(),
            client: client.clone(),
        };
        Subscription::run_with(seat, sit)
    }
}

pub enum Heard {
    Nothing,
    /// Be there; `true`: also for a small difference.
    Be(Place, bool),
    Did(Action, f64, String),
    Refused,
}

struct Seat {
    code: String,
    client: ApiClient,
}

impl Hash for Seat {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.code.hash(state);
        self.client.address().as_str().hash(state);
    }
}

fn sit(seat: &Seat) -> impl Stream<Item = Message> + use<> {
    let (client, code) = (seat.client.clone(), seat.code.clone());
    iced::stream::channel(16, async move |mut out| {
        let (say, says) = mpsc::unbounded_channel();
        if out.send(Message::Ready(say)).await.is_err() {
            return;
        }
        let (events, mut received) = mpsc::channel(16);
        let forward = async {
            while let Some(event) = received.recv().await {
                if out.send(Message::Heard(event)).await.is_err() {
                    break;
                }
            }
        };
        iced::futures::join!(together::join(client, code, says, events), forward);
        // The room refused this member: nothing more to hear.
        std::future::pending::<()>().await;
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use lisek_core::together::{Member, Room};

    #[test]
    fn nothing_is_said_before_joining() {
        let (say, mut said) = mpsc::unbounded_channel();
        let mut room = InRoom::new("ABC234".into());
        room.hear(Message::Ready(say));
        room.did(Action::Play, 1.0);
        assert!(said.try_recv().is_err());
        let joined = Room {
            code: "ABC234".into(),
            item_id: "i".into(),
            title: String::new(),
            members: vec![Member {
                username: "ola".into(),
            }],
            playing: false,
            position: 12.0,
        };
        let Heard::Be(place, true) = room.hear(Message::Heard(Event::Joined(joined))) else {
            panic!("no place");
        };
        assert_eq!((place.playing, place.position()), (false, 12.0));
        assert_eq!(room.members, ["ola"]);
        room.did(Action::Play, 12.0);
        assert_eq!(said.try_recv().ok(), Some(Say::Did(Action::Play, 12.0)));
        room.hear(Message::Heard(Event::Lost));
        room.ask();
        assert!(said.try_recv().is_err());
    }

    #[test]
    fn a_playing_room_moves_on() {
        let place = Place {
            playing: true,
            position: 10.0,
            known_at: Instant::now() - std::time::Duration::from_secs(5),
        };
        assert!((place.position() - 15.0).abs() < 0.5);
    }
}
