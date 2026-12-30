//! HTTP client for one LisekMovie server.

use std::fmt;
use std::sync::Arc;
use std::time::Duration;

use reqwest::header::{AUTHORIZATION, HeaderValue, RETRY_AFTER};
use reqwest::{Method, RequestBuilder, Url};
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::address::ServerAddress;
use crate::books::{
    Audiobook, AudiobookDetail, AudiobookProgress, Bookmark, BooksQuery, ComicInfo, Ebook,
    EbookDetail, EbookProgress,
};
use crate::browse::{
    Collection, Credit, FlagsUpdate, HomeFeed, ImageResponse, ItemDetails, ItemFlags,
    LettersResponse, Library, LibraryLetter, LibraryPage, LibraryQuery, LibraryRow, MediaItem,
    PeopleResponse, Person, RowResponse, SearchResults, SeasonCard, SeasonCardsResponse,
    SeasonPage, WatchState,
};
use crate::client_info::ClientInfo;
use crate::error::ApiError;
use crate::files::{FileFlags, FileStatus};
use crate::models::{
    AvatarResponse, ClientHello, DeviceCodeStart, DevicePoll, Health, LoginResponse, Me,
    SessionToken, Status, SystemInfo,
};
use crate::music::{
    Album, AlbumDetail, Artist, ArtistDetail, Genre, Lyrics, MusicHeartbeat, MusicQuery, Playlist,
    PlaylistDetail, Track,
};
use crate::playback::{
    NextEpisode, PlaybackProgress, ProgressAck, StartRequest, StartResponse, TrickplayManifest,
};
use crate::session::{Session, Tokens};
use crate::tls::LisekVerifier;

/// Time allowed to open a connection.
pub const CONNECT_TIMEOUT: Duration = Duration::from_secs(8);
/// Time allowed for a whole JSON request.
pub const REQUEST_TIMEOUT: Duration = Duration::from_secs(30);

/// Client for one server. Cheap to clone; clones share the connection pool.
///
/// Holds at most one session, shared by its clones. An expired access token
/// is renewed when the server refuses it, and the call is sent again. Tokens
/// are never logged; `Debug` only says whether there is a session.
#[derive(Clone)]
pub struct ApiClient {
    http: reqwest::Client,
    verifier: Arc<LisekVerifier>,
    pin: Option<String>,
    address: ServerAddress,
    info: Arc<ClientInfo>,
    session: Option<Arc<Session>>,
    /// Widths the server makes smaller copies of pictures in
    /// (`image_variants` in `/api/client/hello`, server Faza 41); learned
    /// on the first picture, empty for older servers.
    image_steps: Arc<std::sync::OnceLock<Vec<u32>>>,
    /// Feature flags of `/api/client/hello`, learned once (empty for
    /// older servers).
    features: Arc<std::sync::OnceLock<Vec<String>>>,
    /// Share a cold capability lookup across concurrent poster requests.
    hello_gate: Arc<tokio::sync::Mutex<()>>,
}

impl fmt::Debug for ApiClient {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ApiClient")
            .field("address", &self.address.as_str())
            .field("client", &self.info.client)
            .field("pinned", &self.pin.is_some())
            .field("signed_in", &self.token().is_some())
            .finish()
    }
}

impl ApiClient {
    /// Creates a client for `address`. Certificates are checked against the
    /// operating system's trust store.
    pub fn new(address: ServerAddress, info: ClientInfo) -> Result<Self, ApiError> {
        Self::with_pinned_certificate(address, info, None)
    }

    /// Creates a client that accepts only the certificate with this SHA-256
    /// fingerprint (lowercase hex, see [`crate::tls::fingerprint`]), whether
    /// or not the system trusts it. `None` behaves like [`ApiClient::new`].
    pub fn with_pinned_certificate(
        address: ServerAddress,
        info: ClientInfo,
        cert_sha256: Option<String>,
    ) -> Result<Self, ApiError> {
        let pin = cert_sha256.map(|p| p.to_ascii_lowercase());
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let verifier = Arc::new(
            LisekVerifier::new(provider.clone(), pin.clone())
                .map_err(|e| ApiError::Setup(e.to_string()))?,
        );
        Ok(Self {
            http: build_http(&info, provider, verifier.clone(), Some(REQUEST_TIMEOUT))?,
            verifier,
            pin,
            address,
            info: Arc::new(info),
            session: None,
            image_steps: Arc::new(std::sync::OnceLock::new()),
            features: Arc::new(std::sync::OnceLock::new()),
            hello_gate: Arc::new(tokio::sync::Mutex::new(())),
        })
    }

    /// An HTTP client with the same TLS checks (pinned certificate included)
    /// but no limit on the total request time, for media streams.
    pub(crate) fn streaming_http(&self) -> Result<reqwest::Client, ApiError> {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        build_http(&self.info, provider, self.verifier.clone(), None)
    }

    /// Fingerprint this client is pinned to, if any.
    pub fn pinned_certificate(&self) -> Option<&str> {
        self.pin.as_deref()
    }

    /// Same client with a session token (e.g. read from secure storage).
    pub fn with_token(mut self, token: SessionToken) -> Self {
        self.keep(Tokens {
            access: token,
            refresh: None,
        });
        self
    }

    /// Same client with a session shared with other clients of this server.
    pub fn with_session(mut self, session: Arc<Session>) -> Self {
        self.session = Some(session);
        self
    }

    /// Current access token, if signed in.
    pub fn token(&self) -> Option<SessionToken> {
        Some(self.session.as_ref()?.tokens()?.access)
    }

    /// Starts a new session of its own with `tokens`.
    fn keep(&mut self, tokens: Tokens) {
        self.session = Some(Arc::new(Session::new(tokens, None)));
    }

    fn keep_login(&mut self, login: &LoginResponse) {
        self.keep(Tokens::from(login));
        if let Some(session) = &self.session {
            session.expires_in(login.expires_in);
        }
    }

    /// The server's base address.
    pub fn address(&self) -> &ServerAddress {
        &self.address
    }

    /// How this client introduces itself.
    pub fn client_info(&self) -> &ClientInfo {
        &self.info
    }

    // ---- public endpoints ------------------------------------------------

    /// `GET /api/health`: liveness and server version.
    pub async fn health(&self) -> Result<Health, ApiError> {
        self.send(self.request(Method::GET, "api/health")).await
    }

    /// `GET /api/status`: setup and database state.
    pub async fn status(&self) -> Result<Status, ApiError> {
        self.send(self.request(Method::GET, "api/status")).await
    }

    /// `GET /api/system/info` (proposed). `Ok(None)` when the server does not
    /// have it, which is the case for every server up to `1.0.0-beta`.
    pub async fn system_info(&self) -> Result<Option<SystemInfo>, ApiError> {
        match self
            .send::<SystemInfo>(self.request(Method::GET, "api/system/info"))
            .await
        {
            Ok(info) => Ok(Some(info)),
            // Older servers: 404 from the API, or the web panel's fallback
            // (redirect to the login page, HTML) for unknown paths.
            Err(ApiError::Http {
                status: 404 | 405 | 401,
                ..
            })
            | Err(ApiError::Decode(_)) => Ok(None),
            Err(other) => Err(other),
        }
    }

    /// `GET /api/client/hello` (server API 1): the server's name, id, API
    /// version, features and what it thinks of this app's version.
    /// `Ok(None)` for older servers.
    pub async fn hello(&self) -> Result<Option<ClientHello>, ApiError> {
        match self
            .send::<ClientHello>(self.request(Method::GET, "api/client/hello"))
            .await
        {
            Ok(hello) if hello.product.as_deref() == Some("lisek-server") => Ok(Some(hello)),
            Ok(_) => Err(ApiError::NotLisekServer),
            Err(ApiError::Http {
                status: 404 | 405 | 401,
                ..
            })
            | Err(ApiError::Decode(_)) => Ok(None),
            Err(other) => Err(other),
        }
    }

    // ---- authentication --------------------------------------------------

    /// `POST /api/auth/device/start` (server API 1): asks for a short code
    /// the user approves on another device (`/link` in the web panel).
    pub async fn start_device_code(&self) -> Result<DeviceCodeStart, ApiError> {
        #[derive(Serialize)]
        struct Body<'a> {
            client: &'a str,
            device: &'a str,
            device_id: &'a str,
            client_version: &'a str,
            platform: &'a str,
            arch: &'a str,
        }
        let body = Body {
            client: &self.info.client,
            device: &self.info.device,
            device_id: &self.info.device_id,
            client_version: &self.info.version,
            platform: &self.info.platform,
            arch: &self.info.arch,
        };
        self.send(
            self.request(Method::POST, "api/auth/device/start")
                .json(&body),
        )
        .await
    }

    /// `POST /api/auth/device/token`: one poll. Call it every
    /// `interval` seconds (plus 5 after [`DevicePoll::SlowDown`]). On
    /// [`DevicePoll::Approved`] the client keeps the new token.
    ///
    /// Asks for a refresh token, like [`Self::login`].
    pub async fn poll_device_code(&mut self, device_code: &str) -> Result<DevicePoll, ApiError> {
        let body = serde_json::json!({ "device_code": device_code, "refresh": true });
        let result = self
            .send::<LoginResponse>(
                self.request(Method::POST, "api/auth/device/token")
                    .json(&body),
            )
            .await;
        match result {
            Ok(login) => {
                self.keep_login(&login);
                Ok(DevicePoll::Approved(Box::new(login)))
            }
            Err(ApiError::Http {
                status: 400,
                code: Some(code),
                ..
            }) => Ok(match code.as_str() {
                "authorization_pending" => DevicePoll::Pending,
                "slow_down" => DevicePoll::SlowDown,
                "access_denied" => DevicePoll::Denied,
                _ => DevicePoll::Expired,
            }),
            Err(other) => Err(other),
        }
    }

    /// `POST /api/auth/login`. On success the client keeps the new token.
    ///
    /// The password is sent once and not stored anywhere by this crate.
    pub async fn login(
        &mut self,
        username: &str,
        password: &str,
    ) -> Result<LoginResponse, ApiError> {
        #[derive(Serialize)]
        struct Body<'a> {
            username: &'a str,
            password: &'a str,
            client: &'a str,
            device: &'a str,
            device_id: &'a str,
            // Ignored by 1.0.0-beta (no deny_unknown_fields), stored since API 1.
            client_version: &'a str,
            platform: &'a str,
            arch: &'a str,
            #[serde(skip_serializing_if = "Option::is_none")]
            os_version: Option<&'a str>,
            /// Servers with API 1 then add a refresh token to the answer.
            refresh: bool,
        }
        let body = Body {
            username: username.trim(),
            password,
            client: &self.info.client,
            device: &self.info.device,
            device_id: &self.info.device_id,
            client_version: &self.info.version,
            platform: &self.info.platform,
            arch: &self.info.arch,
            os_version: self.info.os_version.as_deref(),
            refresh: true,
        };
        let response: LoginResponse = self
            .send(self.request(Method::POST, "api/auth/login").json(&body))
            .await?;
        self.keep_login(&response);
        Ok(response)
    }

    /// `GET /api/auth/me`: the signed-in account. Also works for a session
    /// that must change its password first.
    pub async fn me(&self) -> Result<Me, ApiError> {
        self.send(self.authed(Method::GET, "api/auth/me")?).await
    }

    /// The server's web panel for administrators, for the browser. With a
    /// ticket (`POST /api/admin/panel-ticket`, feature `panel_ticket`) it
    /// opens signed in, once and within a minute; servers without tickets, or
    /// an error, give the plain address, where the page asks to sign in.
    pub async fn admin_panel(&self) -> Url {
        #[derive(Deserialize)]
        struct Ticket {
            path: String,
        }
        let ticket: Result<Ticket, ApiError> = async {
            let request = self.authed(Method::POST, "api/admin/panel-ticket")?;
            self.send(request.json(&serde_json::json!({ "in_app": false })))
                .await
        }
        .await;
        match ticket {
            Ok(ticket) => {
                let (path, secret) = ticket.path.split_once('#').unwrap_or((&ticket.path, ""));
                let mut page = self.address.join(path);
                page.set_fragment(Some(secret).filter(|s| !s.is_empty()));
                page
            }
            Err(error) => {
                if error.status() != Some(404) {
                    tracing::warn!(%error, "no ticket for the administrator's panel");
                }
                self.address.join("admin")
            }
        }
    }

    /// `PUT /api/users/me/language`: the account's interface language
    /// (`en` or `pl`). Returns the updated account.
    pub async fn set_language(&self, language: &str) -> Result<Me, ApiError> {
        let body = serde_json::json!({ "ui_language": language });
        self.send(
            self.authed(Method::PUT, "api/users/me/language")?
                .json(&body),
        )
        .await
    }

    /// `POST /api/users/me/avatar`: uploads a new avatar (the raw image:
    /// JPEG, PNG, WebP or GIF, up to 10 MB). Returns its URL.
    pub async fn upload_avatar(
        &self,
        bytes: Vec<u8>,
        content_type: &str,
    ) -> Result<Option<String>, ApiError> {
        let response: AvatarResponse = self
            .send(
                self.authed(Method::POST, "api/users/me/avatar")?
                    .header(reqwest::header::CONTENT_TYPE, content_type)
                    .body(bytes),
            )
            .await?;
        Ok(response.avatar_url)
    }

    /// `DELETE /api/users/me/avatar`: back to the initial.
    pub async fn delete_avatar(&self) -> Result<(), ApiError> {
        let _: Option<serde_json::Value> = self
            .send(self.authed(Method::DELETE, "api/users/me/avatar")?)
            .await?;
        Ok(())
    }

    /// `POST /api/auth/password`. The server ends the old session and returns
    /// a new one, which the client keeps.
    pub async fn change_password(
        &mut self,
        current_password: Option<&str>,
        new_password: &str,
    ) -> Result<LoginResponse, ApiError> {
        #[derive(Serialize)]
        struct Body<'a> {
            #[serde(skip_serializing_if = "Option::is_none")]
            current_password: Option<&'a str>,
            new_password: &'a str,
        }
        let request = self.authed(Method::POST, "api/auth/password")?.json(&Body {
            current_password,
            new_password,
        });
        let response: LoginResponse = self.send(request).await?;
        self.keep_login(&response);
        Ok(response)
    }

    /// `POST /api/auth/logout`. The local token is dropped even if the server
    /// cannot be reached; the error is still returned.
    pub async fn logout(&mut self) -> Result<(), ApiError> {
        let request = self.authed(Method::POST, "api/auth/logout")?;
        let response: Result<serde_json::Value, _> = self.send(request).await;
        if let Some(session) = self.session.take() {
            session.close();
        }
        match response {
            Ok(_) => Ok(()),
            // Already gone on the server: that is what we wanted.
            Err(e) if e.status() == Some(401) => Ok(()),
            Err(e) => Err(e),
        }
    }

    // ---- browsing ---------------------------------------------------------

    /// `GET /api/home`.
    pub async fn home(&self) -> Result<HomeFeed, ApiError> {
        self.get_json("api/home").await
    }

    /// `GET /api/me/list`: per-item state of the viewer, newest first.
    pub async fn watch_list(&self) -> Result<Vec<WatchState>, ApiError> {
        self.get_json("api/me/list").await
    }

    /// `GET /api/libraries`, in the admin's order.
    pub async fn libraries(&self) -> Result<Vec<Library>, ApiError> {
        self.get_json("api/libraries").await
    }

    /// `GET /api/libraries/{id}/items`: one page of a library grid.
    pub async fn library_items(
        &self,
        library_id: &str,
        query: &LibraryQuery,
    ) -> Result<LibraryPage, ApiError> {
        let path = format!(
            "api/libraries/{}/items?{}",
            segment(library_id),
            library_params(query)
        );
        self.get_json(&path).await
    }

    /// `GET /api/libraries/{id}/letters`: where each letter starts.
    pub async fn library_letters(
        &self,
        library_id: &str,
        sort: crate::browse::LibrarySort,
    ) -> Result<Vec<LibraryLetter>, ApiError> {
        let path = format!(
            "api/libraries/{}/letters?sort={}",
            segment(library_id),
            sort.as_str()
        );
        let response: LettersResponse = self.get_json(&path).await?;
        Ok(response.letters)
    }

    /// One row of a library page.
    pub async fn library_row(
        &self,
        library_id: &str,
        row: LibraryRow,
    ) -> Result<Vec<MediaItem>, ApiError> {
        let path = format!("api/libraries/{}/{}", segment(library_id), row.path());
        let response: RowResponse = self.get_json(&path).await?;
        Ok(response.items)
    }

    /// `GET /api/media/{id}`.
    pub async fn media_item(&self, id: &str) -> Result<MediaItem, ApiError> {
        self.get_json(&format!("api/media/{}", segment(id))).await
    }

    /// `GET /api/media/{id}/details`.
    pub async fn item_details(&self, id: &str) -> Result<ItemDetails, ApiError> {
        self.get_json(&format!("api/media/{}/details", segment(id)))
            .await
    }

    /// `GET /api/media/{id}/people`: cast and crew.
    pub async fn item_people(&self, id: &str) -> Result<Vec<Credit>, ApiError> {
        let response: PeopleResponse = self
            .get_json(&format!("api/media/{}/people", segment(id)))
            .await?;
        Ok(response.items)
    }

    /// `GET /api/media/{id}/collection`; `None` when the film is in no
    /// collection (`204 No Content`).
    pub async fn item_collection(&self, id: &str) -> Result<Option<Collection>, ApiError> {
        let path = format!("api/media/{}/collection", segment(id));
        let value: Option<serde_json::Value> = self.send(self.authed(Method::GET, &path)?).await?;
        value
            .map(|v| serde_json::from_value(v).map_err(|e| ApiError::Decode(e.to_string())))
            .transpose()
    }

    /// `GET /api/collections/{id}`.
    pub async fn collection(&self, id: &str) -> Result<Collection, ApiError> {
        self.get_json(&format!("api/collections/{}", segment(id)))
            .await
    }

    /// `GET /api/media/{id}/file-status`: whether the file is missing or was
    /// replaced lately. `None` on servers without [`crate::files::FEATURE`].
    pub async fn file_status(&self, id: &str) -> Result<Option<FileStatus>, ApiError> {
        if !self.has_feature(crate::files::FEATURE).await {
            return Ok(None);
        }
        self.get_json(&format!("api/media/{}/file-status", segment(id)))
            .await
            .map(Some)
    }

    /// `GET /api/media/file-flags`: the file marks of every card. Ask at most
    /// every five minutes. `None` on servers without
    /// [`crate::files::FEATURE`].
    pub async fn file_flags(&self) -> Result<Option<FileFlags>, ApiError> {
        if !self.has_feature(crate::files::FEATURE).await {
            return Ok(None);
        }
        self.get_json("api/media/file-flags").await.map(Some)
    }

    /// `GET /api/media/{id}/season-cards`: the seasons of a series.
    pub async fn season_cards(&self, series_id: &str) -> Result<Vec<SeasonCard>, ApiError> {
        let response: SeasonCardsResponse = self
            .get_json(&format!("api/media/{}/season-cards", segment(series_id)))
            .await
            .or_else(gone)?;
        Ok(response.items)
    }

    /// `GET /api/media/{id}/seasons/{n}/episodes`.
    pub async fn season(&self, series_id: &str, season: i32) -> Result<SeasonPage, ApiError> {
        self.get_json(&format!(
            "api/media/{}/seasons/{season}/episodes",
            segment(series_id)
        ))
        .await
        .or_else(gone)
    }

    /// `GET /api/media/{id}/state`: the viewer's watched/favourite flags.
    pub async fn item_state(&self, id: &str) -> Result<ItemFlags, ApiError> {
        let value: Option<ItemFlags> = self
            .get_json(&format!("api/media/{}/state", segment(id)))
            .await?;
        Ok(value.unwrap_or_default())
    }

    /// `PUT /api/media/{id}/state`. For a series card this marks the series.
    pub async fn set_item_state(&self, id: &str, update: FlagsUpdate) -> Result<(), ApiError> {
        let path = format!("api/media/{}/state", segment(id));
        let _: Option<serde_json::Value> = self
            .send(self.authed(Method::PUT, &path)?.json(&update))
            .await?;
        Ok(())
    }

    /// `PUT /api/media/{id}/seasons/{n}/state`: every episode of a season.
    pub async fn set_season_state(
        &self,
        series_id: &str,
        season: i32,
        update: FlagsUpdate,
    ) -> Result<(), ApiError> {
        let path = format!("api/media/{}/seasons/{season}/state", segment(series_id));
        let _: Option<serde_json::Value> = self
            .send(self.authed(Method::PUT, &path)?.json(&update))
            .await?;
        Ok(())
    }

    /// `GET /api/people/{id}`.
    pub async fn person(&self, id: &str) -> Result<Person, ApiError> {
        self.get_json(&format!("api/people/{}", segment(id))).await
    }

    /// `GET /api/search?q=&limit=`. The query must have 2 to 100 characters.
    pub async fn search(&self, query: &str, limit: u32) -> Result<SearchResults, ApiError> {
        let query = query.trim();
        let chars = query.chars().count();
        if !crate::browse::SEARCH_QUERY_CHARS.contains(&chars) {
            return Ok(SearchResults {
                query: query.to_owned(),
                ..Default::default()
            });
        }
        let params = form(&[("q", query), ("limit", &limit.clamp(1, 50).to_string())]);
        self.get_json(&format!("api/search?{params}")).await
    }

    /// The widths the server makes picture copies in (asked once).
    pub async fn image_steps(&self) -> Vec<u32> {
        if let Some(steps) = self.image_steps.get() {
            return steps.clone();
        }
        self.learn_hello().await;
        self.image_steps.get().cloned().unwrap_or_default()
    }

    /// The server's feature flags from `/api/client/hello` (asked once;
    /// empty for servers without it).
    pub async fn features(&self) -> Vec<String> {
        if let Some(features) = self.features.get() {
            return features.clone();
        }
        self.learn_hello().await;
        self.features.get().cloned().unwrap_or_default()
    }

    /// Whether the server has this feature flag.
    pub async fn has_feature(&self, name: &str) -> bool {
        self.features().await.iter().any(|f| f == name)
    }

    /// Asks `/api/client/hello` and keeps the parts used later. A failed
    /// request is asked again next time (the server may be restarting).
    async fn learn_hello(&self) {
        let Ok(_guard) = self.hello_gate.try_lock() else {
            // Share failure too: don't queue a timeout per waiting image.
            // An independent later request may try again.
            drop(self.hello_gate.lock().await);
            return;
        };
        if self.features.get().is_some() {
            return;
        }
        if let Ok(hello) = self.hello().await {
            let features = hello
                .as_ref()
                .map(|h| h.features.clone())
                .unwrap_or_default();
            let steps = hello
                .filter(|h| h.features.iter().any(|f| f == "image_variants"))
                .map(|h| h.image_variants)
                .unwrap_or_default();
            let _ = self.image_steps.set(steps);
            let _ = self.features.set(features);
        }
    }

    /// `POST /api/reports` (feature `bug_reports`): sends a bug report with
    /// an optional picture. Clean the log with
    /// [`crate::reports::redact_log`] first.
    pub async fn send_bug_report(
        &self,
        report: &crate::reports::BugReport,
        screenshot: Option<&crate::reports::Screenshot>,
    ) -> Result<crate::reports::ReportCreated, ApiError> {
        let (content_type, body) = crate::reports::multipart_body(report, screenshot)
            .map_err(|e| ApiError::Decode(e.to_string()))?;
        self.send(
            self.authed(Method::POST, "api/reports")?
                .header(reqwest::header::CONTENT_TYPE, content_type)
                .body(body),
        )
        .await
    }

    /// Like [`Self::image`], but asks for a copy at least `width` pixels
    /// wide (`?w=`) when the server makes them; the original otherwise.
    pub async fn image_sized(
        &self,
        path: &str,
        width: u32,
        etag: Option<&str>,
        last_modified: Option<&str>,
    ) -> Result<ImageResponse, ApiError> {
        let steps = self.image_steps().await;
        self.image(&sized_path(path, width, &steps), etag, last_modified)
            .await
    }

    /// Fetches an image by its server-relative path (`poster_url` and
    /// friends), sending the session in the header, never in the URL.
    /// Pass the validators of a cached copy to get
    /// [`ImageResponse::NotModified`] when it is still current.
    pub async fn image(
        &self,
        path: &str,
        etag: Option<&str>,
        last_modified: Option<&str>,
    ) -> Result<ImageResponse, ApiError> {
        use reqwest::header::{ETAG, IF_MODIFIED_SINCE, IF_NONE_MATCH, LAST_MODIFIED};
        let mut request = self.authed(Method::GET, path.trim_start_matches('/'))?;
        if let Some(etag) = etag {
            request = request.header(IF_NONE_MATCH, etag);
        }
        if let Some(date) = last_modified {
            request = request.header(IF_MODIFIED_SINCE, date);
        }
        let response = self.execute(request).await?;
        let status = response.status();
        if status == reqwest::StatusCode::NOT_MODIFIED {
            return Ok(ImageResponse::NotModified);
        }
        let header = |name| {
            response
                .headers()
                .get(name)
                .and_then(|v: &HeaderValue| v.to_str().ok())
                .map(str::to_owned)
        };
        let etag = header(ETAG);
        let last_modified = header(LAST_MODIFIED);
        let retry_after = header(RETRY_AFTER);
        let body = response.bytes().await.map_err(|e| self.map_error(&e))?;
        if !status.is_success() {
            return Err(ApiError::from_response(
                status.as_u16(),
                retry_after.as_deref(),
                &body,
            ));
        }
        Ok(ImageResponse::Fresh {
            bytes: body.to_vec(),
            etag,
            last_modified,
        })
    }

    // ---- music --------------------------------------------------------------

    /// `GET /api/music/{library}/albums`.
    pub async fn music_albums(
        &self,
        library_id: &str,
        query: &MusicQuery,
    ) -> Result<Vec<Album>, ApiError> {
        self.music_list(library_id, "albums", query).await
    }

    /// `GET /api/music/{library}/artists`.
    pub async fn music_artists(
        &self,
        library_id: &str,
        query: &MusicQuery,
    ) -> Result<Vec<Artist>, ApiError> {
        self.music_list(library_id, "artists", query).await
    }

    /// `GET /api/music/{library}/tracks`.
    pub async fn music_tracks(
        &self,
        library_id: &str,
        query: &MusicQuery,
    ) -> Result<Vec<Track>, ApiError> {
        self.music_list(library_id, "tracks", query).await
    }

    /// `GET /api/music/{library}/genres`.
    pub async fn music_genres(&self, library_id: &str) -> Result<Vec<Genre>, ApiError> {
        self.get_json(&format!("api/music/{}/genres", segment(library_id)))
            .await
    }

    async fn music_list<T: DeserializeOwned>(
        &self,
        library_id: &str,
        kind: &str,
        query: &MusicQuery,
    ) -> Result<Vec<T>, ApiError> {
        let params = music_params(query);
        let mut path = format!("api/music/{}/{kind}", segment(library_id));
        if !params.is_empty() {
            path.push('?');
            path.push_str(&params);
        }
        self.get_json(&path).await
    }

    /// `GET /api/music/albums/{id}`.
    pub async fn album(&self, id: &str) -> Result<AlbumDetail, ApiError> {
        self.get_json(&format!("api/music/albums/{}", segment(id)))
            .await
    }

    /// `GET /api/music/artists/{id}`.
    pub async fn artist(&self, id: &str) -> Result<ArtistDetail, ApiError> {
        self.get_json(&format!("api/music/artists/{}", segment(id)))
            .await
    }

    /// `GET /api/music/liked`: the viewer's liked tracks.
    pub async fn liked_tracks(&self) -> Result<Vec<Track>, ApiError> {
        self.get_json("api/music/liked").await
    }

    /// `PUT /api/music/tracks/{id}/like`.
    pub async fn like_track(&self, id: &str, liked: bool) -> Result<(), ApiError> {
        let path = format!("api/music/tracks/{}/like", segment(id));
        let body = serde_json::json!({ "liked": liked });
        let _: Option<serde_json::Value> = self
            .send(self.authed(Method::PUT, &path)?.json(&body))
            .await?;
        Ok(())
    }

    /// `GET /api/music/tracks/{id}/lyrics`; `None` when the track has none.
    pub async fn lyrics(&self, id: &str) -> Result<Option<Lyrics>, ApiError> {
        let path = format!("api/music/tracks/{}/lyrics", segment(id));
        match self.get_json::<Option<Lyrics>>(&path).await {
            Ok(lyrics) => Ok(lyrics.filter(|l| !l.text.trim().is_empty())),
            Err(e) if e.status() == Some(404) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// `GET /api/music/playlists`.
    pub async fn playlists(&self) -> Result<Vec<Playlist>, ApiError> {
        self.get_json("api/music/playlists").await
    }

    /// `GET /api/music/playlists/{id}`.
    pub async fn playlist(&self, id: &str) -> Result<PlaylistDetail, ApiError> {
        self.get_json(&format!("api/music/playlists/{}", segment(id)))
            .await
    }

    /// `POST /api/music/playlists`: a new playlist; returns its id.
    pub async fn create_playlist(
        &self,
        name: &str,
        track_ids: &[String],
    ) -> Result<String, ApiError> {
        #[derive(serde::Deserialize)]
        struct Created {
            id: String,
        }
        let body = serde_json::json!({ "name": name, "track_ids": track_ids });
        let created: Created = self
            .send(
                self.authed(Method::POST, "api/music/playlists")?
                    .json(&body),
            )
            .await?;
        Ok(created.id)
    }

    /// `POST /api/music/playlists/{id}/tracks`: appends tracks.
    pub async fn add_to_playlist(&self, id: &str, track_ids: &[String]) -> Result<(), ApiError> {
        let path = format!("api/music/playlists/{}/tracks", segment(id));
        let body = serde_json::json!({ "track_ids": track_ids });
        let _: Option<serde_json::Value> = self
            .send(self.authed(Method::POST, &path)?.json(&body))
            .await?;
        Ok(())
    }

    /// `PUT /api/music/playlists/{id}`: renames a playlist and/or replaces
    /// its tracks. `None` leaves that part as it is.
    pub async fn update_playlist(
        &self,
        id: &str,
        name: Option<&str>,
        track_ids: Option<&[String]>,
    ) -> Result<(), ApiError> {
        let path = format!("api/music/playlists/{}", segment(id));
        let mut body = serde_json::Map::new();
        if let Some(name) = name {
            body.insert("name".to_owned(), serde_json::json!(name));
        }
        if let Some(ids) = track_ids {
            body.insert("track_ids".to_owned(), serde_json::json!(ids));
        }
        let _: Option<serde_json::Value> = self
            .send(self.authed(Method::PUT, &path)?.json(&body))
            .await?;
        Ok(())
    }

    /// `DELETE /api/music/playlists/{id}`.
    pub async fn delete_playlist(&self, id: &str) -> Result<(), ApiError> {
        let path = format!("api/music/playlists/{}", segment(id));
        let _: Option<serde_json::Value> = self.send(self.authed(Method::DELETE, &path)?).await?;
        Ok(())
    }

    /// `POST /api/activity/heartbeat`: what the audio player plays.
    pub async fn music_heartbeat(&self, beat: &MusicHeartbeat) -> Result<(), ApiError> {
        let _: Option<serde_json::Value> = self
            .send(
                self.authed(Method::POST, "api/activity/heartbeat")?
                    .json(beat),
            )
            .await?;
        Ok(())
    }

    // ---- books ----------------------------------------------------------------

    /// `GET /api/audiobooks/{library}/books`.
    pub async fn audiobooks(
        &self,
        library_id: &str,
        query: &BooksQuery,
    ) -> Result<Vec<Audiobook>, ApiError> {
        let params = books_params(query);
        self.get_json(&format!(
            "api/audiobooks/{}/books?{params}",
            segment(library_id)
        ))
        .await
    }

    /// `GET /api/audiobooks/books/{id}`.
    pub async fn audiobook(&self, id: &str) -> Result<AudiobookDetail, ApiError> {
        self.get_json(&format!("api/audiobooks/books/{}", segment(id)))
            .await
    }

    /// `GET /api/audiobooks/continue`: books the viewer is listening to.
    pub async fn audiobooks_continue(&self) -> Result<Vec<Audiobook>, ApiError> {
        self.get_json("api/audiobooks/continue").await
    }

    /// `PUT /api/audiobooks/books/{id}/progress`.
    pub async fn audiobook_progress(
        &self,
        id: &str,
        progress: &AudiobookProgress,
    ) -> Result<(), ApiError> {
        let path = format!("api/audiobooks/books/{}/progress", segment(id));
        let _: Option<serde_json::Value> = self
            .send(self.authed(Method::PUT, &path)?.json(progress))
            .await?;
        Ok(())
    }

    /// `POST /api/audiobooks/books/{id}/bookmarks`.
    pub async fn add_bookmark(
        &self,
        book_id: &str,
        position_seconds: f64,
        note: Option<&str>,
    ) -> Result<Bookmark, ApiError> {
        let path = format!("api/audiobooks/books/{}/bookmarks", segment(book_id));
        let body =
            serde_json::json!({ "position_seconds": position_seconds.max(0.0), "note": note });
        self.send(self.authed(Method::POST, &path)?.json(&body))
            .await
    }

    /// `DELETE /api/audiobooks/bookmarks/{id}`.
    pub async fn delete_bookmark(&self, id: &str) -> Result<(), ApiError> {
        let path = format!("api/audiobooks/bookmarks/{}", segment(id));
        let _: Option<serde_json::Value> = self.send(self.authed(Method::DELETE, &path)?).await?;
        Ok(())
    }

    /// `GET /api/ebooks/{library}/books`.
    pub async fn ebooks(
        &self,
        library_id: &str,
        query: &BooksQuery,
    ) -> Result<Vec<Ebook>, ApiError> {
        let params = books_params(query);
        self.get_json(&format!(
            "api/ebooks/{}/books?{params}",
            segment(library_id)
        ))
        .await
    }

    /// `GET /api/ebooks/books/{id}`.
    pub async fn ebook(&self, id: &str) -> Result<EbookDetail, ApiError> {
        self.get_json(&format!("api/ebooks/books/{}", segment(id)))
            .await
    }

    /// `GET /api/ebooks/continue`: books the viewer is reading.
    pub async fn ebooks_continue(&self) -> Result<Vec<Ebook>, ApiError> {
        self.get_json("api/ebooks/continue").await
    }

    /// `PUT /api/ebooks/books/{id}/progress`.
    pub async fn ebook_progress(&self, id: &str, progress: &EbookProgress) -> Result<(), ApiError> {
        let path = format!("api/ebooks/books/{}/progress", segment(id));
        let _: Option<serde_json::Value> = self
            .send(self.authed(Method::PUT, &path)?.json(progress))
            .await?;
        Ok(())
    }

    /// `GET /api/ebooks/files/{id}/pages`: page count of a comic.
    pub async fn comic_info(&self, file_id: &str) -> Result<ComicInfo, ApiError> {
        self.get_json(&format!("api/ebooks/files/{}/pages", segment(file_id)))
            .await
    }

    /// Downloads a file by its server-relative path (a book's content), with
    /// the session in the header. Refuses bodies over `max_bytes`.
    pub async fn file_bytes(&self, path: &str, max_bytes: u64) -> Result<Vec<u8>, ApiError> {
        let response = self
            .execute(self.authed(Method::GET, path.trim_start_matches('/'))?)
            .await?;
        let status = response.status();
        if response.content_length().is_some_and(|l| l > max_bytes) {
            return Err(ApiError::Decode("file_too_large".to_owned()));
        }
        let retry_after = response
            .headers()
            .get(RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let body = response.bytes().await.map_err(|e| self.map_error(&e))?;
        if !status.is_success() {
            return Err(ApiError::from_response(
                status.as_u16(),
                retry_after.as_deref(),
                &body,
            ));
        }
        if body.len() as u64 > max_bytes {
            return Err(ApiError::Decode("file_too_large".to_owned()));
        }
        Ok(body.to_vec())
    }

    /// The `Authorization` header value of this session, for the stream
    /// proxy. A credential: do not log it.
    pub(crate) fn session_header(&self) -> Result<HeaderValue, ApiError> {
        let token = self.token().ok_or(ApiError::NotSignedIn)?;
        let mut value = HeaderValue::from_str(&authorization(&self.info, &token))
            .map_err(|_| ApiError::Setup("token is not a valid header value".to_owned()))?;
        value.set_sensitive(true);
        Ok(value)
    }

    // ---- generic helpers -------------------------------------------------

    // ---- playback ---------------------------------------------------------

    /// `POST /api/media/{id}/playback`: starts a playback session.
    pub async fn start_playback(
        &self,
        item_id: &str,
        request: &StartRequest,
    ) -> Result<StartResponse, ApiError> {
        let path = format!("api/media/{}/playback", segment(item_id));
        self.send(self.authed(Method::POST, &path)?.json(request))
            .await
    }

    /// `POST /api/telemetry/playback-progress`. A `stop` or `ended` event
    /// ends the server session.
    pub async fn report_progress(
        &self,
        progress: &PlaybackProgress,
    ) -> Result<ProgressAck, ApiError> {
        self.send(
            self.authed(Method::POST, "api/telemetry/playback-progress")?
                .json(progress),
        )
        .await
    }

    /// `DELETE /api/playback/{session}`: ends a session without a report.
    /// A session the server no longer knows counts as stopped.
    pub async fn stop_playback(&self, session_id: &str) -> Result<(), ApiError> {
        let path = format!("api/playback/{}", segment(session_id));
        let result: Result<Option<serde_json::Value>, _> =
            self.send(self.authed(Method::DELETE, &path)?).await;
        match result {
            Ok(_) => Ok(()),
            Err(e) if e.status() == Some(404) => Ok(()),
            Err(e) => Err(e),
        }
    }

    /// `GET /api/media/{id}/next`: the episode after `item_id`, or `None` at
    /// the end of a series (and for films).
    pub async fn next_episode(&self, item_id: &str) -> Result<Option<NextEpisode>, ApiError> {
        let path = format!("api/media/{}/next", segment(item_id));
        match self.get_json::<Option<NextEpisode>>(&path).await {
            Ok(next) => Ok(next.filter(|n| !n.id.is_empty())),
            Err(e) if e.status() == Some(404) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// `GET /api/media/{id}/trickplay`: seek-bar preview thumbnails, or
    /// `None` while the server has not made them (`404`).
    pub async fn trickplay(&self, item_id: &str) -> Result<Option<TrickplayManifest>, ApiError> {
        let path = format!("api/media/{}/trickplay", segment(item_id));
        match self.get_json::<TrickplayManifest>(&path).await {
            Ok(manifest) => Ok(Some(manifest).filter(TrickplayManifest::is_usable)),
            Err(e) if e.status() == Some(404) => Ok(None),
            Err(e) => Err(e),
        }
    }

    /// Opens a WebSocket on `path`, with the same connection rules
    /// (certificates, proxy) as every other call. The session is not sent
    /// here: the server reads it from the first frame.
    pub(crate) async fn upgrade(&self, path: &str) -> Result<reqwest::Upgraded, ApiError> {
        use reqwest::header::{
            CONNECTION, SEC_WEBSOCKET_ACCEPT, SEC_WEBSOCKET_KEY, SEC_WEBSOCKET_VERSION, UPGRADE,
        };
        use tokio_tungstenite::tungstenite::handshake::{client::generate_key, derive_accept_key};

        let key = generate_key();
        let response = self
            .request(Method::GET, path)
            .header(CONNECTION, "Upgrade")
            .header(UPGRADE, "websocket")
            .header(SEC_WEBSOCKET_VERSION, "13")
            .header(SEC_WEBSOCKET_KEY, &key)
            .send()
            .await
            .map_err(|e| self.map_error(&e))?;
        let status = response.status();
        if status != reqwest::StatusCode::SWITCHING_PROTOCOLS {
            return Err(ApiError::from_response(status.as_u16(), None, b""));
        }
        let accepted = response
            .headers()
            .get(SEC_WEBSOCKET_ACCEPT)
            .is_some_and(|v| v.as_bytes() == derive_accept_key(key.as_bytes()).as_bytes());
        if !accepted {
            return Err(ApiError::Decode("not_a_websocket".to_owned()));
        }
        response.upgrade().await.map_err(|e| self.map_error(&e))
    }

    /// Absolute URL of a server-relative stream or subtitle URL from
    /// [`StartResponse`] (keeps its `?ticket=`). Contains a credential: do
    /// not log it.
    pub fn stream_url(&self, relative: &str) -> url::Url {
        self.address.join(relative)
    }

    /// `GET` a JSON endpoint with the session, e.g. `api/libraries`. For
    /// endpoints that do not have a typed method yet.
    pub async fn get_json<T: DeserializeOwned>(&self, path: &str) -> Result<T, ApiError> {
        self.send(self.authed(Method::GET, path)?).await
    }

    /// `POST` with the session and no body; decodes the JSON answer.
    pub(crate) async fn post_json_empty<T: DeserializeOwned>(
        &self,
        path: &str,
    ) -> Result<T, ApiError> {
        self.send(self.authed(Method::POST, path)?).await
    }

    fn request(&self, method: Method, path: &str) -> RequestBuilder {
        self.http.request(method, self.address.join(path))
    }

    pub(crate) fn authed(&self, method: Method, path: &str) -> Result<RequestBuilder, ApiError> {
        let value = self.session_header()?;
        Ok(self.request(method, path).header(AUTHORIZATION, value))
    }

    /// Sends a request. When the server refuses its access token, renews the
    /// session and sends it once more.
    async fn execute(&self, request: RequestBuilder) -> Result<reqwest::Response, ApiError> {
        let request = request.build().map_err(|e| self.map_error(&e))?;
        self.execute_with(&self.http, request).await
    }

    /// [`Self::execute`] on another connection pool (media streams).
    pub(crate) async fn execute_with(
        &self,
        http: &reqwest::Client,
        request: reqwest::Request,
    ) -> Result<reqwest::Response, ApiError> {
        let mut request = request;
        let sent = request.headers().get(AUTHORIZATION).cloned();
        if let Some(sent) = &sent
            && self.session.as_ref().is_some_and(|s| s.ends_soon())
            && self.renewable(sent)
            // Not renewed: the token may still do, and a refusal is handled below.
            && self.renew_session(sent.clone()).await.is_ok()
        {
            let header = self.session_header()?;
            request.headers_mut().insert(AUTHORIZATION, header);
        }
        let sent = request.headers().get(AUTHORIZATION).cloned();
        let again = request.try_clone();
        let response = http
            .execute(request)
            .await
            .map_err(|e| self.map_error(&e))?;
        let (Some(sent), Some(mut again)) = (sent, again) else {
            return Ok(response);
        };
        if response.status() != reqwest::StatusCode::UNAUTHORIZED || !self.renewable(&sent) {
            return Ok(response);
        }
        // Other 401 answers (a wrong current password) are not about the token.
        let body = response.bytes().await.map_err(|e| self.map_error(&e))?;
        let refused = ApiError::from_response(401, None, &body);
        if !matches!(&refused, ApiError::Http { code: Some(c), .. } if c == "invalid_token") {
            return Err(refused);
        }
        self.renew_session(sent).await?;
        again
            .headers_mut()
            .insert(AUTHORIZATION, self.session_header()?);
        http.execute(again).await.map_err(|e| self.map_error(&e))
    }

    /// Whether a call refused with the header `sent` may succeed with newer
    /// tokens: there are some already, or a refresh token to get them.
    fn renewable(&self, sent: &HeaderValue) -> bool {
        self.session
            .as_ref()
            .and_then(|s| s.tokens())
            .is_some_and(|t| t.refresh.is_some())
            || self.session_header().is_ok_and(|now| now != *sent)
    }

    /// Renews the session after the header `refused` was turned down. Runs
    /// on its own task: the answer carries the only valid refresh token, so
    /// it must be stored even if the caller stops waiting.
    async fn renew_session(&self, refused: HeaderValue) -> Result<(), ApiError> {
        let client = self.clone();
        tokio::spawn(async move { client.renew(&refused).await })
            .await
            .map_err(|e| ApiError::Setup(e.to_string()))?
    }

    async fn renew(&self, refused: &HeaderValue) -> Result<(), ApiError> {
        let session = self.session.as_ref().ok_or(ApiError::NotSignedIn)?;
        let _one_at_a_time = session.gate.lock().await;
        // Renewed meanwhile by another call, or by another copy of the app.
        if self.session_header()? != *refused {
            return Ok(());
        }
        let _one_copy_at_a_time = session.lock_stored().await;
        if session.adopt_stored().await && self.session_header()? != *refused {
            return Ok(());
        }
        let refresh = session.tokens().and_then(|t| t.refresh);
        let expired = || ApiError::from_response(401, None, br#"{"error_code":"invalid_token"}"#);
        let refresh = refresh.ok_or_else(expired)?;
        let request = self
            .request(Method::POST, "api/auth/refresh")
            .json(&serde_json::json!({ "refresh_token": refresh.expose() }));
        let response = request.send().await.map_err(|e| self.map_error(&e))?;
        match self.read_json::<LoginResponse>(response).await {
            Ok(login) => {
                session.renewed(Tokens::from(&login)).await;
                session.expires_in(login.expires_in);
                Ok(())
            }
            Err(e) => {
                // Only a clear refusal ends the session. No connection or a
                // busy server is that error, and a later call tries again.
                if e.status() == Some(401) {
                    session.drop_refresh();
                }
                Err(e)
            }
        }
    }

    pub(crate) async fn send<T: DeserializeOwned>(
        &self,
        request: RequestBuilder,
    ) -> Result<T, ApiError> {
        let response = self.execute(request).await?;
        self.read_json(response).await
    }

    async fn read_json<T: DeserializeOwned>(
        &self,
        response: reqwest::Response,
    ) -> Result<T, ApiError> {
        let status = response.status();
        let retry_after = response
            .headers()
            .get(RETRY_AFTER)
            .and_then(|v| v.to_str().ok())
            .map(str::to_owned);
        let body = response.bytes().await.map_err(|e| self.map_error(&e))?;
        if !status.is_success() {
            let error = ApiError::from_response(status.as_u16(), retry_after.as_deref(), &body);
            tracing::debug!(status = status.as_u16(), kind = ?error.kind(), "api error");
            return Err(error);
        }
        if status == reqwest::StatusCode::NO_CONTENT || body.is_empty() {
            // `204 No Content`: decodes into `Option::None` or `()`.
            return serde_json::from_slice(b"null").map_err(|e| ApiError::Decode(e.to_string()));
        }
        serde_json::from_slice(&body).map_err(|e| ApiError::Decode(e.to_string()))
    }
}

impl ApiClient {
    pub(crate) fn map_error(&self, error: &reqwest::Error) -> ApiError {
        let mapped = ApiError::from_reqwest(error);
        match (&mapped, self.verifier.take_issue()) {
            (ApiError::Tls(_) | ApiError::Connect(_), Some(issue)) => ApiError::Certificate(issue),
            _ => mapped,
        }
    }
}

/// Query string of `GET /api/libraries/{id}/items`.
fn library_params(query: &LibraryQuery) -> String {
    let page = query.page.max(1).to_string();
    let size = query.page_size.min(200).to_string();
    let mut pairs: Vec<(&str, &str)> = vec![("page", &page)];
    if query.page_size > 0 {
        pairs.push(("page_size", &size));
    }
    pairs.push(("sort", query.sort.as_str()));
    if let Some(letter) = query.letter.as_deref().filter(|l| !l.is_empty()) {
        pairs.push(("letter", letter));
    }
    if let Some(q) = query.q.as_deref().map(str::trim).filter(|q| !q.is_empty()) {
        pairs.push(("q", q));
    }
    form(&pairs)
}

/// Query string of the music lists.
fn music_params(query: &MusicQuery) -> String {
    let limit = query.limit.map(|l| l.to_string());
    let offset = query.offset.map(|o| o.to_string());
    let mut pairs: Vec<(&str, &str)> = Vec::new();
    if let Some(q) = text(&query.q) {
        pairs.push(("q", q));
    }
    if let Some(artist) = text(&query.artist) {
        pairs.push(("artist", artist));
    }
    if let Some(genre) = text(&query.genre) {
        pairs.push(("genre", genre));
    }
    if let Some(sort) = text(&query.sort) {
        pairs.push(("sort", sort));
    }
    if let Some(limit) = limit.as_deref() {
        pairs.push(("limit", limit));
    }
    if let Some(offset) = offset.as_deref() {
        pairs.push(("offset", offset));
    }
    if query.liked {
        pairs.push(("liked", "true"));
    }
    form(&pairs)
}

fn books_params(query: &BooksQuery) -> String {
    let mut pairs: Vec<(&str, &str)> = Vec::new();
    if let Some(q) = text(&query.q) {
        pairs.push(("q", q));
    }
    if let Some(filter) = text(&query.filter) {
        pairs.push(("filter", filter));
    }
    if let Some(sort) = text(&query.sort) {
        pairs.push(("sort", sort));
    }
    form(&pairs)
}

fn text(value: &Option<String>) -> Option<&str> {
    value.as_deref().map(str::trim).filter(|v| !v.is_empty())
}

/// `application/x-www-form-urlencoded` pairs. Kept out of `async` code: the
/// serializer is not `Send`.
fn form(pairs: &[(&str, &str)]) -> String {
    let mut serializer = url::form_urlencoded::Serializer::new(String::new());
    for (key, value) in pairs {
        serializer.append_pair(key, value);
    }
    serializer.finish()
}

/// Servers differ in how they answer for a series or season that has nothing
/// to show: an empty list, or `404`. Both are an empty answer.
fn gone<T: Default>(error: ApiError) -> Result<T, ApiError> {
    if error.status() == Some(404) {
        Ok(T::default())
    } else {
        Err(error)
    }
}

/// Percent-encodes one path segment (ids come from the server, but are not
/// trusted to be URL-safe).
pub(crate) fn segment(value: &str) -> String {
    url::form_urlencoded::byte_serialize(value.as_bytes())
        .collect::<String>()
        .replace('+', "%20")
}

/// `Authorization: LisekMovie Client="…", Device="…", DeviceId="…", Version="…", Token="…"`.
fn authorization(info: &ClientInfo, token: &SessionToken) -> String {
    format!(
        "LisekMovie Client=\"{}\", Device=\"{}\", DeviceId=\"{}\", Version=\"{}\", Token=\"{}\"",
        header_safe(&info.client),
        header_safe(&info.device),
        header_safe(&info.device_id),
        header_safe(&info.version),
        token.expose()
    )
}

/// Keeps a value inside its quotes: drops `"`, `\`, `,` and non-ASCII-printable characters.
fn header_safe(value: &str) -> String {
    value
        .chars()
        .filter(|c| c.is_ascii_graphic() || *c == ' ')
        .filter(|c| !matches!(c, '"' | '\\' | ','))
        .collect()
}

/// `path` with `w=<step>`: the smallest of the server's `steps` at least
/// `width` wide; unchanged when the server makes no copies or `width` is
/// past the largest step (the original is better then).
pub fn sized_path(path: &str, width: u32, steps: &[u32]) -> String {
    match steps.iter().copied().filter(|s| *s >= width).min() {
        Some(step) if !path.is_empty() => {
            let separator = if path.contains('?') { '&' } else { '?' };
            format!("{path}{separator}w={step}")
        }
        _ => path.to_owned(),
    }
}

pub(crate) fn build_http(
    info: &ClientInfo,
    provider: Arc<rustls::crypto::CryptoProvider>,
    verifier: Arc<LisekVerifier>,
    timeout: Option<Duration>,
) -> Result<reqwest::Client, ApiError> {
    let tls = rustls::ClientConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .map_err(|e| ApiError::Setup(e.to_string()))?
        .dangerous()
        .with_custom_certificate_verifier(verifier)
        .with_no_client_auth();
    let builder = reqwest::Client::builder()
        .tls_backend_preconfigured(tls)
        .connect_timeout(CONNECT_TIMEOUT);
    let builder = match timeout {
        Some(total) => builder.timeout(total),
        // Streams last as long as the film; only a stalled read fails.
        None => builder.read_timeout(REQUEST_TIMEOUT),
    };
    let mut headers = reqwest::header::HeaderMap::new();
    for (name, value) in info.headers() {
        if let Ok(value) = HeaderValue::from_str(&value) {
            headers.insert(name, value);
        }
    }
    builder
        .default_headers(headers)
        .user_agent(format!(
            "{}/{}",
            header_safe(&info.client).replace(' ', "-"),
            header_safe(&info.version)
        ))
        .build()
        .map_err(|e| ApiError::Setup(e.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn authorization_header_format() {
        let info = ClientInfo {
            client: "LisekMovie Desktop".into(),
            device: "my \"pc\", home".into(),
            device_id: "abc".into(),
            version: "0.1.0".into(),
            platform: "windows".into(),
            arch: "x64".into(),
            os_version: None,
        };
        let header = authorization(&info, &SessionToken::new("t0k"));
        assert_eq!(
            header,
            "LisekMovie Client=\"LisekMovie Desktop\", Device=\"my pc home\", DeviceId=\"abc\", Version=\"0.1.0\", Token=\"t0k\""
        );
    }

    #[test]
    fn library_query_string() {
        let query = LibraryQuery {
            page: 2,
            page_size: 60,
            sort: crate::browse::LibrarySort::Recent,
            letter: Some("B".into()),
            q: Some(" a&b ".into()),
        };
        assert_eq!(
            library_params(&query),
            "page=2&page_size=60&sort=recent&letter=B&q=a%26b"
        );
        assert_eq!(segment("a b/c"), "a%20b%2Fc");
    }

    #[test]
    fn debug_hides_token() {
        let client = ApiClient::new(
            ServerAddress::parse("http://127.0.0.1:1").unwrap(),
            ClientInfo::new("c", "d", "i"),
        )
        .unwrap()
        .with_token(SessionToken::new("very-secret"));
        let text = format!("{client:?}");
        assert!(!text.contains("very-secret"));
        assert!(text.contains("signed_in: true"));
    }

    #[test]
    fn picture_copies_are_asked_for_by_step() {
        let steps = [342, 500, 780, 1280];
        assert_eq!(
            sized_path("/api/media/1/poster", 260, &steps),
            "/api/media/1/poster?w=342"
        );
        assert_eq!(
            sized_path("/api/media/1/poster", 500, &steps),
            "/api/media/1/poster?w=500"
        );
        assert_eq!(
            sized_path("/api/users/1/avatar?v=2", 100, &steps),
            "/api/users/1/avatar?v=2&w=342"
        );
        assert_eq!(
            sized_path("/api/media/1/backdrop", 1920, &steps),
            "/api/media/1/backdrop"
        );
        assert_eq!(
            sized_path("/api/media/1/poster", 260, &[]),
            "/api/media/1/poster",
            "older servers: the original"
        );
    }
}
