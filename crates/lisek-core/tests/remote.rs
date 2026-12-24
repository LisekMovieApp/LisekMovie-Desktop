//! The notification socket against a small server on this machine.

use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use lisek_core::remote::{self, Command, Event, Refusal, State};
use lisek_core::{ApiClient, ClientInfo, ServerAddress, SessionToken};
use serde_json::{Value, json};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::Message as Frame;

/// Answers `hello` and `me`; hands over the sockets it is asked for.
async fn server(
    features: Value,
    signed_in: impl Fn(usize) -> bool + Send + 'static,
) -> (String, mpsc::Receiver<WebSocketStream<TcpStream>>) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}", listener.local_addr().unwrap());
    let (sockets, received) = mpsc::channel(4);
    tokio::spawn(async move {
        let mut asked = 0;
        loop {
            let (mut stream, _) = listener.accept().await.unwrap();
            let mut head = [0u8; 4096];
            let read = stream.peek(&mut head).await.unwrap();
            let head = String::from_utf8_lossy(&head[..read]).into_owned();
            if head.starts_with("GET /api/notifications/socket ") {
                assert!(
                    !head.to_lowercase().contains("authorization"),
                    "the token goes in the first frame"
                );
                let socket = tokio_tungstenite::accept_async(stream).await.unwrap();
                let _ = sockets.send(socket).await;
                continue;
            }
            let (status, body) = if head.starts_with("GET /api/client/hello ") {
                let hello = json!({"product": "lisek-server", "features": features});
                ("200 OK", hello)
            } else {
                asked += 1;
                if signed_in(asked) {
                    ("200 OK", me())
                } else {
                    ("401 Unauthorized", json!({"error_code": "invalid_token"}))
                }
            };
            let _ = stream.read(&mut [0u8; 4096]).await;
            let body = body.to_string();
            let answer = format!(
                "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            stream.write_all(answer.as_bytes()).await.unwrap();
        }
    });
    (url, received)
}

fn me() -> Value {
    json!({"id": "11111111-1111-1111-1111-111111111111", "username": "ola", "email": null,
        "is_admin": false, "disabled": false, "must_change_password": false, "ui_language": "pl",
        "created_at": "2026-01-01T00:00:00Z", "server_language": "pl"})
}

fn client(url: &str) -> ApiClient {
    let info = ClientInfo::new("test", "test", "test");
    ApiClient::new(ServerAddress::parse(url).unwrap(), info)
        .unwrap()
        .with_token(SessionToken::new("secret"))
}

/// A test that waits for nothing fails instead of hanging.
async fn soon<T>(what: impl Future<Output = T>) -> T {
    tokio::time::timeout(Duration::from_secs(10), what)
        .await
        .expect("took too long")
}

async fn json_frame(socket: &mut WebSocketStream<TcpStream>) -> Value {
    let frame = soon(socket.next()).await.unwrap().unwrap();
    serde_json::from_str(frame.to_text().unwrap()).unwrap()
}

async fn send(socket: &mut WebSocketStream<TcpStream>, frame: Value) {
    socket.send(Frame::text(frame.to_string())).await.unwrap();
}

fn command(n: u8, name: &str) -> Value {
    json!({"type": "remote_command", "v": 1, "id": format!("1a2b3c4d-0000-4000-8000-0000000000{n:02}"), "command": name})
}

#[tokio::test]
async fn commands_are_handed_over_and_answered() {
    let (url, mut sockets) = server(json!(["remote_commands"]), |_| true).await;
    let (events, mut received) = mpsc::channel(4);
    let listening = tokio::spawn(remote::listen(client(&url), "desktop", events));

    let mut socket = soon(sockets.recv()).await.unwrap();
    let login = json_frame(&mut socket).await;
    assert_eq!(login["token"], "secret");
    assert_eq!(login["app"], "desktop");
    assert_eq!(login["remote"].as_array().unwrap().len(), 7);

    send(&mut socket, json!({"type": "ready"})).await;
    send(
        &mut socket,
        json!({"type": "library_changed", "items": [], "count": 0}),
    )
    .await;
    send(&mut socket, command(1, "pause")).await;
    let Some(Event::Command(request)) = soon(received.recv()).await else {
        panic!("no command");
    };
    assert_eq!(request.command, Command::Pause);
    request.answer(Ok(State::Paused));
    let answer = json_frame(&mut socket).await;
    assert_eq!(
        (&answer["ok"], &answer["state"]),
        (&json!(true), &json!("paused"))
    );

    // The same id again is not carried out; an unknown command is refused.
    send(&mut socket, command(1, "pause")).await;
    send(&mut socket, command(2, "dance")).await;
    let answer = json_frame(&mut socket).await;
    assert_eq!(answer["id"], command(2, "")["id"]);
    assert_eq!(answer["error"], "unsupported");
    send(&mut socket, command(3, "resume")).await;
    let Some(Event::Command(request)) = soon(received.recv()).await else {
        panic!("no command");
    };
    assert_eq!(request.command, Command::Resume);
    request.answer(Err(Refusal::NothingPlaying));
    assert_eq!(json_frame(&mut socket).await["error"], "nothing_playing");

    // The app stops listening: the socket closes.
    drop(received);
    soon(listening).await.unwrap();
}

#[tokio::test]
async fn a_lost_connection_is_opened_again() {
    let (url, mut sockets) = server(json!(["remote_commands"]), |_| true).await;
    let (events, _received) = mpsc::channel(4);
    tokio::spawn(remote::listen(client(&url), "desktop", events));
    drop(soon(sockets.recv()).await.unwrap());
    let mut again = soon(sockets.recv()).await.unwrap();
    assert_eq!(json_frame(&mut again).await["token"], "secret");
}

#[tokio::test]
async fn an_ended_session_is_told_apart() {
    // Signed in at first; refused when asked after `signed_out`.
    let (url, mut sockets) = server(json!(["remote_commands"]), |asked| asked == 1).await;
    let (events, mut received) = mpsc::channel(4);
    tokio::spawn(remote::listen(client(&url), "desktop", events));
    let mut socket = soon(sockets.recv()).await.unwrap();
    send(&mut socket, json!({"type": "signed_out"})).await;
    assert!(matches!(
        soon(received.recv()).await,
        Some(Event::SignedOut)
    ));
}

#[tokio::test]
async fn older_servers_are_left_alone() {
    let (url, _sockets) = server(json!(["password_login"]), |_| true).await;
    let (events, _received) = mpsc::channel(4);
    soon(remote::listen(client(&url), "desktop", events)).await;
}
