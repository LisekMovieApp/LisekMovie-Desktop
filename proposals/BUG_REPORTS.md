# Proposal: in-app bug reports sent to the server

Status: **proposal for the server** (`LisekMovie-app`). The desktop, Android and iOS clients
already have the "Report a problem" screen. They show it only when the server lists the
`bug_reports` feature in `GET /api/client/hello`, so nothing changes for users until the
server has it.

## Why

Family and friends who use the apps have no GitHub account. Today a problem reaches the
server owner as a chat message without the app version, the system or a log. With this, a
person writes what went wrong in the app, can add a picture, and the app adds the version,
the system and the end of its own log. The administrator reads the reports in the web
admin panel.

## 1. Feature flag

Add `"bug_reports"` to `FEATURES` in `lisek-server/src/clients.rs`. Optionally add the
limits to the hello answer, so clients do not hard-code them:

```json
"bug_reports": { "max_description": 5000, "max_log_bytes": 262144, "max_screenshot_bytes": 5242880 }
```

Clients use the values in this document when the object is missing.

## 2. `POST /api/reports` (signed-in user)

Any signed-in user (`AuthUser`). Body: `multipart/form-data` with these parts:

| Part         | Type                                   | Required | Notes |
|--------------|----------------------------------------|----------|-------|
| `report`     | `application/json`                     | yes      | see below |
| `screenshot` | `image/png`, `image/jpeg`, `image/webp`| no       | at most 5 MB; check the file signature, not only the header |

The `report` part:

```json
{
  "description": "Film stops after 10 minutes, then a black screen.",
  "category": "playback",
  "app_version": "0.4.3",
  "platform": "windows",
  "os_version": "Windows 11 26100",
  "device": "Desktop-PC",
  "language": "pl",
  "screen": "player",
  "media_id": "6a1c…-uuid",
  "log": "2026-12-17T19:00:01Z WARN lisekmovie::watch: stall 3.2 s\n…"
}
```

- `description`: required, 1–5000 characters after trimming.
- `category`: optional, one of `playback`, `ui`, `account`, `downloads`, `other`. Unknown
  values are stored as `other`.
- `app_version`, `platform`, `os_version`, `device`, `language`, `screen`: optional, each
  at most 200 characters. The server should also store what `identify()` reads from the
  `X-Lisek-*` headers and the `User-Agent` header, because those headers are already sent
  with every request.
- `media_id`: optional, the film or episode the problem is about.
- `log`: optional text, at most 256 KB. The server keeps the **end** if it is longer.

Answers:

- `201 Created` `{"id": "uuid", "created_at": "2026-12-17T19:01:02Z"}`
- `400` `{"error_code": "description_required" | "description_too_long" | "bad_report"}`
- `413` `{"error_code": "payload_too_large"}` (whole body over 6 MB)
- `415` `{"error_code": "unsupported_image"}`
- `429` `{"error_code": "rate_limited"}` with `Retry-After`

Limits: 5 reports per user per hour and 20 per day (like `allow_client_report` in
`logging.rs`). The body limit for this route is 6 MB (axum `DefaultBodyLimit`).

## 3. Storage

Table `bug_reports` (new migration, for example `0046_bug_reports.sql`):

```sql
CREATE TABLE bug_reports (
  id               uuid PRIMARY KEY,
  user_id          uuid REFERENCES users(id) ON DELETE SET NULL,
  created_at       timestamptz NOT NULL DEFAULT now(),
  status           text NOT NULL DEFAULT 'new',   -- new | seen | resolved
  category         text NOT NULL DEFAULT 'other',
  description      text NOT NULL,
  app              text,            -- from identify(): desktop / android / ios / web
  app_version      text,
  platform         text,
  os_version       text,
  device           text,
  language         text,
  screen           text,
  media_id         uuid,
  server_version   text NOT NULL,   -- env!("CARGO_PKG_VERSION") at the time
  log              text,
  screenshot_type  text,            -- NULL when there is no picture
  admin_note       text
);
CREATE INDEX bug_reports_created ON bug_reports (created_at DESC);
```

Pictures go to `<config>/reports/<id>.<ext>`, not into the database. Deleting a report
deletes its picture.

Retention: delete `resolved` reports after 90 days, and any report after 365 days (the same
daily job as `logging::run_retention`).

## 4. Admin API and web panel

All `AdminUser`:

- `GET /api/admin/reports?status=new&limit=50&before=<created_at>`: the list, newest first,
  without `log`: `id, created_at, status, category, username, app, app_version, platform,
  description (first 200 characters), has_screenshot`.
- `GET /api/admin/reports/{id}`: everything, with `log`.
- `GET /api/admin/reports/{id}/screenshot`: the picture with its content type.
- `PATCH /api/admin/reports/{id}` `{"status": "resolved", "admin_note": "…"}`.
- `DELETE /api/admin/reports/{id}`.
- Optional: `GET /api/admin/reports/count?status=new` for a badge in the admin menu.

Web panel: a new admin page "Zgłoszenia" ("Reports"): a table (date, user, app + version,
category, first line, picture icon), filter by status, a details page with the whole
description, the picture, the log in a monospace box with a "Copy" button, and buttons
"Mark as resolved" and "Delete". A notification to administrators (the existing
`notifications_socket`) when a new report arrives would be nice to have.

The web app itself could offer "Report a problem" in the user menu with the same endpoint,
with `platform = "web"` and the browser's console errors as the log.

## 5. Privacy and safety

- Clients remove tokens, passwords and `Authorization` values from the log before sending
  (`Bearer …`, `token=…`, `password…`, `api_key=…`). The server should run the same
  clean-up again before storing, because older or third-party clients may not do it.
- The clients say on the screen that the log and the device details are sent to the
  server administrator, and the person can switch the log off.
- Only administrators read reports. A user does not see other users' reports.
- The description and the log are shown in the web panel as text, never as HTML.
- The picture is served with `Content-Type` from the stored type and
  `Content-Disposition: inline`, `X-Content-Type-Options: nosniff`.

## 6. Later (not needed now)

- `GET /api/reports/mine`: a user sees their own reports and the status.
- Automatic crash reports, with the user's consent in Settings, using the same endpoint
  with `category = "crash"`.

## 7. What the clients do (already on `main`)

- Settings has a "Report a problem" card when `bug_reports` is in `features`.
- A text box, a category, a switch "Attach the app log" (on by default) and, where the
  system allows it, "Attach a picture" (a file the person picks).
- The log is the app's last few hundred lines, kept in memory and cleaned as above.
- On `201` the app thanks the person; on `429` it says to try later; on other errors it
  shows the server's message and keeps the text, so nothing is lost.
- The test server `tools/mock_server.py` in the desktop repository answers
  `POST /api/reports` and lists the feature.
