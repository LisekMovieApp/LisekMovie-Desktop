# Server change proposals (TODO for the server owner)

Changes in `LisekMovie-app` that would help the native clients (desktop, Android, iOS). The
clients do **not** depend on any of them. Each open item says what they do until it lands.
Checked against the server on 2026-12-22 (commit `7c70575`).

Priority: **P1** clearly useful soon · **P2** nice to have · **P3** future.

## P1-8. Films with E-AC-3 sound cannot be streamed over HLS

**Symptom.** `GET /api/playback/{id}/hls/master.m3u8` answers 503 and the film never starts. It hits every HLS stream in
which E-AC-3 is copied, so a lower quality, another audio track or server-made subtitles of such a film, in every client
that declares `eac3`. Direct play of the same film works. Seen on the real server (a 1080p HEVC film with E-AC-3 5.1 in
720p) and reproduced with server commit 7c70575 and a made-up HEVC + E-AC-3 film.

**Confirmed on the new server** (1.1.0-beta, 2026-12-24 12:13): the journal has the line quoted below four times in 15
seconds, each followed by `status=503` on `/hls/master.m3u8`. Since then the clients play the original by themselves when
a lower quality does not start, so the film can be watched, but not in a lower quality.

**Cause.** `lisek-playback/src/command.rs`, the `-movflags` line near 343:
`+frag_keyframe+empty_moov+default_base_moof+frag_discont`. With `empty_moov` ffmpeg writes the header before the first
audio packet, but the E-AC-3 header needs that packet. The server log says
`Cannot write moov atom before EAC3 packets parsed.`

**Suggested fix.** Add `+delay_moov`, **only when the audio is copied E-AC-3**:

| Stream (server run in the cloud) | today | `+delay_moov` |
|---|---|---|
| video re-encoded, E-AC-3 copied, from 0 s and from 60 s | 503 | plays, timestamps match the playlist |
| video copied, E-AC-3 copied, from 60 s | not run | plays, timestamps match the playlist |
| video re-encoded, AAC, from 60 s | plays | plays |
| video copied, AAC, from 60 s | plays | **no packets for 30 s, so do not add it for every stream** |

To look at: re-encoded video with copied E-AC-3 started at 60 s had audio packets about 4 s older than the first picture
in the first segment. Their timestamps are right, so players should drop them, but it was not tried in a browser, on
Android or on iOS. E-AC-3 made by the encoder (`AudioCodecOut::Eac3`) was not tested either.

Another way is to turn E-AC-3 into AAC for HLS. It avoids the flag, but costs CPU and the surround bitstream.

**Test to add.** An HLS run of a short film with E-AC-3, from the start and from the middle.

## P1-7. A short grace period for a spent refresh token

`POST /api/auth/refresh` spends the presented token at once, and presenting it again answers
`401 refresh_token_reused` and deletes the session. That is right for a stolen token, but a
lost answer looks the same: the server has renewed the session, the reply never arrives
(Wi-Fi to mobile data, WireGuard reconnecting, the system stopping the app), and the client
still holds only the old token. Its next try ends the session and the user has to sign in.

Proposal: for 30 to 60 seconds after a renewal, accept the token that was just spent and
answer with a new pair for the same session, provided the new refresh token has not been
used yet. After that, or once the new token was used, keep today's behaviour.

Until then: the clients run one renewal at a time, finish it even when the screen that
needed it closes, never repeat it by themselves, and store the new pair before using it. A
lost answer still means signing in again.

## P1-3. Type `/api/me/list` and `/api/media/{id}/state` in OpenAPI

Both return `serde_json::Value`, so the spec has no schema. The web app's type is
`ListEntry { id, title, item_type, season, episode, position_seconds, duration_seconds,
watched, favorite }`. A `ToSchema` struct would let native clients generate it.

## P2-8. A refresh token after a password change

`POST /api/auth/password` always answers with a classic 30-day token, also when the session
had a refresh token or the body says `"refresh": true`. After changing the password that
device is therefore signed out after 30 days. Proposal: honour `"refresh": true` there, as
login does. Until then: clients drop the old refresh token and sign in again after 30 days.

## P2-2. Native-client capability preset

`ClientCapabilities.family` knows `chrome, edge, firefox, safari, tv, unknown`. A
`native` (or `mpv`) family with a full preset (all containers/codecs, HLS native, ASS
subtitles as-is) would let native clients omit the long capability list and lets admin
analytics show "Desktop app" instead of "unknown". Also allow subtitle delivery of the
original ASS/SRT file (not only WebVTT) for direct play, so mpv keeps ASS styling.

Until then: the desktop client sends the explicit capability list.

## P2-4. Base path support (`/lisek`) in the web panel

The API works behind a prefix-stripping reverse proxy, but the SvelteKit panel builds
absolute `/api` and route URLs (no `paths.base`). Native clients store `{base}` and work;
links the client opens in a browser (e.g. "Open admin panel") break under a sub-path.
Proposal: a `LISEK_BASE_PATH` setting used for SvelteKit `paths.base` and the API router.
Known limitation in the client until then.

## P2-6. Show the TLS certificate fingerprint in the admin panel

Servers behind a self-signed certificate are common at home (when the server or its proxy terminates TLS). In M3 the client will ask the
user to confirm the certificate's SHA-256 fingerprint on first use and then pin it. Showing
the same fingerprint in the web panel (Settings → Network) lets the user compare the two
instead of trusting blindly. Until then the client shows the fingerprint and explains how to
read it from a browser.

## P2-7. In-progress items only (`/api/me/continue`)

`GET /api/me/continue?limit=20` returns only the items in progress (started, not finished),
newest first, with the same entries as `/api/me/list`.

Why: "Continue watching" needs at most 20 entries, but clients fetch the whole
`/api/me/list` on every visit to the home page: 230 KB for a user with 1500 watched titles,
and it grows with every title watched.

Until then: clients fetch the full list and filter it themselves.

## P2-8. A download the iPhone can play

`POST /api/media/{id}/download-ticket` gives the original file, often MKV, which iOS cannot
open. A parameter such as `"container": "mp4"` would repack it (video copied, sound converted
to AAC where needed) without touching the original.

Until then: the iPhone app downloads only MP4, M4V and MOV and says so for other files.

## P2-9. `ETag` or `Last-Modified` on downloads

`GET` of a download supports `Range`, but says nothing about which version of the file it is.
A download continued after the file was replaced can join two different files.

Until then: clients compare the size and start over when it changed.

## P2-10. Sound formats the client can play

Music and audiobook tracks say `native: true` also for Ogg Vorbis and Opus. An iPhone cannot
play Ogg. As with video, the client could send the formats it plays, or ask for the converted
stream itself.

Until then: tracks in these formats end with an error on the iPhone.

## P3-3. Typed WebSocket events in OpenAPI

Document the `ServerEvent` JSON (`ready`, `library_changed`, `scan_progress`) as schemas,
so non-web clients don't need to read server code.

## Done in the server

- **P1-1, P2-5 Server identity:** `/api/client/hello` (and `/api/system/info`) return
  `server_id`, `server_name`, `api_version`, `min_api_version` and `features` in one request.
- **P1-2 OpenAPI of `/api/search`:** `q` and `limit` are query parameters.
- **P1-4 Uniform error body:** `{"error_code","message"}` everywhere, also for unknown paths
  (`not_found`); see the server's `docs/API_KLIENTOW.md`, section 5.
- **P1-5 Downscaled images (`?w=`):** Faza 41, `image_variants` in `/api/client/hello`
  (342, 500, 780, 1280; WebP when accepted). The desktop client asks for copies in
  `images.rs` (`ApiClient::image_sized`); backdrops still come whole. JSON is compressed for
  clients that send `Accept-Encoding` (`http_compression`).
- **P1-6 Bug reports (`POST /api/reports`):** `LisekMovie-app` ab6ac22 (2026-12-19), see
  [`BUG_REPORTS.md`](BUG_REPORTS.md).
- **P2-1 Client version:** read from the login body or the headers, shown with the device.
- **P2-3 Own sessions:** `/api/auth/devices`, `DELETE /api/auth/sessions/{id}`,
  `POST /api/auth/sessions/revoke-others`. No client shows them yet.
- **P3-1 LAN discovery:** announced as `_lisek._tcp.local.` (not `_lisekmovie._tcp`).
  All clients look for it.
- **P3-2 Session refresh:** `"refresh": true` at login and `POST /api/auth/refresh`; used by
  all clients.
