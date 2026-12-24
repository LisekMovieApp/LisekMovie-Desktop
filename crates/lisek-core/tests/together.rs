//! Watching together against a small server on this machine.

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use lisek_core::together::{self, Action, Event, Refusal, Say};
use lisek_core::{ApiClient, ClientInfo, ServerAddress, SessionToken};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message as Frame;

type Socket = WebSocketStream<TcpStream>;

/// Answers `me`; hands over the room sockets.
async fn server() -> (ApiClient, mpsc::Receiver<Socket>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (sockets, received) = mpsc::channel(4);
    tokio::spawn(async move {
        loop {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut head = [0u8; 4096];
            let read = stream.peek(&mut head).await.unwrap();
            if head[..read].starts_with(b"GET /api/syncplay/socket ") {
                let socket = tokio_tungstenite::accept_async(stream).await.unwrap();
                let _ = sockets.send(socket).await;
                continue;
            }
            let _ = stream.read(&mut head).await;
            let body = json!({"id": "11111111-1111-1111-1111-111111111111", "username": "ola",
                "email": null, "is_admin": false, "disabled": false, "must_change_password": false,
                "ui_language": "pl", "created_at": "2026-01-01T00:00:00Z", "server_language": "pl"})
            .to_string();
            let answer = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(answer.as_bytes()).await.unwrap();
        }
    });
    let client = ApiClient::new(
        ServerAddress::parse(&url).unwrap(),
        ClientInfo::new("test", "test", "test"),
    )
    .unwrap()
    .with_token(SessionToken::new("secret"));
    (client, received)
}

async fn soon<T>(what: impl Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(10), what)
        .await
        .expect("took too long")
}

async fn heard(socket: &mut Socket) -> Value {
    let frame = soon(socket.next()).await.unwrap().unwrap();
    serde_json::from_str(frame.to_text().unwrap()).unwrap()
}

async fn tell(socket: &mut Socket, frame: Value) {
    socket.send(Frame::text(frame.to_string())).await.unwrap();
}

fn joined(position: f64) -> Value {
    json!({"type": "joined", "code": "ABC234", "item_id": "i", "title": "Film",
        "members": [{"user_id": "u", "username": "ola"}], "playing": true, "position": position})
}

#[tokio::test]
async fn a_member_hears_and_is_heard() {
    let (client, mut sockets) = server().await;
    let (say, says) = mpsc::unbounded_channel();
    let (events, mut received) = mpsc::channel(8);
    let member = tokio::spawn(together::join(client, "ABC234".into(), says, events));

    let mut socket = soon(sockets.recv()).await.unwrap();
    assert_eq!(
        heard(&mut socket).await,
        json!({"token": "secret", "code": "ABC234"})
    );
    tell(&mut socket, joined(5.0)).await;
    let Some(Event::Joined(room)) = soon(received.recv()).await else {
        panic!("not in the room");
    };
    assert_eq!((room.members.len(), room.position), (1, 5.0));

    say.send(Say::Did(Action::Pause, 6.5)).unwrap();
    assert_eq!(
        heard(&mut socket).await,
        json!({"type": "pause", "position": 6.5})
    );
    tell(
        &mut socket,
        json!({"type": "command", "action": "play", "position": 6.5, "by": "jan"}),
    )
    .await;
    assert_eq!(
        soon(received.recv()).await,
        Some(Event::Did {
            action: Action::Play,
            position: 6.5,
            by: "jan".into()
        })
    );

    // The connection breaks: it is made again, and nothing done meanwhile
    // is told to the room.
    drop(socket);
    assert_eq!(soon(received.recv()).await, Some(Event::Lost));
    say.send(Say::Did(Action::Seek, 1.0)).unwrap();
    let mut socket = soon(sockets.recv()).await.unwrap();
    assert_eq!(heard(&mut socket).await["code"], "ABC234");
    tell(&mut socket, joined(9.0)).await;
    assert!(matches!(
        soon(received.recv()).await,
        Some(Event::Joined(room)) if room.position == 9.0
    ));

    // Leaving closes the connection.
    drop(received);
    soon(member).await.unwrap();
    assert!(matches!(
        soon(socket.next()).await,
        Some(Ok(Frame::Close(_))) | None
    ));
}

#[tokio::test]
async fn a_closed_room_is_not_tried_again() {
    let (client, mut sockets) = server().await;
    let (_say, says) = mpsc::unbounded_channel();
    let (events, mut received) = mpsc::channel(8);
    let member = tokio::spawn(together::join(client, "ABC234".into(), says, events));
    let mut socket = soon(sockets.recv()).await.unwrap();
    heard(&mut socket).await;
    tell(
        &mut socket,
        json!({"type": "error", "code": "room_not_found"}),
    )
    .await;
    assert_eq!(
        soon(received.recv()).await,
        Some(Event::Refused(Refusal::NotFound))
    );
    soon(member).await.unwrap();
}
