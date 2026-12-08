#!/usr/bin/env python3
"""A tiny stand-in for a LisekMovie server, for GUI tests without a real one.

Serves just enough of the API (docs/SERVER_API.md) to sign in, browse one
film and one series with two episodes, and play a local video file through a
playback session (ticket URL with HTTP Range, progress reports, next episode).

    python3 tools/mock_server.py --video clip.mkv [--port 8099] [--images DIR]

Sign in with any user name and the password `test`. Every request is logged,
progress reports included, so a test can check what the client sent.
Standard library only. Not a server implementation: no persistence, no auth
beyond a fixed token, and only the fields the client reads.
"""

import argparse
import json
import os
import re
import sys
import uuid
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

TOKEN = "mock-token"
TICKET = "mock-ticket"
USER = {
    "id": "11111111-1111-1111-1111-111111111111",
    "username": "test",
    "email": None,
    "is_admin": False,
    "disabled": False,
    "must_change_password": False,
    "ui_language": "pl",
    "created_at": "2026-01-01T00:00:00Z",
}


def card(id_, title, item_type, **extra):
    base = {
        "id": id_,
        "title": title,
        "item_type": item_type,
        "year": 2026,
        "overview": f"{title}: testowy opis.",
        "poster_url": "/img/poster.jpg",
        "backdrop_url": "/img/backdrop.jpg",
        "logo_url": "",
    }
    base.update(extra)
    return base


FILM = card("film-1", "Lisek testowy", "movie")
SERIES = card("series-1", "Serial testowy", "series")
EPISODES = [
    card(f"ep-{n}", "Serial testowy", "episode", season=1, episode=n) for n in (1, 2)
]
ITEMS = {i["id"]: i for i in [FILM, SERIES, *EPISODES]}
SESSIONS = {}
RESUME = {}


class Handler(BaseHTTPRequestHandler):
    server_version = "lisek-mock/1"
    video = None
    images = None

    def log_message(self, fmt, *args):
        sys.stderr.write("mock: " + (fmt % args) + "\n")

    # -- helpers ----------------------------------------------------------
    def send_json(self, value, status=200):
        body = json.dumps(value).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def error(self, status, code):
        self.send_json({"error": code, "message": code}, status)

    def body(self):
        length = int(self.headers.get("Content-Length") or 0)
        raw = self.rfile.read(length) if length else b""
        return json.loads(raw) if raw else {}

    def authed(self):
        if TOKEN in (self.headers.get("Authorization") or ""):
            return True
        self.error(401, "unauthorized")
        return False

    # -- routes -----------------------------------------------------------
    def do_GET(self):
        path, _, query = self.path.partition("?")
        if path == "/api/health":
            return self.send_json({"status": "ok", "service": "lisek-server", "version": "mock"})
        if path == "/api/status":
            return self.send_json({"setup_required": False, "database_connected": True})
        if path == "/api/system/info":
            return self.send_json({"server_id": "mock-server", "server_name": "Mock", "product": "lisekmovie", "api_version": 1})
        if path.startswith("/img/"):
            return self.file(os.path.join(self.images, os.path.basename(path)), "image/jpeg")
        m = re.fullmatch(r"/api/playback/([^/]+)/stream", path)
        if m:
            if f"ticket={TICKET}" not in query or m.group(1) not in SESSIONS:
                return self.error(401, "invalid_ticket")
            return self.file(self.video, "video/x-matroska")
        if not self.authed():
            return
        if path == "/api/auth/me":
            return self.send_json({**USER, "avatar_url": None, "server_language": "pl"})
        if path == "/api/home":
            return self.send_json({"hero": FILM, "top10": [FILM, SERIES], "recently_added": [FILM, SERIES], "recommended": [], "popular": []})
        if path == "/api/me/list":
            return self.send_json([
                {"id": k, "title": ITEMS[k]["title"], "item_type": ITEMS[k]["item_type"], "position_seconds": v, "duration_seconds": 60.0, "watched": False, "favorite": False}
                for k, v in RESUME.items() if v > 0
            ])
        if path == "/api/libraries":
            return self.send_json([{"id": "lib-1", "name": "Filmy", "library_type": "movies"}])
        m = re.fullmatch(r"/api/media/([^/]+)(/[a-z-]+)?", path)
        if m and m.group(1) in ITEMS:
            item, sub = ITEMS[m.group(1)], m.group(2)
            if sub is None:
                return self.send_json(item)
            if sub == "/details":
                return self.send_json({"genres": ["Test"], "runtime_minutes": 1, "directors": [], "writers": [], "studios": []})
            if sub == "/people":
                return self.send_json({"items": []})
            if sub == "/collection":
                return self.send_json(None)
            if sub == "/season-cards":
                cards = [{"season": 1, "name": "Sezon 1", "episode_count": 2, "unwatched_count": 2}] if item is SERIES else []
                return self.send_json({"items": cards})
            if sub == "/next":
                if item["id"] == "ep-1":
                    return self.send_json({"id": "ep-2", "title": "Serial testowy", "season": 1, "episode": 2, "poster_url": "/img/poster.jpg", "backdrop_url": "/img/backdrop.jpg"})
                return self.error(404, "no_next")
        m = re.fullmatch(r"/api/media/series-1/seasons/1/episodes", path)
        if m:
            return self.send_json({"season": 1, "name": "Sezon 1", "poster_url": "/img/poster.jpg", "episodes": [
                {"id": e["id"], "episode": e["episode"], "title": f"Odcinek {e['episode']}", "thumb_url": "/img/backdrop.jpg", "runtime_minutes": 1, "position_seconds": RESUME.get(e["id"], 0)}
                for e in EPISODES
            ]})
        return self.error(404, "not_found")

    def do_POST(self):
        path = self.path.partition("?")[0]
        if path == "/api/auth/login":
            body = self.body()
            if body.get("password") != "test":
                return self.error(401, "invalid_credentials")
            return self.send_json({"token": TOKEN, "user": USER})
        if not self.authed():
            return
        if path == "/api/auth/logout":
            return self.send_json({})
        m = re.fullmatch(r"/api/media/([^/]+)/playback", path)
        if m and m.group(1) in ITEMS:
            body = self.body()
            sys.stderr.write("mock: start " + json.dumps(body) + "\n")
            sid = str(uuid.uuid4())
            SESSIONS[sid] = m.group(1)
            start = body.get("start_position_seconds")
            position = RESUME.get(m.group(1), 0.0) if start is None else start
            return self.send_json({
                "session_id": sid, "item_id": m.group(1), "title": ITEMS[m.group(1)]["title"],
                "stream_url": f"/api/playback/{sid}/stream?ticket={TICKET}",
                "position_seconds": position, "time_offset_seconds": 0, "duration_seconds": 60.0,
                "mode": "direct_play", "hls": False, "reasons": [],
                "delivered": {"video_codec": "h264", "width": 1280, "height": 720, "video_copied": True, "tone_mapped": False, "audio_copied": True},
                "audio_tracks": [{"index": 1, "is_default": True, "language": "pol", "title": "Lektor"}, {"index": 2, "is_default": False, "language": "eng"}],
                "subtitle_tracks": [{"id": "s3", "kind": "text", "forced": False, "is_default": False, "external": False, "language": "pol"}],
            })
        if path == "/api/telemetry/playback-progress":
            body = self.body()
            sys.stderr.write("mock: progress " + json.dumps(body) + "\n")
            item = SESSIONS.get(body.get("session_id"))
            if item is None:
                return self.error(404, "unknown_session")
            if body.get("event") == "ended":
                RESUME[item] = 0.0
            else:
                RESUME[item] = body.get("position_seconds", 0.0)
            if body.get("event") in ("ended", "stop"):
                SESSIONS.pop(body["session_id"], None)
            return self.send_json({"resume_position_seconds": RESUME[item], "watched": body.get("event") == "ended", "next_report_seconds": 10})
        return self.error(404, "not_found")

    def do_DELETE(self):
        if not self.authed():
            return
        m = re.fullmatch(r"/api/playback/([^/]+)", self.path)
        if m and SESSIONS.pop(m.group(1), None):
            self.send_response(204)
            self.end_headers()
            return
        return self.error(404, "unknown_session")

    def file(self, path, content_type):
        try:
            size = os.path.getsize(path)
        except OSError:
            return self.error(404, "not_found")
        start, end = 0, size - 1
        ranged = re.fullmatch(r"bytes=(\d*)-(\d*)", self.headers.get("Range") or "")
        if ranged:
            if ranged.group(1):
                start = int(ranged.group(1))
                if ranged.group(2):
                    end = min(int(ranged.group(2)), size - 1)
            elif ranged.group(2):
                start = max(size - int(ranged.group(2)), 0)
            if start >= size:
                self.send_response(416)
                self.send_header("Content-Range", f"bytes */{size}")
                self.end_headers()
                return
        self.send_response(206 if ranged else 200)
        self.send_header("Content-Type", content_type)
        self.send_header("Accept-Ranges", "bytes")
        self.send_header("Content-Length", str(end - start + 1))
        if ranged:
            self.send_header("Content-Range", f"bytes {start}-{end}/{size}")
        self.end_headers()
        with open(path, "rb") as f:
            f.seek(start)
            left = end - start + 1
            try:
                while left > 0:
                    chunk = f.read(min(left, 1 << 16))
                    if not chunk:
                        break
                    self.wfile.write(chunk)
                    left -= len(chunk)
            except (BrokenPipeError, ConnectionResetError):
                pass


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("--video", required=True)
    parser.add_argument("--images", default=None, help="directory with poster.jpg and backdrop.jpg")
    parser.add_argument("--port", type=int, default=8099)
    args = parser.parse_args()
    Handler.video = os.path.abspath(args.video)
    Handler.images = os.path.abspath(args.images or os.path.dirname(Handler.video))
    server = ThreadingHTTPServer(("127.0.0.1", args.port), Handler)
    sys.stderr.write(f"mock: listening on http://127.0.0.1:{args.port}\n")
    server.serve_forever()


if __name__ == "__main__":
    main()
