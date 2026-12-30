//! API client against a local mock server (no network, no real server).

use std::sync::Arc;

use lisek_core::{
    ApiClient, ApiError, ApiLevel, ClientInfo, ConnectError, ErrorKind, ServerAddress, Session,
    SessionToken, TokenKeeper, Tokens, connect,
};
use serde_json::json;
use wiremock::matchers::{body_partial_json, header_regex, method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

fn info() -> ClientInfo {
    ClientInfo::new("LisekMovie Desktop", "test-host", "dev-1")
}

fn user() -> serde_json::Value {
    json!({
        "id": "11111111-1111-1111-1111-111111111111",
        "username": "alice",
        "email": null,
        "is_admin": false,
        "disabled": false,
        "must_change_password": false,
        "ui_language": "pl",
        "created_at": "2026-01-01T00:00:00Z"
    })
}

async fn lisek_server() -> MockServer {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/health"))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(
                json!({"status":"ok","service":"lisek-server","version":"1.0.0-beta"}),
            ),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/status"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"setup_required":false,"database_connected":true})),
        )
        .mount(&server)
        .await;
    server
}

fn client(server: &MockServer) -> ApiClient {
    ApiClient::new(ServerAddress::parse(&server.uri()).unwrap(), info()).unwrap()
}

#[tokio::test]
async fn connect_detects_legacy_server() {
    let server = lisek_server().await;
    // Typed without scheme: https fails (plain HTTP port), http works.
    let typed = server.uri().trim_start_matches("http://").to_owned();
    let probe = connect(&typed, &info()).await.unwrap();
    assert_eq!(probe.api_level, ApiLevel::Legacy0);
    assert_eq!(probe.identity.version, "1.0.0-beta");
    assert_eq!(probe.identity.address.as_str(), server.uri());
    assert!(probe.is_ready());
}

#[tokio::test]
async fn connect_rejects_other_services() {
    let server = MockServer::start().await;
    Mock::given(method("GET"))
        .and(path("/api/health"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"status":"ok"})))
        .mount(&server)
        .await;
    let error = connect(&server.uri(), &info()).await.unwrap_err();
    assert_eq!(error.main_error(), Some(&ApiError::NotLisekServer));
}

#[tokio::test]
async fn connect_reports_bad_input() {
    let error = connect("ftp://x", &info()).await.unwrap_err();
    assert!(matches!(error, ConnectError::InvalidAddress(_)));
}

#[tokio::test]
async fn login_sends_client_info_and_keeps_token() {
    let server = lisek_server().await;
    Mock::given(method("POST"))
        .and(path("/api/auth/login"))
        .and(body_partial_json(json!({
            "username": "alice",
            "password": "pw",
            "client": "LisekMovie Desktop",
            "device": "test-host",
            "device_id": "dev-1",
            "client_version": lisek_core::VERSION,
        })))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({"token":"tok-1","user":user()})),
        )
        .mount(&server)
        .await;
    let expected_auth = format!(
        "LisekMovie Client=\"LisekMovie Desktop\", Device=\"test-host\", DeviceId=\"dev-1\", Version=\"{}\", Token=\"tok-1\"",
        lisek_core::VERSION
    );
    Mock::given(method("GET"))
        .and(path("/api/auth/me"))
        .and(move |req: &wiremock::Request| {
            req.headers
                .get("authorization")
                .and_then(|v| v.to_str().ok())
                == Some(expected_auth.as_str())
        })
        .respond_with(ResponseTemplate::new(200).set_body_json({
            let mut me = user();
            me["server_language"] = json!("pl");
            me["avatar_url"] = json!(null);
            me
        }))
        .mount(&server)
        .await;

    let mut client = client(&server);
    let login = client.login(" alice ", "pw").await.unwrap();
    assert_eq!(login.user.username, "alice");
    assert_eq!(client.token(), Some(SessionToken::new("tok-1")));
    let me = client.me().await.unwrap();
    assert_eq!(me.server_language, "pl");
}

#[tokio::test]
async fn wrong_password_and_rate_limit() {
    let server = lisek_server().await;
    Mock::given(method("POST"))
        .and(path("/api/auth/login"))
        .and(body_partial_json(json!({"username": "alice"})))
        .respond_with(ResponseTemplate::new(401).set_body_json(
            json!({"error_code":"invalid_credentials","message":"Invalid username or password"}),
        ))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/auth/login"))
        .and(body_partial_json(json!({"username": "bob"})))
        .respond_with(
            ResponseTemplate::new(429)
                .insert_header("retry-after", "30")
                .set_body_json(json!({"error_code":"too_many_attempts","message":"later"})),
        )
        .mount(&server)
        .await;
    let mut c = client(&server);
    let e = c.login("alice", "bad").await.unwrap_err();
    assert_eq!(e.kind(), ErrorKind::InvalidCredentials);
    assert!(c.token().is_none());
    let e = c.login("bob", "bad").await.unwrap_err();
    assert_eq!(e.kind(), ErrorKind::RateLimited);
    assert_eq!(e.retry_after(), Some(std::time::Duration::from_secs(30)));
}

#[tokio::test]
async fn expired_session_and_non_json_errors() {
    let server = lisek_server().await;
    Mock::given(method("GET"))
        .and(path("/api/auth/me"))
        .respond_with(
            ResponseTemplate::new(401).set_body_json(json!({"error_code":"invalid_token"})),
        )
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/libraries"))
        .respond_with(ResponseTemplate::new(502).set_body_string("<html>Bad Gateway</html>"))
        .mount(&server)
        .await;
    let c = client(&server).with_token(SessionToken::new("old"));
    assert_eq!(c.me().await.unwrap_err().kind(), ErrorKind::SessionExpired);
    let e = c
        .get_json::<serde_json::Value>("api/libraries")
        .await
        .unwrap_err();
    assert_eq!(e.kind(), ErrorKind::ServerFailure);
}

#[tokio::test]
async fn calls_without_session_fail_locally() {
    let server = lisek_server().await;
    let c = client(&server);
    assert_eq!(c.me().await.unwrap_err(), ApiError::NotSignedIn);
    assert!(server.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn logout_drops_token_even_if_session_is_gone() {
    let server = lisek_server().await;
    Mock::given(method("POST"))
        .and(path("/api/auth/logout"))
        .respond_with(ResponseTemplate::new(401))
        .mount(&server)
        .await;
    let mut c = client(&server).with_token(SessionToken::new("t"));
    c.logout().await.unwrap();
    assert!(c.token().is_none());
}

#[tokio::test]
async fn unreachable_server_is_a_connection_error() {
    // Port 9 (discard) on loopback is closed on CI runners and dev machines.
    let c = ApiClient::new(ServerAddress::parse("http://127.0.0.1:9").unwrap(), info()).unwrap();
    assert_eq!(c.health().await.unwrap_err().kind(), ErrorKind::Connection);
}

// ---- playback ---------------------------------------------------------------

fn signed_in(server: &MockServer) -> ApiClient {
    client(server).with_token(SessionToken::new("tok"))
}

#[tokio::test]
async fn playback_start_progress_stop() {
    use lisek_core::{ClientCapabilities, PlaybackProgress, ProgressEvent, StartRequest};

    let server = lisek_server().await;
    Mock::given(method("POST"))
        .and(path("/api/media/item-1/playback"))
        .and(body_partial_json(
            json!({"client": {"hls": "native"}, "start_position_seconds": 0.0}),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "session_id": "sess-1", "item_id": "item-1", "title": "Film",
            "stream_url": "/api/playback/sess-1/stream?ticket=TICKET",
            "position_seconds": 0.0, "time_offset_seconds": 0, "mode": "direct_play",
            "hls": false, "reasons": [], "delivered": {"video_codec": "h264", "width": 1280,
            "height": 720, "video_copied": true, "tone_mapped": false, "audio_copied": true},
            "audio_tracks": [], "subtitle_tracks": []
        })))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/telemetry/playback-progress"))
        .and(body_partial_json(
            json!({"session_id": "sess-1", "event": "play"}),
        ))
        .respond_with(ResponseTemplate::new(200).set_body_json(
            json!({"resume_position_seconds": 12.0, "watched": false, "next_report_seconds": 20}),
        ))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("DELETE"))
        .and(path("/api/playback/sess-1"))
        .respond_with(ResponseTemplate::new(404))
        .expect(1)
        .mount(&server)
        .await;

    let api = signed_in(&server);
    let started = api
        .start_playback(
            "item-1",
            &StartRequest {
                client: Some(ClientCapabilities::desktop(2, (1920, 1080))),
                start_position_seconds: Some(0.0),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(started.session_id, "sess-1");
    let url = api.stream_url(&started.stream_url);
    assert_eq!(url.path(), "/api/playback/sess-1/stream");
    assert_eq!(url.query(), Some("ticket=TICKET"));

    let ack = api
        .report_progress(&PlaybackProgress {
            session_id: started.session_id.clone(),
            position_seconds: 12.0,
            duration_seconds: 100.0,
            paused: false,
            event: ProgressEvent::Play,
            buffered_seconds: None,
            dropped_frames: None,
        })
        .await
        .unwrap();
    assert_eq!(ack.heartbeat().as_secs(), 20);
    // An unknown session counts as stopped.
    api.stop_playback("sess-1").await.unwrap();
}

#[tokio::test]
async fn next_episode_none_at_series_end() {
    let server = lisek_server().await;
    Mock::given(method("GET"))
        .and(path("/api/media/ep-1/next"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "ep-2", "title": "Serial", "season": 1, "episode": 2,
            "poster_url": "/p", "backdrop_url": "/b"
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/media/ep-9/next"))
        .respond_with(ResponseTemplate::new(204))
        .mount(&server)
        .await;
    let api = signed_in(&server);
    let next = api.next_episode("ep-1").await.unwrap().unwrap();
    assert_eq!((next.season, next.episode), (1, 2));
    assert!(api.next_episode("ep-9").await.unwrap().is_none());
}

// ---- stream proxy -----------------------------------------------------------

/// Minimal HTTP/1.1 GET over a raw socket (what a media engine does).
async fn raw_get(url: &str, range: Option<&str>) -> (String, Vec<u8>) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    let url = url::Url::parse(url).unwrap();
    let mut stream = tokio::net::TcpStream::connect((url.host_str().unwrap(), url.port().unwrap()))
        .await
        .unwrap();
    let target = match url.query() {
        Some(q) => format!("{}?{q}", url.path()),
        None => url.path().to_owned(),
    };
    let range = range.map_or(String::new(), |r| format!("Range: {r}\r\n"));
    let request = format!("GET {target} HTTP/1.1\r\nHost: x\r\n{range}\r\n");
    stream.write_all(request.as_bytes()).await.unwrap();
    let mut answer = Vec::new();
    stream.read_to_end(&mut answer).await.unwrap();
    let split = answer.windows(4).position(|w| w == b"\r\n\r\n").unwrap();
    let head = String::from_utf8_lossy(&answer[..split]).into_owned();
    (head, answer[split + 4..].to_vec())
}

#[tokio::test]
async fn stream_proxy_forwards_range_and_hides_server() {
    use wiremock::matchers::{header, query_param};

    let server = lisek_server().await;
    Mock::given(method("GET"))
        .and(path("/api/playback/s1/stream"))
        .and(query_param("ticket", "T"))
        .and(header("range", "bytes=2-5"))
        .respond_with(
            ResponseTemplate::new(206)
                .insert_header("content-range", "bytes 2-5/10")
                .insert_header("content-type", "video/mp4")
                .set_body_bytes(b"2345".to_vec()),
        )
        .expect(1)
        .mount(&server)
        .await;

    let api = signed_in(&server);
    let proxy = lisek_core::StreamProxy::start(&api).await.unwrap();
    let local = proxy.local_url("/api/playback/s1/stream?ticket=T");
    assert!(local.starts_with("http://127.0.0.1:"));

    let (head, body) = raw_get(&local, Some("bytes=2-5")).await;
    assert!(head.starts_with("HTTP/1.1 206"), "{head}");
    assert!(head.contains("content-range: bytes 2-5/10"), "{head}");
    assert_eq!(body, b"2345");

    // Without the secret path segment the proxy answers nothing useful.
    let base = local.split('/').take(3).collect::<Vec<_>>().join("/");
    let (head, _) = raw_get(&format!("{base}/api/playback/s1/stream?ticket=T"), None).await;
    assert!(head.starts_with("HTTP/1.1 404"), "{head}");
}

#[tokio::test]
async fn stream_proxy_with_session_adds_header() {
    use wiremock::matchers::header_regex;

    let server = lisek_server().await;
    Mock::given(method("GET"))
        .and(path("/api/music/tracks/t1/stream"))
        .and(header_regex("authorization", "Token=\"tok\""))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(b"ok".to_vec()))
        .expect(1)
        .mount(&server)
        .await;

    let api = signed_in(&server);
    // The plain proxy does not send the session.
    let plain = lisek_core::StreamProxy::start(&api).await.unwrap();
    let (head, _) = raw_get(&plain.local_url("/api/music/tracks/t1/stream"), None).await;
    assert!(head.starts_with("HTTP/1.1 404"), "{head}");

    let proxy = lisek_core::StreamProxy::start_with_session(&api)
        .await
        .unwrap();
    let local = proxy.local_url("/api/music/tracks/t1/stream");
    assert!(!local.contains("tok"));
    let (head, body) = raw_get(&local, None).await;
    assert!(head.starts_with("HTTP/1.1 200"), "{head}");
    assert_eq!(body, b"ok");
}

#[tokio::test]
async fn item_state_and_person() {
    let server = lisek_server().await;
    Mock::given(method("GET"))
        .and(path("/api/media/m1/state"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"watched": true, "favorite": false, "position_seconds": 3})),
        )
        .mount(&server)
        .await;
    Mock::given(method("PUT"))
        .and(path("/api/media/m1/state"))
        .and(body_partial_json(json!({"favorite": true})))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("PUT"))
        .and(path("/api/media/s1/seasons/2/state"))
        .and(body_partial_json(json!({"watched": true})))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/people/p1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "id": "p1", "name": "Ann Actor", "tmdb_url": "https://x", "age": 40,
            "filmography": [{"item": {"id": "m1", "title": "Film", "item_type": "movie"},
                             "roles": ["Actor"], "character": "Hero"}]
        })))
        .mount(&server)
        .await;

    let api = signed_in(&server);
    let flags = api.item_state("m1").await.unwrap();
    assert!(flags.watched && !flags.favorite);
    api.set_item_state("m1", lisek_core::FlagsUpdate::favorite(true))
        .await
        .unwrap();
    api.set_season_state("s1", 2, lisek_core::FlagsUpdate::watched(true))
        .await
        .unwrap();
    let person = api.person("p1").await.unwrap();
    assert_eq!(person.name, "Ann Actor");
    assert_eq!(person.filmography[0].item.title, "Film");
    assert_eq!(person.filmography[0].character.as_deref(), Some("Hero"));
}

#[tokio::test]
async fn music_lists_album_like_and_lyrics() {
    use wiremock::matchers::query_param;

    let server = lisek_server().await;
    Mock::given(method("GET"))
        .and(path("/api/music/lib/albums"))
        .and(query_param("q", "rock"))
        .and(query_param("limit", "50"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            {"id": "a1", "title": "Album", "artist": "Band", "track_count": 2, "has_cover": true}
        ])))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/music/albums/a1"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "album": {"id": "a1", "title": "Album"},
            "tracks": [{"id": "t1", "title": "One", "native": false, "track_number": 1}]
        })))
        .mount(&server)
        .await;
    Mock::given(method("PUT"))
        .and(path("/api/music/tracks/t1/like"))
        .and(body_partial_json(json!({"liked": true})))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/music/tracks/t2/lyrics"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/activity/heartbeat"))
        .and(body_partial_json(
            json!({"kind": "music", "subject_id": "t1", "playing": true}),
        ))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;

    let api = signed_in(&server);
    let albums = api
        .music_albums(
            "lib",
            &lisek_core::MusicQuery {
                q: Some(" rock ".into()),
                limit: Some(50),
                ..Default::default()
            },
        )
        .await
        .unwrap();
    assert_eq!(
        albums[0].cover_url().as_deref(),
        Some("/api/music/albums/a1/cover")
    );
    let album = api.album("a1").await.unwrap();
    assert!(!album.tracks[0].native);
    api.like_track("t1", true).await.unwrap();
    assert_eq!(api.lyrics("t2").await.unwrap(), None);
    api.music_heartbeat(&lisek_core::MusicHeartbeat::new(
        "t1",
        12.0,
        Some(200.0),
        true,
    ))
    .await
    .unwrap();
}

#[tokio::test]
async fn playlists_trickplay_language_and_avatar() {
    let server = lisek_server().await;
    let pl = "22222222-2222-2222-2222-222222222222";
    Mock::given(method("PUT"))
        .and(path(format!("/api/music/playlists/{pl}")))
        .and(body_partial_json(json!({"track_ids": ["t-2"]})))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/media/m-1/trickplay"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "interval_seconds": 10, "width": 320, "height": 180, "columns": 10,
            "rows": 10, "count": 42, "sheets": ["/api/media/m-1/trickplay/0"]
        })))
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/media/m-2/trickplay"))
        .respond_with(
            ResponseTemplate::new(404).set_body_json(json!({"error": "trickplay_not_ready"})),
        )
        .mount(&server)
        .await;
    let mut me = user();
    me["ui_language"] = json!("en");
    me["server_language"] = json!("pl");
    Mock::given(method("PUT"))
        .and(path("/api/users/me/language"))
        .and(body_partial_json(json!({"ui_language": "en"})))
        .respond_with(ResponseTemplate::new(200).set_body_json(me))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/users/me/avatar"))
        .and(wiremock::matchers::header("content-type", "image/png"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"avatar_url": "/api/users/u/avatar?v=2"})),
        )
        .mount(&server)
        .await;
    Mock::given(method("DELETE"))
        .and(path("/api/users/me/avatar"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({"avatar_url": null})))
        .mount(&server)
        .await;

    let client = client(&server).with_token(SessionToken::new("tok"));
    client
        .update_playlist(pl, None, Some(&["t-2".to_owned()]))
        .await
        .unwrap();
    let manifest = client.trickplay("m-1").await.unwrap().unwrap();
    assert_eq!(manifest.count, 42);
    assert_eq!(manifest.tile_at(25.0).map(|t| t.x), Some(640));
    assert_eq!(client.trickplay("m-2").await.unwrap(), None);
    let me = client.set_language("en").await.unwrap();
    assert_eq!(me.user.ui_language, "en");
    let url = client
        .upload_avatar(vec![0x89, b'P', b'N', b'G'], "image/png")
        .await
        .unwrap();
    assert_eq!(url.as_deref(), Some("/api/users/u/avatar?v=2"));
    client.delete_avatar().await.unwrap();
}

#[tokio::test]
async fn download_ticket_and_resume() {
    use lisek_core::DownloadEnd;
    use std::sync::atomic::AtomicBool;
    let server = lisek_server().await;
    let data: Vec<u8> = (0..200_000u32).map(|i| (i % 251) as u8).collect();
    Mock::given(method("POST"))
        .and(path("/api/media/m-1/download-ticket"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "url": "/api/media/m-1/download?ticket=t1", "file_name": "Film (2026).mkv",
            "size_bytes": data.len(), "expires_in": 3600
        })))
        .mount(&server)
        .await;
    // Resume from byte 50 000.
    Mock::given(method("GET"))
        .and(path("/api/media/m-1/download"))
        .and(wiremock::matchers::header("range", "bytes=50000-"))
        .respond_with(
            ResponseTemplate::new(206)
                .insert_header(
                    "content-range",
                    format!("bytes 50000-199999/{}", data.len()),
                )
                .set_body_bytes(data[50_000..].to_vec()),
        )
        .expect(1)
        .mount(&server)
        .await;
    let client = client(&server).with_token(SessionToken::new("tok"));
    let ticket = client.download_ticket("m-1").await.unwrap();
    assert_eq!(ticket.file_name, "Film (2026).mkv");
    let dir = std::env::temp_dir().join(format!("lisek-dl-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let part = dir.join("film.part");
    std::fs::write(&part, &data[..50_000]).unwrap();
    let mut last = (0, 0);
    let end = client
        .download_to(&ticket, &part, &AtomicBool::new(false), |d, t| {
            last = (d, t)
        })
        .await
        .unwrap();
    assert_eq!(end, DownloadEnd::Complete);
    assert_eq!(last, (200_000, 200_000));
    assert_eq!(std::fs::read(&part).unwrap(), data);
    std::fs::remove_dir_all(&dir).unwrap();
}

// ---- server API 1 (LisekMovie server, Faza 37) -----------------------------

#[tokio::test]
async fn every_request_introduces_the_app() {
    let server = lisek_server().await;
    let platform = ClientInfo::current_platform();
    let arch = ClientInfo::current_arch();
    Mock::given(method("GET"))
        .and(path("/api/client/hello"))
        .and(move |req: &wiremock::Request| {
            let h = |k: &str| req.headers.get(k).and_then(|v| v.to_str().ok()).map(str::to_owned);
            h("x-lisek-client").as_deref() == Some("LisekMovie Desktop")
                && h("x-lisek-client-version").as_deref() == Some(lisek_core::VERSION)
                && h("x-lisek-platform") == Some(platform.clone())
                && h("x-lisek-arch") == Some(arch.clone())
                && h("x-lisek-device-id").as_deref() == Some("dev-1")
                && h("x-lisek-device-name").as_deref() == Some("test-host")
        })
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "product": "lisek-server",
            "server_id": "7f0c0000-0000-0000-0000-000000000001",
            "server_name": "Dom",
            "version": "1.1.0",
            "api_version": 1,
            "features": ["device_code", "refresh_tokens"],
            "client": {"app": "desktop", "platform": "windows", "status": "update_recommended",
                       "recommended_version": "9.9.9", "update_url": "https://example.com", "message": null},
            "something_new": true
        })))
        .mount(&server)
        .await;
    let hello = client(&server)
        .hello()
        .await
        .unwrap()
        .expect("API 1 server");
    assert_eq!(hello.server_name.as_deref(), Some("Dom"));
    assert_eq!(hello.api_version, Some(1));
    assert!(hello.has_device_code());
    assert_eq!(hello.client.status.as_deref(), Some("update_recommended"));
}

#[tokio::test]
async fn simultaneous_cards_and_features_share_one_hello() {
    let server = lisek_server().await;
    Mock::given(method("GET"))
        .and(path("/api/client/hello"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_delay(std::time::Duration::from_millis(40))
                .set_body_json(json!({
                    "product": "lisek-server",
                    "features": ["image_variants"],
                    "image_variants": [320, 640]
                })),
        )
        .expect(1)
        .mount(&server)
        .await;
    let api = client(&server);
    let other = api.clone();
    let (a, b, flags) = tokio::join!(api.image_steps(), other.image_steps(), api.features());
    assert_eq!(a, vec![320, 640]);
    assert_eq!(a, b);
    assert_eq!(flags, vec!["image_variants"]);
    assert_eq!(api.image_steps().await, a);
}

#[tokio::test]
async fn hello_on_an_old_server_is_none() {
    let server = lisek_server().await;
    Mock::given(method("GET"))
        .and(path("/api/client/hello"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&server)
        .await;
    assert!(client(&server).hello().await.unwrap().is_none());
}

#[tokio::test]
async fn device_code_pending_then_approved() {
    use lisek_core::DevicePoll;
    let server = lisek_server().await;
    Mock::given(method("POST"))
        .and(path("/api/auth/device/start"))
        .and(body_partial_json(json!({"client": "LisekMovie Desktop", "device_id": "dev-1"})))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "device_code": "secret-dc", "user_code": "ACDE-FGHJ",
            "verification_uri": "http://srv/link", "verification_uri_complete": "http://srv/link?code=ACDE-FGHJ",
            "expires_in": 600, "interval": 5
        })))
        .mount(&server)
        .await;
    let mut api = client(&server);
    let start = api.start_device_code().await.unwrap();
    assert_eq!(start.user_code, "ACDE-FGHJ");
    assert!(
        !format!("{start:?}").contains("secret-dc"),
        "the device code is never logged"
    );

    let pending = Mock::given(method("POST"))
        .and(path("/api/auth/device/token"))
        .respond_with(
            ResponseTemplate::new(400)
                .set_body_json(json!({"error_code": "authorization_pending"})),
        )
        .up_to_n_times(1)
        .mount_as_scoped(&server)
        .await;
    assert_eq!(
        api.poll_device_code(&start.device_code).await.unwrap(),
        DevicePoll::Pending
    );
    drop(pending);
    Mock::given(method("POST"))
        .and(path("/api/auth/device/token"))
        .and(body_partial_json(json!({"device_code": "secret-dc"})))
        .respond_with(
            ResponseTemplate::new(200).set_body_json(json!({"token": "tok-tv", "user": user()})),
        )
        .mount(&server)
        .await;
    match api.poll_device_code(&start.device_code).await.unwrap() {
        DevicePoll::Approved(login) => assert_eq!(login.user.username, "alice"),
        other => panic!("expected approval, got {other:?}"),
    }
    assert_eq!(
        api.token().map(|t| t.expose().to_owned()).as_deref(),
        Some("tok-tv")
    );
}

#[tokio::test]
async fn device_code_refused_and_expired() {
    use lisek_core::DevicePoll;
    for (code, expected) in [
        ("access_denied", DevicePoll::Denied),
        ("expired_token", DevicePoll::Expired),
        ("slow_down", DevicePoll::SlowDown),
    ] {
        let server = lisek_server().await;
        Mock::given(method("POST"))
            .and(path("/api/auth/device/token"))
            .respond_with(ResponseTemplate::new(400).set_body_json(json!({"error_code": code})))
            .mount(&server)
            .await;
        assert_eq!(
            client(&server).poll_device_code("x").await.unwrap(),
            expected
        );
    }
}

#[tokio::test]
async fn blocked_device_and_old_app_errors() {
    let server = lisek_server().await;
    Mock::given(method("POST"))
        .and(path("/api/auth/login"))
        .respond_with(ResponseTemplate::new(426).set_body_json(json!({
            "error_code": "client_update_required", "message": "Update", "update_url": "https://example.com"})))
        .mount(&server)
        .await;
    let error = client(&server).login("alice", "pw").await.unwrap_err();
    assert_eq!(error.kind(), ErrorKind::UpdateRequired);
}

// ---- renewing the session ---------------------------------------------------

/// Tokens "on disk", shared by copies of the app.
#[derive(Default)]
struct Disk(std::sync::Mutex<Option<Tokens>>);

impl TokenKeeper for Disk {
    fn load(&self) -> Option<Tokens> {
        self.0.lock().unwrap().clone()
    }
    fn save(&self, tokens: &Tokens) {
        *self.0.lock().unwrap() = Some(tokens.clone());
    }
}

fn tokens(access: &str, refresh: &str) -> Tokens {
    Tokens {
        access: SessionToken::new(access),
        refresh: Some(SessionToken::new(refresh)),
    }
}

/// `/api/libraries` accepts only `Token="new"`.
async fn renewing_server(refresh: ResponseTemplate, times: u64) -> MockServer {
    let server = lisek_server().await;
    Mock::given(method("GET"))
        .and(path("/api/libraries"))
        .respond_with(|req: &wiremock::Request| {
            let auth = req.headers["authorization"].to_str().unwrap();
            if auth.contains("Token=\"new\"") {
                ResponseTemplate::new(200).set_body_json(json!([]))
            } else {
                ResponseTemplate::new(401).set_body_json(json!({"error_code":"invalid_token"}))
            }
        })
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/auth/refresh"))
        .and(body_partial_json(json!({"refresh_token": "r1"})))
        .respond_with(refresh)
        .expect(times)
        .mount(&server)
        .await;
    server
}

fn renewed() -> ResponseTemplate {
    ResponseTemplate::new(200)
        .set_delay(std::time::Duration::from_millis(50))
        .set_body_json(
            json!({"token": "new", "refresh_token": "r2", "expires_in": 3600, "user": user()}),
        )
}

fn with_disk(server: &MockServer, disk: &Arc<Disk>) -> ApiClient {
    let stored = disk.load().unwrap();
    client(server).with_session(Arc::new(Session::new(stored, Some(disk.clone()))))
}

#[tokio::test]
async fn expired_token_is_renewed_once_for_all_calls() {
    let server = renewing_server(renewed(), 1).await;
    let disk = Arc::new(Disk(std::sync::Mutex::new(Some(tokens("old", "r1")))));
    let c = with_disk(&server, &disk);
    let calls: Vec<_> = (0..8)
        .map(|_| {
            let c = c.clone();
            tokio::spawn(async move { c.libraries().await })
        })
        .collect();
    for call in calls {
        call.await.unwrap().unwrap();
    }
    assert_eq!(disk.load(), Some(tokens("new", "r2")));
    assert_eq!(c.token(), Some(SessionToken::new("new")));
}

#[tokio::test]
async fn renewed_tokens_are_kept_when_the_caller_goes_away() {
    let server = renewing_server(renewed(), 1).await;
    let disk = Arc::new(Disk(std::sync::Mutex::new(Some(tokens("old", "r1")))));
    let c = with_disk(&server, &disk);
    let call = tokio::spawn({
        let c = c.clone();
        async move { c.libraries().await }
    });
    while !server
        .received_requests()
        .await
        .unwrap()
        .iter()
        .any(|r| r.url.path() == "/api/auth/refresh")
    {
        tokio::task::yield_now().await;
    }
    call.abort();
    c.libraries().await.unwrap();
    assert_eq!(disk.load(), Some(tokens("new", "r2")));
}

#[tokio::test]
async fn tokens_renewed_by_another_copy_are_taken_over() {
    let server = renewing_server(renewed(), 0).await;
    let disk = Arc::new(Disk(std::sync::Mutex::new(Some(tokens("old", "r1")))));
    let c = with_disk(&server, &disk);
    disk.save(&tokens("new", "r2"));
    c.libraries().await.unwrap();
}

/// Two copies of the app with the same stored tokens, kept apart by a file lock.
struct SharedDisk {
    disk: Arc<Disk>,
    file: std::path::PathBuf,
}

impl TokenKeeper for SharedDisk {
    fn load(&self) -> Option<Tokens> {
        self.disk.load()
    }
    fn save(&self, tokens: &Tokens) {
        self.disk.save(tokens);
    }
    fn lock(&self) -> Option<Box<dyn std::any::Any + Send>> {
        let file = std::fs::File::create(&self.file).unwrap();
        file.lock().unwrap();
        Some(Box::new(file))
    }
}

#[tokio::test]
async fn two_copies_of_the_app_renew_once() {
    let slow = renewed().set_delay(std::time::Duration::from_millis(200));
    let server = renewing_server(slow, 1).await;
    let disk = Arc::new(Disk(std::sync::Mutex::new(Some(tokens("old", "r1")))));
    let file = std::env::temp_dir().join(format!("lisek-core-{}.lock", std::process::id()));
    let copy = || {
        let keeper = SharedDisk {
            disk: disk.clone(),
            file: file.clone(),
        };
        client(&server).with_session(Arc::new(Session::new(
            tokens("old", "r1"),
            Some(Arc::new(keeper)),
        )))
    };
    let (a, b) = (copy(), copy());
    let (first, second) = tokio::join!(a.libraries(), b.libraries());
    first.unwrap();
    second.unwrap();
    let _ = std::fs::remove_file(file);
}

#[tokio::test]
async fn refused_refresh_ends_the_session_and_is_not_repeated() {
    let refused =
        ResponseTemplate::new(401).set_body_json(json!({"error_code":"refresh_token_reused"}));
    let server = renewing_server(refused, 1).await;
    let c = client(&server).with_session(Arc::new(Session::new(tokens("old", "r1"), None)));
    for _ in 0..3 {
        assert_eq!(
            c.libraries().await.unwrap_err().kind(),
            ErrorKind::SessionExpired
        );
    }
}

#[tokio::test]
async fn server_trouble_during_a_refresh_keeps_the_session() {
    let server = renewing_server(ResponseTemplate::new(503), 1).await;
    let c = client(&server).with_session(Arc::new(Session::new(tokens("old", "r1"), None)));
    assert_eq!(
        c.libraries().await.unwrap_err().kind(),
        ErrorKind::ServerNotReady
    );
    server.reset().await;
    Mock::given(method("POST"))
        .and(path("/api/auth/refresh"))
        .respond_with(renewed())
        .mount(&server)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/libraries"))
        .respond_with(|req: &wiremock::Request| {
            match req.headers["authorization"].to_str().unwrap() {
                a if a.contains("Token=\"new\"") => {
                    ResponseTemplate::new(200).set_body_json(json!([]))
                }
                _ => {
                    ResponseTemplate::new(401).set_body_json(json!({"error_code":"invalid_token"}))
                }
            }
        })
        .mount(&server)
        .await;
    c.libraries().await.unwrap();
}

#[tokio::test]
async fn login_asks_for_a_refresh_token_and_uses_it() {
    let server = renewing_server(renewed(), 1).await;
    Mock::given(method("POST"))
        .and(path("/api/auth/login"))
        .and(body_partial_json(json!({"refresh": true})))
        .respond_with(ResponseTemplate::new(200).set_body_json(
            json!({"token": "old", "refresh_token": "r1", "expires_in": 3600, "user": user()}),
        ))
        .mount(&server)
        .await;
    let mut c = client(&server);
    let login = c.login("alice", "pw").await.unwrap();
    assert!(
        !format!("{login:?}").contains("r1"),
        "tokens are not logged"
    );
    c.libraries().await.unwrap();
}

#[tokio::test]
async fn file_status_needs_the_feature_flag() {
    use lisek_core::{FileMark, FileMarks};
    let id = "b3f7a1c2-0000-4000-8000-000000000001";
    let old = lisek_server().await;
    Mock::given(method("GET"))
        .and(path("/api/client/hello"))
        .respond_with(ResponseTemplate::new(404))
        .mount(&old)
        .await;
    assert_eq!(client(&old).file_flags().await.unwrap(), None);
    assert_eq!(client(&old).file_status(id).await.unwrap(), None);

    let new = lisek_server().await;
    Mock::given(method("GET"))
        .and(path("/api/client/hello"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "product": "lisek-server",
            "features": ["file_status"]
        })))
        .mount(&new)
        .await;
    Mock::given(method("GET"))
        .and(path("/api/media/file-flags"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "reuploaded": [], "missing": [id]
        })))
        .mount(&new)
        .await;
    Mock::given(method("GET"))
        .and(path(format!("/api/media/{id}/file-status")))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "state": "missing", "missing_since": "2026-12-21T09:00:00Z",
            "reuploaded_at": null, "reupload_change": null
        })))
        .mount(&new)
        .await;
    let api = client(&new).with_token(SessionToken::new("t"));
    let flags = api.file_flags().await.unwrap().expect("flags");
    assert_eq!(FileMarks::from(flags).of(id), Some(FileMark::Missing));
    assert!(api.file_status(id).await.unwrap().unwrap().is_missing());
}

#[tokio::test]
async fn announced_servers_must_answer_as_announced() {
    use lisek_core::discovery::Announcement;
    let server = lisek_server().await;
    Mock::given(method("GET"))
        .and(path("/api/client/hello"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "product": "lisek-server", "server_id": "abc", "server_name": "Dom", "features": []
        })))
        .mount(&server)
        .await;
    let announce = |id: &'static str, port: u16| {
        Announcement::read("Salon", ["127.0.0.1".parse().unwrap()], port, move |key| {
            (key == "id").then_some(id)
        })
        .unwrap()
    };
    let port = server.address().port();
    let found = announce("abc", port).check(&info()).await.expect("found");
    assert_eq!((found.name.as_str(), found.key.as_str()), ("Dom", "abc"));
    // Another server than the announced one, or nothing there.
    assert_eq!(announce("other", port).check(&info()).await, None);
    assert_eq!(announce("abc", 1).check(&info()).await, None);
}

#[tokio::test]
async fn live_tv_joins_both_kinds_of_channels() {
    use lisek_core::LiveSource::{Iptv, Own};
    let server = lisek_server().await;
    let get = |at: &'static str, body: serde_json::Value| {
        Mock::given(method("GET"))
            .and(path(at))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
    };
    let program = json!({"title": "News", "subtitle": null,
        "starts_at": "2026-12-22T10:00:00Z", "ends_at": "2026-12-22T10:30:00Z"});
    get(
        "/api/tv/channels",
        json!([{"id": "a", "number": "1", "name": "Lisek", "group_title": " ",
            "has_logo": true, "now": program, "next": null}]),
    )
    .mount(&server)
    .await;
    get(
        "/api/livetv/channels",
        json!([{"id": "b", "library_id": "l", "number": null, "name": "Two",
            "group_title": "News", "has_logo": false, "logo_url": null, "now": null, "next": null}]),
    )
    .mount(&server)
    .await;
    get(
        "/api/tv/guide",
        json!([{"channel_id": "a", "programmes": [program]}]),
    )
    .mount(&server)
    .await;
    get(
        "/api/livetv/guide",
        json!({"channels": [{"id": "b", "name": "Two", "programs": [program]}]}),
    )
    .mount(&server)
    .await;
    let api = client(&server).with_token(SessionToken::new("t"));

    let channels = api.live_channels().await.unwrap();
    assert_eq!(channels.len(), 2);
    assert_eq!(channels[0].key(), (Own, "a".to_owned()));
    assert_eq!(channels[0].label(), "1  Lisek");
    assert_eq!(channels[0].group(), None);
    assert_eq!(
        channels[0].logo().as_deref(),
        Some("/api/tv/channels/a/logo")
    );
    assert_eq!(channels[1].key(), (Iptv, "b".to_owned()));
    assert_eq!(
        (channels[1].group(), channels[1].logo()),
        (Some("News"), None)
    );

    let guide = api.live_guide("2026-12-22T10:00:00Z", 6).await.unwrap();
    let keys: Vec<_> = guide.iter().map(|r| r.channel.clone()).collect();
    assert_eq!(keys, [(Own, "a".to_owned()), (Iptv, "b".to_owned())]);
    assert_eq!(guide[1].programs[0].title, "News");
}

#[tokio::test]
async fn live_tv_without_one_of_the_lists() {
    // A server without the endpoints has no channels.
    let old = lisek_server().await;
    let api = client(&old).with_token(SessionToken::new("t"));
    assert_eq!(api.live_channels().await.unwrap(), []);

    // One list fails: the other is still shown.
    let half = lisek_server().await;
    Mock::given(method("GET"))
        .and(path("/api/tv/channels"))
        .respond_with(ResponseTemplate::new(500))
        .mount(&half)
        .await;
    let iptv = Mock::given(method("GET"))
        .and(path("/api/livetv/channels"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([{"id": "b", "name": "Two"}])))
        .mount_as_scoped(&half)
        .await;
    let api = client(&half).with_token(SessionToken::new("t"));
    assert_eq!(api.live_channels().await.unwrap().len(), 1);
    drop(iptv);
    // Nothing to show and a failure: the failure is told.
    assert!(api.live_channels().await.is_err());
}

#[tokio::test]
async fn live_tv_plays_and_stops() {
    use lisek_core::LiveSource::{Iptv, Own};
    let server = lisek_server().await;
    let session = |url: &str| {
        ResponseTemplate::new(200).set_body_json(json!({
            "session_id": "s", "stream_url": url, "channel_id": "a", "name": "x"
        }))
    };
    Mock::given(method("POST"))
        .and(path("/api/tv/channels/a/play"))
        .respond_with(session("/api/tv/stream/s/t/index.m3u8"))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/livetv/channels/b/play"))
        .and(body_partial_json(json!({"transcode": true})))
        .respond_with(session("/api/livetv/stream/s/t/index.m3u8"))
        .mount(&server)
        .await;
    Mock::given(method("POST"))
        .and(path("/api/tv/channels/full/play"))
        .respond_with(
            ResponseTemplate::new(429).set_body_json(json!({"error_code": "tv_capacity_reached"})),
        )
        .mount(&server)
        .await;
    Mock::given(method("DELETE"))
        .and(path("/api/livetv/sessions/s"))
        .respond_with(ResponseTemplate::new(204))
        .expect(1)
        .mount(&server)
        .await;
    let api = client(&server).with_token(SessionToken::new("t"));
    let own = api.play_live(&(Own, "a".into()), false).await.unwrap();
    assert_eq!(own.stream_url, "/api/tv/stream/s/t/index.m3u8");
    let iptv = api.play_live(&(Iptv, "b".into()), true).await.unwrap();
    api.stop_live(&iptv).await.unwrap();
    // Already ended by the server.
    api.stop_live(&own).await.unwrap();
    let full = api
        .play_live(&(Own, "full".into()), false)
        .await
        .unwrap_err();
    assert!(
        matches!(full, ApiError::Http { code: Some(code), .. } if code == "tv_capacity_reached")
    );
}

#[tokio::test]
async fn the_administrators_panel_opens_signed_in() {
    let server = lisek_server().await;
    Mock::given(method("POST"))
        .and(path("/api/admin/panel-ticket"))
        .and(header_regex("authorization", "Token=\"tok\""))
        .and(body_partial_json(json!({"in_app": false})))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({"path": "/open-panel#abc-DEF_1", "expires_in": 60})),
        )
        .up_to_n_times(1)
        .mount(&server)
        .await;
    let api = signed_in(&server);
    let page = api.admin_panel().await;
    assert_eq!(
        page.as_str(),
        format!("{}/open-panel#abc-DEF_1", server.uri())
    );
    assert!(!page.as_str().contains("tok"), "never the app's own token");
    // A server without tickets (404), or one that refuses: the panel itself.
    assert_eq!(
        api.admin_panel().await.as_str(),
        format!("{}/admin", server.uri())
    );
}
