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
    // `1.0.0-beta` is API 0; servers with `/api/system/info` are API 1.
    assert!(matches!(probe.api_level, ApiLevel::Legacy0 | ApiLevel::V1));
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

    let token = client.token().expect("token");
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

/// Walks the browsing endpoints the desktop client uses (M4): every typed
/// call must decode the real server's JSON. Read-only.
#[tokio::test]
async fn live_browse() {
    use lisek_core::{ImageResponse, LibraryQuery, LibraryRow};
    let Some(live) = live() else { return };
    let probe = connect(&live.url, &info()).await.expect("test server");
    let mut client = ApiClient::new(probe.identity.address, info()).unwrap();
    client.login(&live.user, &live.pass).await.expect("login");

    let home = client.home().await.expect("home");
    let list = client.watch_list().await.expect("me/list");
    let libraries = client.libraries().await.expect("libraries");
    eprintln!(
        "home: hero={} top10={} recent={} recommended={} popular={}; me/list={}; libraries={}",
        home.hero.is_some(),
        home.top10.len(),
        home.recently_added.len(),
        home.recommended.len(),
        home.popular.len(),
        list.len(),
        libraries.len()
    );

    let mut saw_series = false;
    let mut saw_movie = false;
    for library in libraries.iter().filter(|l| l.is_video()) {
        let page = client
            .library_items(
                &library.id,
                &LibraryQuery {
                    page: 1,
                    page_size: 50,
                    ..Default::default()
                },
            )
            .await
            .expect("library items");
        let letters = client
            .library_letters(&library.id, Default::default())
            .await
            .expect("letters");
        for row in [
            LibraryRow::Recent,
            LibraryRow::Popular,
            LibraryRow::Recommended,
            LibraryRow::Collections,
        ] {
            client.library_row(&library.id, row).await.expect("row");
        }
        eprintln!(
            "library {}: {} of {} items, {} letters",
            library.library_type,
            page.items.len(),
            page.total,
            letters.len()
        );

        for item in page.items.iter().take(3) {
            if item.is_collection() {
                client.collection(&item.id).await.expect("collection");
                continue;
            }
            client.media_item(&item.id).await.expect("media item");
            client.item_details(&item.id).await.expect("details");
            client.item_people(&item.id).await.expect("people");
            if item.is_series() {
                saw_series = true;
                let seasons = client.season_cards(&item.id).await.expect("season cards");
                if let Some(first) = seasons.first() {
                    let season = client.season(&item.id, first.season).await.expect("season");
                    assert!(!season.episodes.is_empty(), "empty season");
                }
            } else {
                saw_movie = true;
                client.item_collection(&item.id).await.expect("collection");
            }
            if !item.poster_url.is_empty() {
                let image = client
                    .image(&item.poster_url, None, None)
                    .await
                    .expect("poster");
                if let ImageResponse::Fresh {
                    bytes,
                    etag,
                    last_modified,
                } = image
                {
                    assert!(!bytes.is_empty());
                    if etag.is_some() || last_modified.is_some() {
                        let again = client
                            .image(&item.poster_url, etag.as_deref(), last_modified.as_deref())
                            .await
                            .expect("poster again");
                        eprintln!(
                            "conditional poster request: {}",
                            matches!(again, ImageResponse::NotModified)
                        );
                    }
                }
            }
        }
    }
    eprintln!("saw movie: {saw_movie}, saw series: {saw_series}");

    let title = home
        .recently_added
        .first()
        .or(home.hero.as_ref())
        .map(|i| i.title.chars().take(4).collect::<String>())
        .unwrap_or_else(|| "the".to_owned());
    let results = client.search(&title, 20).await.expect("search");
    eprintln!(
        "search: movies={} series={} episodes={} people={}",
        results.movies.len(),
        results.series.len(),
        results.episodes.len(),
        results.people.len()
    );
    assert!(
        client
            .search("a", 20)
            .await
            .expect("short query")
            .is_empty()
    );
    client.logout().await.expect("logout");
}

/// Reads the real GitHub release list (network). Run with
/// `cargo test -p lisek-core --test live_server -- --ignored github`.
#[tokio::test]
#[ignore = "needs internet access"]
async fn live_github_releases() {
    let newer = lisek_core::updates::newer_release(
        "LisekMovieApp/LisekMovie-Desktop",
        "0.0.1-a",
        true,
        &info(),
    )
    .await
    .expect("GitHub release list");
    eprintln!("newer than 0.0.1-a: {newer:?}");
}

/// Server API 1: the greeting names this app and, if the server has it,
/// offers sign-in with a code. Older servers answer `None`.
#[tokio::test]
async fn live_hello_and_device_code() {
    let Some(live) = live() else { return };
    let probe = connect(&live.url, &info()).await.expect("test server");
    let client = ApiClient::new(probe.identity.address, info()).unwrap();
    let Some(hello) = client.hello().await.expect("hello") else {
        eprintln!("server without /api/client/hello (API 0)");
        return;
    };
    assert_eq!(hello.product.as_deref(), Some("lisek-server"));
    if hello.has_device_code() {
        let start = client.start_device_code().await.expect("device code");
        assert_eq!(start.user_code.len(), 9, "ABCD-EFGH");
        let mut poller = client.clone();
        assert_eq!(
            poller
                .poll_device_code(&start.device_code)
                .await
                .expect("poll"),
            lisek_core::DevicePoll::Pending
        );
    }
}

/// An expired access token is renewed once for calls made at the same time,
/// and a spent refresh token ends the session.
#[tokio::test]
async fn live_session_renewal() {
    use lisek_core::{Session, SessionToken, Tokens};
    use std::sync::Arc;
    let Some(live) = live() else { return };
    let probe = connect(&live.url, &info()).await.expect("test server");
    let mut client = ApiClient::new(probe.identity.address, info()).unwrap();
    let login = client.login(&live.user, &live.pass).await.expect("login");
    let Some(refresh) = login.refresh_token else {
        eprintln!("this server has no refresh tokens: skipped");
        client.logout().await.expect("logout");
        return;
    };
    // The server answers an unknown token like an expired one.
    let expired = || {
        client.clone().with_session(Arc::new(Session::new(
            Tokens {
                access: SessionToken::new("expired"),
                refresh: Some(refresh.clone()),
            },
            None,
        )))
    };
    let renewed = expired();
    let (a, b, c) = tokio::join!(renewed.me(), renewed.libraries(), renewed.home());
    a.expect("me");
    b.expect("libraries");
    c.expect("home");
    // The renewal replaced the access token of the login.
    let old = client.clone().with_token(login.token);
    assert_eq!(
        old.me().await.unwrap_err().kind(),
        ErrorKind::SessionExpired
    );
    renewed.me().await.expect("the new token works");

    // Another holder of the spent refresh token: the whole session ends.
    assert_eq!(
        expired().me().await.unwrap_err().kind(),
        ErrorKind::SessionExpired
    );
    assert_eq!(
        renewed.me().await.unwrap_err().kind(),
        ErrorKind::SessionExpired
    );
}
