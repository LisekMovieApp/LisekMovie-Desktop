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
import urllib.parse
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
        "poster_url": f"/img/{id_}-poster.jpg",
        "backdrop_url": f"/img/{id_}-backdrop.jpg",
        "logo_url": "",
    }
    base.update(extra)
    return base


FILM = card("film-1", "Lisek: nocna wyprawa", "movie", overview="Młody lis wyrusza nocą przez las, żeby odnaleźć drogę do domu.")
SERIES = card("series-1", "Leśne opowieści", "series", overview="Krótkie historie mieszkańców starego lasu.")
EPISODES = [
    card(f"ep-{n}", "Leśne opowieści", "episode", season=1, episode=n) for n in (1, 2)
]
ITEMS = {i["id"]: i for i in [FILM, SERIES, *EPISODES]}
SESSIONS = {}
RESUME = {}
FLAGS = {"film-1": {"watched": False, "favorite": True}}  # item id -> flags
PERSON = {
    "id": "p-1", "name": "Anna Testowa", "tmdb_url": "https://www.themoviedb.org/",
    "biography": "Aktorka testowa. Gra we wszystkim, co pokazuje mock.",
    "birth_date": "1990-04-01", "birth_place": "Kraków", "age": 36,
    "filmography": [{"item": FILM, "roles": ["Actor"], "character": "Lisica"},
                    {"item": SERIES, "roles": ["Actor"], "character": "Narratorka"}],
}
CHAPTERS = [{"index": i, "start_seconds": i * 15.0, "title": t, "image_url": f"/img/chapter-{i}.jpg"}
            for i, t in enumerate(["Początek", "Las", "Pościg", "Finał"])]

# -- music ------------------------------------------------------------------
ARTIST = {"id": "ar-1", "name": "Lisie Echo", "album_count": 2, "track_count": 4, "cover_album_id": "al-1"}
ALBUMS = [
    {"id": "al-1", "library_id": "lib-music", "title": "Nocny las", "artist": "Lisie Echo", "artist_id": "ar-1",
     "year": 2025, "genre": "Ambient", "track_count": 2, "duration_seconds": 12.0, "has_cover": True},
    {"id": "al-2", "library_id": "lib-music", "title": "Świt", "artist": "Lisie Echo", "artist_id": "ar-1",
     "year": 2026, "genre": "Ambient", "track_count": 2, "duration_seconds": 12.0, "has_cover": True},
]
TRACKS = []
for n, (album, title, native) in enumerate([
        (ALBUMS[0], "Szum drzew", True), (ALBUMS[0], "Sowa", False),
        (ALBUMS[1], "Rosa", True), (ALBUMS[1], "Pierwsze światło", True)]):
    TRACKS.append({"id": f"tr-{n + 1}", "library_id": "lib-music", "title": title, "artist": "Lisie Echo",
                   "artist_id": "ar-1", "album": album["title"], "album_id": album["id"], "album_artist": "Lisie Echo",
                   "track_number": n % 2 + 1, "disc_number": 1, "year": album["year"], "duration_seconds": 6.0,
                   "codec": "pcm", "has_cover": True, "has_lyrics": n == 0, "liked": n == 2, "native": native})
TRACK_BY_ID = {t["id"]: t for t in TRACKS}
PLAYLISTS = [{"id": "pl-1", "name": "Do pracy", "track_count": 3, "duration_seconds": 18.0,
              "updated_at": "2026-12-01T10:00:00Z", "tracks": ["tr-1", "tr-3", "tr-4"]}]
LYRICS = "[00:00.00]Szumi las nad rzeką\n[00:02.00]lisek idzie spać\n[00:04.00]gwiazdy nad polaną"


def tone(freq, seconds=6, rate=22050):
    """A short sine WAV, so the music player has something to play."""
    import math
    import struct
    frames = b"".join(struct.pack("<h", int(8000 * math.sin(2 * math.pi * freq * i / rate)))
                      for i in range(int(seconds * rate)))
    header = b"RIFF" + struct.pack("<I", 36 + len(frames)) + b"WAVEfmt " + struct.pack(
        "<IHHIIHH", 16, 1, 1, rate, rate * 2, 2, 16) + b"data" + struct.pack("<I", len(frames))
    return header + frames


WAVS = {}


def flags(item_id):
    return FLAGS.setdefault(item_id, {"watched": False, "favorite": False})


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
            return self.image(os.path.basename(path))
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
            ids = [k for k, v in RESUME.items() if v > 0] + [k for k, f in FLAGS.items() if f["favorite"] and RESUME.get(k, 0) <= 0]
            return self.send_json([
                {"id": k, "title": ITEMS[k]["title"], "item_type": ITEMS[k]["item_type"], "position_seconds": RESUME.get(k, 0),
                 "duration_seconds": 60.0, "watched": flags(k)["watched"], "favorite": flags(k)["favorite"]}
                for k in ids
            ])
        if path == "/api/search":
            q = urllib.parse.parse_qs(query).get("q", [""])[0].lower()
            hit = lambda i: q in i["title"].lower()
            return self.send_json({"query": q, "movies": [i for i in [FILM] if hit(i)], "series": [i for i in [SERIES] if hit(i)],
                                   "episodes": [], "collections": [],
                                   "people": [{"person_id": "p-1", "name": "Anna Testowa", "role": "actor", "character": "Lisica", "image_url": "/img/p-1.jpg"}]
                                   if q in "anna testowa lisica" else [],
                                   "artists": [], "albums": [], "tracks": [], "audiobooks": [], "ebooks": []})
        if path == "/api/libraries":
            return self.send_json([{"id": "lib-1", "name": "Filmy", "library_type": "movies"},
                                   {"id": "lib-music", "name": "Muzyka", "library_type": "music"}])
        if path == "/api/people/p-1":
            return self.send_json(PERSON)
        if path == "/api/people/p-1/image":
            return self.image("p-1.jpg")
        if self.music_get(path, query):
            return
        m = re.fullmatch(r"/api/media/([^/]+)(/[a-z-]+)?", path)
        if m and m.group(1) in ITEMS:
            item, sub = ITEMS[m.group(1)], m.group(2)
            if sub is None:
                return self.send_json(item)
            if sub == "/details":
                return self.send_json({"genres": ["Test"], "runtime_minutes": 1, "directors": [{"name": "Anna Testowa", "person_id": "p-1"}], "writers": [], "studios": [],
                                       "chapters": CHAPTERS if item is FILM else [], "chapters_generated": False})
            if sub == "/people":
                return self.send_json({"items": [{"person_id": "p-1", "name": "Anna Testowa", "role": "actor", "character": "Lisica"}]})
            if sub == "/state":
                return self.send_json(flags(item["id"]))
            if sub in ("/poster", "/backdrop", "/thumb"):
                kind = sub[1:].replace("thumb", "backdrop")
                return self.image(f"{item['id']}-{kind}.jpg", f"{kind}.jpg")
            if sub == "/collection":
                return self.send_json(None)
            if sub == "/season-cards":
                cards = [{"season": 1, "name": "Sezon 1", "episode_count": 2, "unwatched_count": 2}] if item is SERIES else []
                return self.send_json({"items": cards})
            if sub == "/next":
                if item["id"] == "ep-1":
                    return self.send_json({"id": "ep-2", "title": "Leśne opowieści", "season": 1, "episode": 2, "poster_url": "/img/poster.jpg", "backdrop_url": "/img/backdrop.jpg"})
                return self.error(404, "no_next")
        m = re.fullmatch(r"/api/media/series-1/seasons/1/episodes", path)
        if m:
            return self.send_json({"season": 1, "name": "Sezon 1", "poster_url": "/img/poster.jpg", "episodes": [
                {"id": e["id"], "episode": e["episode"], "title": f"Odcinek {e['episode']}", "thumb_url": f"/img/{e['id']}-backdrop.jpg", "runtime_minutes": 1, "position_seconds": RESUME.get(e["id"], 0)}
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
        if path == "/api/activity/heartbeat":
            sys.stderr.write("mock: music " + json.dumps(self.body()) + "\n")
            return self.no_content()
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

    def do_PUT(self):
        path = self.path.partition("?")[0]
        if not self.authed():
            return
        m = re.fullmatch(r"/api/media/([^/]+)/state", path)
        if m and m.group(1) in ITEMS:
            body = self.body()
            sys.stderr.write("mock: state " + m.group(1) + " " + json.dumps(body) + "\n")
            current = flags(m.group(1))
            for key in ("watched", "favorite"):
                if body.get(key) is not None:
                    current[key] = body[key]
            return self.no_content()
        m = re.fullmatch(r"/api/media/series-1/seasons/(\d+)/state", path)
        if m:
            body = self.body()
            sys.stderr.write("mock: season state " + json.dumps(body) + "\n")
            for e in EPISODES:
                flags(e["id"])["watched"] = bool(body.get("watched"))
            return self.no_content()
        m = re.fullmatch(r"/api/music/tracks/([^/]+)/like", path)
        if m and m.group(1) in TRACK_BY_ID:
            TRACK_BY_ID[m.group(1)]["liked"] = bool(self.body().get("liked"))
            return self.no_content()
        return self.error(404, "not_found")

    def image(self, name, fallback="poster.jpg"):
        """An image from --images; `<id>-poster.jpg` and friends fall back to the shared one."""
        path = os.path.join(self.images, name)
        if not os.path.exists(path):
            path = os.path.join(self.images, fallback)
        return self.file(path, "image/jpeg")

    def no_content(self):
        self.send_response(204)
        self.end_headers()

    def music_get(self, path, query):
        """Music routes; returns True when it answered."""
        m = re.fullmatch(r"/api/music/lib-music/(albums|artists|tracks|genres)", path)
        if m:
            q = dict(p.split("=", 1) for p in query.split("&") if "=" in p).get("q", "").lower()
            match = lambda text: q in text.lower()
            kind = m.group(1)
            if kind == "albums":
                self.send_json([a for a in ALBUMS if match(a["title"] + a["artist"])])
            elif kind == "artists":
                self.send_json([a for a in [ARTIST] if match(a["name"])])
            elif kind == "tracks":
                self.send_json([t for t in TRACKS if match(t["title"] + t["artist"])])
            else:
                self.send_json([{"name": "Ambient", "album_count": 2, "track_count": 4}])
            return True
        m = re.fullmatch(r"/api/music/albums/([^/]+)(/cover)?", path)
        if m:
            album = next((a for a in ALBUMS if a["id"] == m.group(1)), None)
            if album is None:
                self.error(404, "not_found")
            elif m.group(2):
                self.image(f"{album['id']}.jpg")
            else:
                self.send_json({"album": album, "tracks": [t for t in TRACKS if t["album_id"] == album["id"]]})
            return True
        if path == "/api/music/artists/ar-1":
            self.send_json({**ARTIST, "library_id": "lib-music", "albums": ALBUMS, "appears_on": [], "top_tracks": TRACKS[:3]})
            return True
        if path == "/api/music/liked":
            self.send_json([t for t in TRACKS if t["liked"]])
            return True
        if path == "/api/music/playlists":
            self.send_json([{k: v for k, v in p.items() if k != "tracks"} for p in PLAYLISTS])
            return True
        m = re.fullmatch(r"/api/music/playlists/([^/]+)", path)
        if m:
            p = next((p for p in PLAYLISTS if p["id"] == m.group(1)), None)
            if p is None:
                self.error(404, "not_found")
            else:
                self.send_json({"id": p["id"], "name": p["name"], "tracks": [TRACK_BY_ID[t] for t in p["tracks"]]})
            return True
        m = re.fullmatch(r"/api/music/tracks/([^/]+)/(stream|lyrics)", path)
        if m and m.group(1) in TRACK_BY_ID:
            track = TRACK_BY_ID[m.group(1)]
            if m.group(2) == "lyrics":
                if track["has_lyrics"]:
                    self.send_json({"kind": "lrc", "text": LYRICS})
                else:
                    self.error(404, "no_lyrics")
                return True
            sys.stderr.write(f"mock: music stream {track['id']} ?{query}\n")
            index = int(track["id"].split("-")[1])
            data = WAVS.setdefault(track["id"], tone(220 * (1 + index / 4)))
            self.send_response(200)
            self.send_header("Content-Type", "audio/wav")
            self.send_header("Content-Length", str(len(data)))
            self.end_headers()
            try:
                self.wfile.write(data)
            except (BrokenPipeError, ConnectionResetError):
                pass
            return True
        return False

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
