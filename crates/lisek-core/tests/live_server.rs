//! Tests against a real LisekMovie test server.
//!
//! Run only when `LISEK_TEST_URL`, `LISEK_TEST_USER` and `LISEK_TEST_PASS` are
//! set (for example from a local, git-ignored `.env`). Credentials are read
//! from the environment only and are never printed. Without the variables the
//! tests pass immediately with a note, so CI stays green without a server.
//!
//! If the variables are set but the server does not answer, the tests FAIL:
//! they never fall back to mocks.

use lisek_core::{ApiClient, ApiLevel, ClientInfo, ErrorKind, connect};

struct Live {
    url: String,
    user: String,
    pass: String,
}

fn live() -> Option<Live> {
    let get = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
    match (
        get("LISEK_TEST_URL"),
        get("LISEK_TEST_USER"),
        get("LISEK_TEST_PASS"),
    ) {
        (Some(url), Some(user), Some(pass)) => Some(Live { url, user, pass }),
        _ => {
            eprintln!("LISEK_TEST_* not set: skipping live server test");
            None
        }
    }
}

fn info() -> ClientInfo {
    ClientInfo::new("LisekMovie Desktop (tests)", "ci", "lisek-core-tests")
}

#[tokio::test]
async fn live_probe() {
    let Some(live) = live() else { return };
    let probe = connect(&live.url, &info())
        .await
        .unwrap_or_else(|e| panic!("test server did not answer: {:?}", e.main_error()));
    assert_eq!(probe.api_level, ApiLevel::Legacy0);
    assert!(!probe.identity.version.is_empty());
    assert!(probe.is_ready(), "server not ready: {probe:?}");
}

#[tokio::test]
async fn live_login_me_logout() {
    let Some(live) = live() else { return };
    let probe = connect(&live.url, &info()).await.expect("test server");
    let mut client = ApiClient::new(probe.identity.address, info()).unwrap();

    let login = client.login(&live.user, &live.pass).await.expect("login");
    assert_eq!(login.user.username, live.user);

    let me = client.me().await.expect("me");
    assert_eq!(me.user.id, login.user.id);
    assert!(!me.server_language.is_empty());

    // An authenticated endpoint without a typed method yet.
    let libraries: serde_json::Value = client.get_json("api/libraries").await.expect("libraries");
    assert!(libraries.is_array() || libraries.is_object());

    let token = client.token().cloned().expect("token");
    client.logout().await.expect("logout");
    assert!(client.token().is_none());

    // The old token must be dead on the server.
    let stale = client.clone().with_token(token);
    assert_eq!(
        stale.me().await.unwrap_err().kind(),
        ErrorKind::SessionExpired
    );
}

#[tokio::test]
async fn live_wrong_password() {
    let Some(live) = live() else { return };
    let probe = connect(&live.url, &info()).await.expect("test server");
    let mut client = ApiClient::new(probe.identity.address, info()).unwrap();
    // A user name that does not exist, so the real account's rate limit is untouched.
    let error = client
        .login("lisek-core-no-such-user", "wrong-password")
        .await
        .unwrap_err();
    assert!(
        matches!(
            error.kind(),
            ErrorKind::InvalidCredentials | ErrorKind::RateLimited
        ),
        "{error:?}"
    );
}
