//! API client against a local mock server (no network, no real server).

use lisek_core::{
    ApiClient, ApiError, ApiLevel, ClientInfo, ConnectError, ErrorKind, ServerAddress,
    SessionToken, connect,
};
use serde_json::json;
use wiremock::matchers::{body_partial_json, method, path};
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
    assert_eq!(client.token(), Some(&SessionToken::new("tok-1")));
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
