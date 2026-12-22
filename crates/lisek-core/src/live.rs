//! Live TV: the server's own channels (`/api/tv/*`) and those of an IPTV
//! playlist (`/api/livetv/*`), shown as one list, own channels first.
//!
//! A server may have only one of the two, or be too old for both, so one
//! list that cannot be read never hides the other.

use reqwest::Method;
use serde::{Deserialize, Serialize};

use crate::client::{ApiClient, segment};
use crate::error::ApiError;

/// The first segment of a channel can take the server 30 s, as long as any
/// other request is waited for.
const TUNE_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(45);

/// Programme guide window the server accepts.
const MAX_GUIDE_HOURS: u32 = 48;

/// Where a channel comes from: the two kinds have their own endpoints.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LiveSource {
    /// A channel made on the server from its own library.
    Own,
    /// A channel of an IPTV playlist.
    #[default]
    Iptv,
}

impl LiveSource {
    fn root(self) -> &'static str {
        match self {
            LiveSource::Own => "api/tv",
            LiveSource::Iptv => "api/livetv",
        }
    }
}

/// A channel is known by its source and id.
pub type LiveKey = (LiveSource, String);

/// One programme. Times are RFC 3339.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(default)]
pub struct LiveProgram {
    pub title: String,
    pub subtitle: Option<String>,
    pub description: Option<String>,
    pub starts_at: String,
    pub ends_at: String,
}

/// A channel with what is on now and next.
#[derive(Debug, Clone, PartialEq, Eq, Default, Deserialize)]
#[serde(default)]
pub struct LiveChannel {
    #[serde(skip)]
    pub source: LiveSource,
    pub id: String,
    pub name: String,
    pub number: Option<String>,
    pub group_title: Option<String>,
    /// See [`LiveChannel::logo`].
    pub has_logo: bool,
    pub logo_url: Option<String>,
    pub now: Option<LiveProgram>,
    pub next: Option<LiveProgram>,
}

impl LiveChannel {
    pub fn key(&self) -> LiveKey {
        (self.source, self.id.clone())
    }

    /// Path of the logo, if the channel has one.
    pub fn logo(&self) -> Option<String> {
        match self.source {
            LiveSource::Own => self
                .has_logo
                .then(|| format!("/api/tv/channels/{}/logo", segment(&self.id))),
            LiveSource::Iptv => self.logo_url.clone().filter(|url| !url.is_empty()),
        }
    }

    /// The group, unless it is empty.
    pub fn group(&self) -> Option<&str> {
        self.group_title
            .as_deref()
            .map(str::trim)
            .filter(|group| !group.is_empty())
    }

    /// "12  Name", or the name alone.
    pub fn label(&self) -> String {
        match self.number.as_deref().map(str::trim) {
            Some(number) if !number.is_empty() => format!("{number}  {}", self.name),
            _ => self.name.clone(),
        }
    }
}

/// A channel's programmes in the asked window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct GuideRow {
    pub channel: LiveKey,
    pub programs: Vec<LiveProgram>,
}

/// An opened channel. The stream needs no headers.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct LiveSession {
    #[serde(skip)]
    pub source: LiveSource,
    pub session_id: String,
    pub stream_url: String,
}

#[derive(Deserialize)]
struct OwnGuide {
    channel_id: String,
    #[serde(default)]
    programmes: Vec<LiveProgram>,
}

#[derive(Deserialize)]
struct IptvGuide {
    #[serde(default)]
    channels: Vec<IptvGuideChannel>,
}

#[derive(Deserialize)]
struct IptvGuideChannel {
    id: String,
    #[serde(default)]
    programs: Vec<LiveProgram>,
}

/// Both lists together; an error only when neither could be read. A server
/// without the endpoints (404) has no channels, which is not a failure.
fn merge<T>(
    own: Result<Vec<T>, ApiError>,
    iptv: Result<Vec<T>, ApiError>,
) -> Result<Vec<T>, ApiError> {
    let known = |list: Result<Vec<T>, ApiError>| match list {
        Err(error) if error.status() == Some(404) => Ok(Vec::new()),
        other => other,
    };
    match (known(own), known(iptv)) {
        (Ok(mut own), Ok(iptv)) => {
            own.extend(iptv);
            Ok(own)
        }
        (Err(error), _) | (_, Err(error)) if error.status() == Some(401) => Err(error),
        (Ok(list), Err(error)) | (Err(error), Ok(list)) => {
            tracing::warn!(?error, "one of the live TV lists was not loaded");
            if list.is_empty() {
                Err(error)
            } else {
                Ok(list)
            }
        }
        (Err(error), Err(_)) => Err(error),
    }
}

impl ApiClient {
    /// Every channel this account may watch, the server's own first.
    pub async fn live_channels(&self) -> Result<Vec<LiveChannel>, ApiError> {
        let list = |source: LiveSource| async move {
            let path = format!("{}/channels", source.root());
            let mut channels: Vec<LiveChannel> = self.get_json(&path).await?;
            for channel in &mut channels {
                channel.source = source;
            }
            Ok(channels)
        };
        let (own, iptv) = tokio::join!(list(LiveSource::Own), list(LiveSource::Iptv));
        merge(own, iptv)
    }

    /// The programmes of every channel, from `start` (RFC 3339) on.
    pub async fn live_guide(&self, start: &str, hours: u32) -> Result<Vec<GuideRow>, ApiError> {
        let hours = hours.clamp(1, MAX_GUIDE_HOURS);
        let start = segment(start);
        let own = async {
            let path = format!("api/tv/guide?from={start}&hours={hours}");
            let rows: Vec<OwnGuide> = self.get_json(&path).await?;
            let row = |r: OwnGuide| GuideRow {
                channel: (LiveSource::Own, r.channel_id),
                programs: r.programmes,
            };
            Ok(rows.into_iter().map(row).collect())
        };
        let iptv = async {
            let path = format!("api/livetv/guide?start={start}&hours={hours}");
            let guide: IptvGuide = self.get_json(&path).await?;
            let row = |r: IptvGuideChannel| GuideRow {
                channel: (LiveSource::Iptv, r.id),
                programs: r.programs,
            };
            Ok(guide.channels.into_iter().map(row).collect())
        };
        let (own, iptv) = tokio::join!(own, iptv);
        merge(own, iptv)
    }

    /// Opens a channel; answers once the stream can be played. `transcode`:
    /// the server re-encodes an IPTV stream that does not play as it is.
    pub async fn play_live(
        &self,
        channel: &LiveKey,
        transcode: bool,
    ) -> Result<LiveSession, ApiError> {
        #[derive(Serialize)]
        struct Request {
            #[serde(skip_serializing_if = "Option::is_none")]
            transcode: Option<bool>,
        }
        let (source, id) = channel;
        let path = format!("{}/channels/{}/play", source.root(), segment(id));
        let request = Request {
            transcode: (*source == LiveSource::Iptv).then_some(transcode),
        };
        let mut session: LiveSession = self
            .send(
                self.authed(Method::POST, &path)?
                    .timeout(TUNE_TIMEOUT)
                    .json(&request),
            )
            .await?;
        session.source = *source;
        Ok(session)
    }

    /// Ends watching. One the server already ended is fine.
    pub async fn stop_live(&self, session: &LiveSession) -> Result<(), ApiError> {
        let path = format!(
            "{}/sessions/{}",
            session.source.root(),
            segment(&session.session_id)
        );
        match self
            .send::<Option<serde_json::Value>>(self.authed(Method::DELETE, &path)?)
            .await
        {
            Err(error) if error.status() != Some(404) => Err(error),
            _ => Ok(()),
        }
    }
}
