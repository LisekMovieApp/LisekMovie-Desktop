# Server change proposals (TODO for the server owner)

Changes in `LisekMovie-app` that would help native clients (desktop and Android). The
desktop client does **not** depend on any of them: it works with the current server
(`1.0.0-beta`, commit `0493d9b`) in compatibility mode "API 0". Each item says what the
client does until the change lands.

Priority: **P1** clearly useful soon · **P2** nice to have · **P3** future.

## P1-1. Public server info endpoint

`GET /api/system/info` (public, no auth, cacheable):

```json
{
  "server_id": "7f0c…-uuid",          // stable, generated once and stored in the DB
  "server_name": "Dom",                // admin-editable display name
  "product": "lisek-server",
  "version": "1.0.0-beta",
  "api_version": 1,                    // integer, bumped on breaking API changes
  "min_client_api": 1,
  "features": ["hls", "trickplay", "music", "audiobooks", "ebooks", "syncplay", "livetv"],
  "setup_required": false
}
```

Why: today a client can only identify a server by its address (`/api/health` has no
id/name). The same server reached by LAN IP and by VPN/DNS name looks like two servers;
changing the address loses the saved session. A stable `server_id` lets the client
de-duplicate and keep sessions; `api_version`/`features` replace version-string guessing.

Until then: identity = normalized base URL; version from `/api/health`; capabilities
assumed for `1.0.0-beta`. The client code has a `ServerIdentity` enum ready for a real id.

## P1-2. Fix OpenAPI declaration of `/api/search` parameters

`search::search` declares `q` and `limit` as `Path` parameters; they are query
parameters. Generated clients (openapi-typescript, Rust/Kotlin generators) produce wrong
code. Fix: `("q" = String, Query, ...)`, `("limit" = Option<u32>, Query, ...)`.

Also undeclared but used by the web app: `prefer_unwatched` on
`GET /api/libraries/{id}/random`, `sort`/`artist` on `GET /api/concerts/{library_id}`.

## P1-3. Type `/api/me/list` and `/api/media/{id}/state` in OpenAPI

Both return `serde_json::Value`, so the spec has no schema. The web app's type is
`ListEntry { id, title, item_type, season, episode, position_seconds, duration_seconds,
watched, favorite }`. A `ToSchema` struct would let native clients generate it.

## P1-4. Uniform error body

Most errors are `{"error_code","message"}`, some are a bare status with empty body.
Proposal: every 4xx/5xx from `/api/*` carries `{"error_code","message"}` (a fallback
layer can wrap empty error responses). Until then the client maps the status code alone.

Checked on the test server (2026-12-07, M2): an unknown path such as `/api/system/info`
answers `404` with an empty body and no `Content-Type`. The client treats that as "endpoint
not available" (compatibility mode), which works, but a JSON `{"error_code":"not_found"}`
would let it tell "old server" from "wrong proxy path".

## P1-5. Downscaled images (`?w=<px>`)

An optional `?w=<px>` on the image endpoints (`/api/media/{id}/poster`, `backdrop` and
`thumb`, and the collection, people, album cover and book cover images) that returns a JPEG
or WebP scaled down to that width (never up), cached on the server. Rounding `w` up to a few
fixed steps keeps that cache small. Each size needs its own `ETag`. Without `w` the original
is returned, as today.

Why: clients download the originals (backdrops up to 4K) to draw cards a few hundred pixels
wide. Measured on the desktop client (`docs/PERF.md`): the first visit to the home page
downloads 12.8 MB for about 54 images. Smaller files also cost less to decode on phones and
TVs.

Done in the server (Faza 41): `image_variants` in `features` and the widths in
`image_variants` of `/api/client/hello`; steps 342, 500, 780 and 1280; WebP when the
client accepts it. The desktop client asks for copies in `images.rs`
(`ApiClient::image_sized`); backdrops still come whole. Older servers: the originals, as
before. The server also compresses JSON for clients that send `Accept-Encoding`
(`http_compression`); reqwest here has the `gzip` and `brotli` features.

## P2-1. Accept and store `client_version` at login

`LoginRequest` ignores unknown fields, so the desktop client already sends
`client_version`, but it is dropped. Storing it in `sessions` (and showing it on the
admin "devices" view) helps support. Alternatively read `Version=` from the
`Authorization` header that the OpenAPI security scheme already documents.

## P2-2. Native-client capability preset

`ClientCapabilities.family` knows `chrome, edge, firefox, safari, tv, unknown`. A
`native` (or `mpv`) family with a full preset (all containers/codecs, HLS native, ASS
subtitles as-is) would let native clients omit the long capability list and lets admin
analytics show "Desktop app" instead of "unknown". Also allow subtitle delivery of the
original ASS/SRT file (not only WebVTT) for direct play, so mpv keeps ASS styling.

Until then: the desktop client sends the explicit capability list.

## P2-3. List and revoke own sessions

`sessions` already stores client/device/device_id. Endpoints `GET /api/auth/sessions`
and `DELETE /api/auth/sessions/{id}` would let a user sign out a lost device. The client
would show them in settings. Until then: only "log out this device".

## P2-4. Base path support (`/lisek`) in the web panel

The API works behind a prefix-stripping reverse proxy, but the SvelteKit panel builds
absolute `/api` and route URLs (no `paths.base`). Native clients store `{base}` and work;
links the client opens in a browser (e.g. "Open admin panel") break under a sub-path.
Proposal: a `LISEK_BASE_PATH` setting used for SvelteKit `paths.base` and the API router.
Known limitation in the client until then.

## P2-5. Server identity in `/api/health`

Adding `api_version` and `server_id` to the existing `/api/health` answer (keeping the
current fields) would let a client identify a server in one request. Today it takes three
(`/api/health`, `/api/system/info` → 404, `/api/status`) every time a server is added or
checked. Until then `lisek-core` makes the three requests.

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

## P3-1. LAN discovery (mDNS / DNS-SD)

Advertise `_lisekmovie._tcp.local` with TXT `server_id`, `name`, `version`, `path`.
The client has a disabled discovery stub (`lisek-core::discovery`) ready for it.

## P3-2. Session lifetime info and refresh

Return `expires_at` in `LoginResponse` so clients can warn before expiry. Optional
sliding renewal (extend `expires_at` on activity) or a refresh endpoint. The client does
**not** implement refresh now; on `401 invalid_token` it shows that server's login.

## P3-3. Typed WebSocket events in OpenAPI

Document the `ServerEvent` JSON (`ready`, `library_changed`, `scan_progress`) as schemas,
so non-web clients don't need to read server code.

## P1-6. Bug reports from the apps (`POST /api/reports`)

Done on the server in `LisekMovie-app` ab6ac22 (2026-12-19).

Full proposal: [`BUG_REPORTS.md`](BUG_REPORTS.md). A signed-in user sends a description, a
category, an optional picture and the end of the app's log; administrators read the reports
in the web admin panel. The clients show "Report a problem" in Settings only when
`bug_reports` is in `features` of `/api/client/hello`.
