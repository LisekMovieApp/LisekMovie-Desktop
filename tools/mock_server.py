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
import time
import urllib.parse
import uuid
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

TOKEN = "mock-token"
# Avatar picture (bytes) and the account language; changed by the client.
PROFILE = {"avatar": None, "avatar_v": 0, "ui_language": "pl"}
# Bug reports received (POST /api/reports); MOCK_NO_REPORTS=1 hides the feature.
REPORTS = []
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


def playlist_counts():
    for p in PLAYLISTS:
        p["track_count"] = len(p["tracks"])
        p["duration_seconds"] = float(sum(TRACK_BY_ID[t].get("duration_seconds") or 0 for t in p["tracks"]))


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

# ---- books (M7) ---------------------------------------------------------------
AB_FILES = [
    {"id": "abf-1", "position": 0, "offset_seconds": 0.0, "duration_seconds": 40.0, "codec": "pcm_s16le", "name": "01 Wstęp.wav", "native": True},
    {"id": "abf-2", "position": 1, "offset_seconds": 40.0, "duration_seconds": 40.0, "codec": "pcm_s16le", "name": "02 Las.wav", "native": False},
]
AUDIOBOOK = {"id": "ab-1", "library_id": "lib-audio", "title": "Opowieści z lisiej nory", "author": "Anna Testowa",
             "narrator": "Jan Lektor", "series": "Lisie historie", "series_index": 1.0, "year": 2025, "genre": "Baśń",
             "description": "Krótki audiobook testowy: dwa pliki, trzy rozdziały.", "duration_seconds": 80.0,
             "file_count": 2, "has_cover": True, "custom_cover": False, "chapters_locked": False, "finished": False,
             "position_seconds": None, "speed": None, "created_at": "2026-12-01T10:00:00Z", "locked_fields": []}
AB_CHAPTERS = [{"title": "Wstęp", "start_seconds": 0.0}, {"title": "Nocna wędrówka", "start_seconds": 25.0},
               {"title": "Powrót do nory", "start_seconds": 55.0}]
AB_BOOKMARKS = []
EBOOKS = {
    "eb-1": {"id": "eb-1", "library_id": "lib-books", "title": "Lisek i gwiazdy", "author": "Anna Testowa", "year": 2024,
             "description": "E-book testowy w EPUB: trzy rozdziały, spis treści i obrazek.", "formats": ["epub", "pdf"]},
    "eb-2": {"id": "eb-2", "library_id": "lib-books", "title": "Notatki z lasu", "author": "Jan Lektor", "year": 2023,
             "description": "Zwykły plik tekstowy.", "formats": ["txt"]},
    "eb-3": {"id": "eb-3", "library_id": "lib-books", "title": "Lisek: komiks", "author": "Anna Testowa", "year": 2026,
             "description": "Komiks CBZ: strony jako obrazki.", "formats": ["cbz"]},
}
for _b in EBOOKS.values():
    _b.update({"right_to_left": False, "has_cover": True, "custom_cover": False, "finished": False, "fraction": None,
               "created_at": "2026-12-01T10:00:00Z", "locked_fields": [], "series": None, "default_file_id": None})
EB_FILES = {
    "eb-1": [{"id": "ebf-1", "format": "epub", "file_size": 0, "page_count": None, "name": "Lisek i gwiazdy.epub", "reader": "epub", "convertible": False},
             {"id": "ebf-1p", "format": "pdf", "file_size": 0, "page_count": 3, "name": "Lisek i gwiazdy.pdf", "reader": "pdf", "convertible": False}],
    "eb-2": [{"id": "ebf-2", "format": "txt", "file_size": 0, "page_count": None, "name": "Notatki z lasu.txt", "reader": "text", "convertible": False}],
    "eb-3": [{"id": "ebf-3", "format": "cbz", "file_size": 0, "page_count": 4, "name": "Lisek.cbz", "reader": "comic", "convertible": False}],
}
EB_PROGRESS = {}
CHAPTER_TEXT = [
    ("Rozdział 1. Noc nad polaną", ["Lisek obudził się, kiedy księżyc stał już wysoko nad lasem. W norze było ciepło, ale coś ciągnęło go na zewnątrz: zapach mokrej trawy i cichy szum drzew.",
     "Wyszedł ostrożnie, stawiając łapy tak, żeby nie nadepnąć na suche gałązki. Las nocą wyglądał zupełnie inaczej niż w dzień. Cienie były dłuższe, a każdy dźwięk wydawał się bliższy.",
     "Na polanie zatrzymał się i spojrzał w niebo. Gwiazd było tyle, że nie dało się ich policzyć. Jedna z nich mrugała, jakby chciała coś powiedzieć."]),
    ("Rozdział 2. Sowa", ["— Nie śpisz? — zapytała sowa z gałęzi starego dębu.", "Lisek pokręcił głową. — Chcę wiedzieć, dokąd prowadzi ta gwiazda.",
     "Sowa zamyśliła się na długą chwilę. — Gwiazdy niczego nie prowadzą — powiedziała wreszcie. — Ale ten, kto na nie patrzy, zawsze znajdzie drogę do domu."] * 4),
    ("Rozdział 3. Powrót", ["Nad ranem lisek wrócił do nory. Był zmęczony, ale szczęśliwy. Wiedział już, że las nocą nie jest straszny, tylko inny.",
     "Zasypiając, pomyślał o sowie i o gwieździe. Postanowił, że następnej nocy znów wyjdzie na polanę."] * 6),
]


def make_epub(cover):
    import io
    import zipfile
    out = io.BytesIO()
    with zipfile.ZipFile(out, "w") as z:
        z.writestr("mimetype", "application/epub+zip", compress_type=zipfile.ZIP_STORED)
        z.writestr("META-INF/container.xml", '<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>')
        items = "".join(f'<item id="c{i}" href="text/c{i}.xhtml" media-type="application/xhtml+xml"/>' for i in range(len(CHAPTER_TEXT)))
        spine = "".join(f'<itemref idref="c{i}"/>' for i in range(len(CHAPTER_TEXT)))
        z.writestr("OEBPS/content.opf", f'<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>Lisek i gwiazdy</dc:title></metadata><manifest><item id="nav" href="nav.xhtml" media-type="application/xhtml+xml" properties="nav"/><item id="img" href="img/cover.jpg" media-type="image/jpeg"/>{items}</manifest><spine>{spine}</spine></package>')
        nav = "".join(f'<li><a href="text/c{i}.xhtml">{t}</a></li>' for i, (t, _) in enumerate(CHAPTER_TEXT))
        z.writestr("OEBPS/nav.xhtml", f'<html xmlns="http://www.w3.org/1999/xhtml" xmlns:epub="http://www.idpf.org/2007/ops"><body><nav epub:type="toc"><ol>{nav}</ol></nav></body></html>')
        for i, (title, paras) in enumerate(CHAPTER_TEXT):
            body = "".join(f"<p>{p}</p>" for p in paras)
            img = '<p><img src="../img/cover.jpg" alt="Lisek"/></p>' if i == 0 else ""
            z.writestr(f"OEBPS/text/c{i}.xhtml", f'<?xml version="1.0" encoding="utf-8"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>{title}</title><style>p{{}}</style></head><body><h1>{title}</h1>{img}{body}</body></html>')
        if cover:
            z.writestr("OEBPS/img/cover.jpg", cover)
    return out.getvalue()


TEXT_BOOK = "NOTATKI Z LASU\n\n" + "\n\n".join(
    f"Dzień {d}. Rano mgła leżała nisko nad łąką. Widziałem ślady saren przy strumieniu i słyszałem dzięcioła. " * 3 for d in range(1, 30))


def flags(item_id):
    return FLAGS.setdefault(item_id, {"watched": False, "favorite": False})


REUPLOADED_AT = "2026-12-21T09:00:00Z"


def marked(name):
    """The item ids listed in an environment variable."""
    return [i for i in os.environ.get(name, "").split(",") if i]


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
        if path == "/api/client/hello":
            features = ["password_login", "file_status"]
            if os.environ.get("MOCK_NO_REPORTS") != "1":
                features.append("bug_reports")
            return self.send_json({"product": "lisek-server", "server_id": "mock-server", "server_name": "Mock",
                                   "version": "mock", "api_version": 1, "features": features,
                                   "image_variants": [], "client": {"status": "ok"}})
        if path == "/api/mock/reports":
            return self.send_json(REPORTS)
        if path == "/api/system/info":
            return self.send_json({"server_id": "mock-server", "server_name": "Mock", "product": "lisekmovie", "api_version": 1})
        if path.startswith("/img/"):
            return self.image(os.path.basename(path))
        m = re.fullmatch(r"/api/playback/([^/]+)/stream", path)
        if m:
            if f"ticket={TICKET}" not in query or m.group(1) not in SESSIONS:
                return self.error(401, "invalid_ticket")
            return self.file(self.video, "video/x-matroska")
        m = re.fullmatch(r"/api/media/([^/]+)/download", path)
        if m:
            if f"ticket={TICKET}" not in query:
                return self.error(401, "invalid_ticket")
            sys.stderr.write(f"mock: download {m.group(1)} range={self.headers.get('Range')}\n")
            # MOCK_DOWNLOAD_DELAY (seconds per 64 KiB) slows it down to try pausing.
            delay = float(os.environ.get("MOCK_DOWNLOAD_DELAY", "0"))
            return self.file(self.video, "video/x-matroska", delay)
        if not self.authed():
            return
        if path == "/api/auth/me":
            return self.send_json(self.me())
        m = re.fullmatch(r"/api/users/([^/]+)/avatar", path)
        if m:
            if PROFILE["avatar"] is None:
                return self.error(404, "not_found")
            return self.bytes_body(PROFILE["avatar"], "image/jpeg")
        m = re.fullmatch(r"/api/media/([^/]+)/trickplay(?:/(\d+))?", path)
        if m and m.group(1) in ITEMS:
            sheet = os.path.join(self.images, "trickplay.jpg")
            if not os.path.exists(sheet):
                return self.error(404, "trickplay_not_ready")
            if m.group(2) is not None:
                return self.file(sheet, "image/jpeg")
            # tools: ffmpeg -i clip -vf fps=1/2,scale=160:90,tile=5x5 -frames:v 1 trickplay.jpg
            return self.send_json({"interval_seconds": 2, "width": 160, "height": 90, "columns": 5, "rows": 5,
                                   "count": 25, "sheets": [f"/api/media/{m.group(1)}/trickplay/0"]})
        if path == "/api/home":
            # MOCK_ROW_ITEMS=N fills "recently added" with N cards (rows wider than the window).
            recent = [FILM, SERIES] * max(1, int(os.environ.get("MOCK_ROW_ITEMS", "2")) // 2)
            return self.send_json({"hero": FILM, "top10": [FILM, SERIES], "recently_added": recent, "recommended": [], "popular": []})
        if path == "/api/media/file-flags":
            # MOCK_MISSING=id,id marks items as missing, MOCK_REUPLOADED=id,id as replaced.
            return self.send_json({"missing": marked("MOCK_MISSING"),
                                   "reuploaded": [{"id": k, "series_item_id": None, "reuploaded_at": REUPLOADED_AT, "missing": False}
                                                  for k in marked("MOCK_REUPLOADED")]})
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
                                   {"id": "lib-music", "name": "Muzyka", "library_type": "music"},
                                   {"id": "lib-audio", "name": "Audiobooki", "library_type": "audiobooks"},
                                   {"id": "lib-books", "name": "Książki", "library_type": "ebooks"}])
        if self.books_get(path, query):
            return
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
            if sub == "/file-status":
                new = item["id"] in marked("MOCK_REUPLOADED")
                facts = lambda height, size, codec: {"height": height, "size": size, "video_codec": codec, "duration": 60.0}
                return self.send_json({"state": "missing" if item["id"] in marked("MOCK_MISSING") else None,
                                       "reuploaded_at": REUPLOADED_AT if new else None,
                                       "reupload_change": {"before": facts(720, 734000000, "h264"), "after": facts(1080, 4310000000, "hevc")} if new else None})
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

    def me(self):
        avatar = f"/api/users/{USER['id']}/avatar?v={PROFILE['avatar_v']}" if PROFILE["avatar"] else None
        return {**USER, "ui_language": PROFILE["ui_language"], "avatar_url": avatar, "server_language": "pl"}

    def raw_body(self):
        length = int(self.headers.get("Content-Length") or 0)
        return self.rfile.read(length) if length else b""

    def bug_report(self):
        """POST /api/reports: multipart with a JSON `report` and an optional `screenshot`."""
        if os.environ.get("MOCK_NO_REPORTS") == "1":
            return self.error(404, "not_found")
        ctype = self.headers.get("Content-Type") or ""
        m = re.search(r"boundary=([^;]+)", ctype)
        if not ctype.startswith("multipart/form-data") or not m:
            return self.error(400, "bad_report")
        data = self.raw_body()
        if len(data) > 6 * 1024 * 1024:
            return self.error(413, "payload_too_large")
        parts = {}
        for chunk in data.split(b"--" + m.group(1).strip('"').encode())[1:]:
            if chunk.startswith(b"--"):
                break
            head, _, body = chunk.lstrip(b"\r\n").partition(b"\r\n\r\n")
            name = re.search(rb'name="([^"]+)"', head)
            ptype = re.search(rb"Content-Type: *([^\r\n]+)", head, re.I)
            if name:
                parts[name.group(1).decode()] = (ptype.group(1).decode() if ptype else "", body[:-2] if body.endswith(b"\r\n") else body)
        try:
            report = json.loads(parts["report"][1])
        except (KeyError, ValueError):
            return self.error(400, "bad_report")
        description = (report.get("description") or "").strip()
        if not description:
            return self.error(400, "description_required")
        if len(description) > 5000:
            return self.error(400, "description_too_long")
        if len([r for r in REPORTS if time.time() - r["_t"] < 3600]) >= 5:
            return self.error(429, "rate_limited")
        shot = parts.get("screenshot")
        if shot and shot[0] not in ("image/png", "image/jpeg", "image/webp"):
            return self.error(415, "unsupported_image")
        rid = str(uuid.uuid4())
        entry = {"id": rid, "_t": time.time(), **report, "log_bytes": len(report.get("log") or ""), "log_tail": (report.get("log") or "")[-400:],
                 "screenshot": {"type": shot[0], "bytes": len(shot[1])} if shot else None,
                 "headers": {k: v for k, v in self.headers.items() if k.lower().startswith("x-lisek")}}
        entry.pop("log", None)
        REPORTS.append(entry)
        sys.stderr.write(f"mock: bug report {json.dumps(entry, ensure_ascii=False)}\n")
        log = report.get("log") or ""
        for secret in (TOKEN, "Bearer " + TOKEN):
            if secret in log:
                sys.stderr.write("mock: WARNING report log contains the session token\n")
        self.send_response(201)
        body = json.dumps({"id": rid, "created_at": time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime())}).encode()
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_POST(self):
        path = self.path.partition("?")[0]
        if path == "/api/auth/login":
            body = self.body()
            if body.get("password") != "test":
                return self.error(401, "invalid_credentials")
            return self.send_json({"token": TOKEN, "user": USER})
        if not self.authed():
            return
        m = re.fullmatch(r"/api/media/([^/]+)/download-ticket", path)
        if m:
            item = m.group(1)
            sys.stderr.write(f"mock: download ticket {item}\n")
            return self.send_json({"url": f"/api/media/{item}/download?ticket={TICKET}",
                                   "file_name": f"{item}.mkv", "size_bytes": os.path.getsize(self.video),
                                   "expires_in": 3600})
        if path == "/api/reports":
            return self.bug_report()
        if path == "/api/users/me/avatar":
            data = self.raw_body()
            sys.stderr.write(f"mock: avatar upload {len(data)} bytes {self.headers.get('Content-Type')}\n")
            PROFILE["avatar"], PROFILE["avatar_v"] = data, PROFILE["avatar_v"] + 1
            return self.send_json({"avatar_url": self.me()["avatar_url"]})
        if path == "/api/music/playlists":
            body = self.body()
            pid = "pl-" + uuid.uuid4().hex[:6]
            PLAYLISTS.append({"id": pid, "name": body.get("name", ""), "track_count": 0, "duration_seconds": None,
                              "updated_at": "2026-12-12T10:00:00Z", "tracks": list(body.get("track_ids") or [])})
            playlist_counts()
            sys.stderr.write("mock: playlist created " + json.dumps(body) + "\n")
            return self.send_json({"id": pid}, 201)
        m = re.fullmatch(r"/api/music/playlists/([^/]+)/tracks", path)
        if m:
            p = next((p for p in PLAYLISTS if p["id"] == m.group(1)), None)
            if p is None:
                return self.error(404, "not_found")
            body = self.body()
            p["tracks"] += [t for t in body.get("track_ids", []) if t in TRACK_BY_ID]
            playlist_counts()
            sys.stderr.write(f"mock: playlist {p['id']} add " + json.dumps(body) + "\n")
            return self.no_content()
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
        if path == "/api/audiobooks/books/ab-1/bookmarks":
            body = self.body()
            mark = {"id": str(uuid.uuid4()), "position_seconds": body.get("position_seconds", 0.0),
                    "note": body.get("note"), "created_at": "2026-12-08T10:00:00Z"}
            AB_BOOKMARKS.append(mark)
            sys.stderr.write("mock: bookmark " + json.dumps(mark) + "\n")
            return self.send_json(mark, 201)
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
        if path == "/api/audiobooks/books/ab-1/progress":
            body = self.body()
            sys.stderr.write("mock: audiobook progress " + json.dumps(body) + "\n")
            AUDIOBOOK["position_seconds"] = body.get("position_seconds")
            if body.get("speed") is not None:
                AUDIOBOOK["speed"] = body["speed"]
            if body.get("finished") is not None:
                AUDIOBOOK["finished"] = body["finished"]
            return self.no_content()
        m = re.fullmatch(r"/api/ebooks/books/(eb-\d)/progress", path)
        if m and m.group(1) in EBOOKS:
            body = self.body()
            sys.stderr.write("mock: ebook progress " + m.group(1) + " " + json.dumps(body) + "\n")
            EB_PROGRESS[m.group(1)] = {"file_id": body.get("file_id"), "locator": body.get("locator", ""),
                                       "fraction": body.get("fraction", 0.0), "finished": bool(body.get("finished")),
                                       "updated_at": "2026-12-08T10:00:00Z"}
            return self.no_content()
        if path == "/api/users/me/language":
            body = self.body()
            sys.stderr.write("mock: language " + json.dumps(body) + "\n")
            if body.get("ui_language") not in ("pl", "en"):
                return self.error(400, "invalid_language")
            PROFILE["ui_language"] = body["ui_language"]
            return self.send_json(self.me())
        m = re.fullmatch(r"/api/music/playlists/([^/]+)", path)
        if m:
            p = next((p for p in PLAYLISTS if p["id"] == m.group(1)), None)
            if p is None:
                return self.error(404, "not_found")
            body = self.body()
            if body.get("name") is not None:
                p["name"] = body["name"]
            if body.get("track_ids") is not None:
                p["tracks"] = [t for t in body["track_ids"] if t in TRACK_BY_ID]
            playlist_counts()
            sys.stderr.write(f"mock: playlist {p['id']} update " + json.dumps(body) + "\n")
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
            params = {k: urllib.parse.unquote_plus(v) for k, v in (p.split("=", 1) for p in query.split("&") if "=" in p)}
            q = params.get("q", "").lower()
            genre = params.get("genre")
            # Every album is "Ambient"; other genres are empty.
            match = lambda text: q in text.lower() and genre in (None, "Ambient")
            kind = m.group(1)
            if kind == "albums":
                self.send_json([a for a in ALBUMS if match(a["title"] + a["artist"])])
            elif kind == "artists":
                self.send_json([a for a in [ARTIST] if match(a["name"])])
            elif kind == "tracks":
                self.send_json([t for t in TRACKS if match(t["title"] + t["artist"])])
            else:
                self.send_json([{"name": "Ambient", "album_count": 2, "track_count": 4},
                                {"name": "Jazz", "album_count": 0, "track_count": 0}])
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

    def books_get(self, path, query):
        """Audiobook and e-book routes; returns True when it answered."""
        params = dict(p.split("=", 1) for p in query.split("&") if "=" in p)
        if path == "/api/audiobooks/lib-audio/books":
            q = params.get("q", "").lower()
            self.send_json([AUDIOBOOK] if q in AUDIOBOOK["title"].lower() else [])
            return True
        if path == "/api/audiobooks/continue":
            pos = AUDIOBOOK["position_seconds"]
            self.send_json([AUDIOBOOK] if pos and not AUDIOBOOK["finished"] else [])
            return True
        if path == "/api/audiobooks/books/ab-1":
            self.send_json({"book": AUDIOBOOK, "files": AB_FILES, "chapters": AB_CHAPTERS, "bookmarks": AB_BOOKMARKS})
            return True
        if path == "/api/audiobooks/books/ab-1/cover":
            self.image("ab-1.jpg", "al-1.jpg")
            return True
        m = re.fullmatch(r"/api/audiobooks/files/(abf-[12])/stream", path)
        if m:
            index = 1 if m.group(1) == "abf-1" else 2
            data = WAVS.setdefault(m.group(1), tone(330 if index == 1 else 262, seconds=40))
            start = float(params.get("start", "0") or 0)
            sys.stderr.write(f"mock: audiobook stream {m.group(1)} start={start}\n")
            if start > 0:
                skip = int(start * 22050) * 2
                frames = data[44 + skip:]
                import struct
                data = data[:4] + struct.pack("<I", 36 + len(frames)) + data[8:40] + struct.pack("<I", len(frames)) + frames
            self.bytes_body(data, "audio/wav")
            return True
        if path == "/api/ebooks/lib-books/books":
            q = params.get("q", "").lower()
            self.send_json([self.ebook_row(b) for b in EBOOKS.values() if q in b["title"].lower()])
            return True
        if path == "/api/ebooks/continue":
            self.send_json([self.ebook_row(EBOOKS[k]) for k, p in EB_PROGRESS.items() if 0 < p["fraction"] < 1])
            return True
        m = re.fullmatch(r"/api/ebooks/books/(eb-\d)(/cover)?", path)
        if m and m.group(1) in EBOOKS:
            if m.group(2):
                self.image(f"{m.group(1)}.jpg", "poster.jpg")
            else:
                self.send_json({"book": self.ebook_row(EBOOKS[m.group(1)]), "files": EB_FILES[m.group(1)],
                                "annotations": [], "progress": EB_PROGRESS.get(m.group(1))})
            return True
        m = re.fullmatch(r"/api/ebooks/files/(ebf-[0-9p]+)/(content|download|pages|page/\d+)", path)
        if m:
            fid, what = m.group(1), m.group(2)
            if fid == "ebf-1" and what in ("content", "download"):
                cover = open(os.path.join(self.images, "poster.jpg"), "rb").read() if os.path.exists(os.path.join(self.images, "eb-1.jpg")) else b""
                self.bytes_body(make_epub(cover), "application/epub+zip")
            elif fid == "ebf-1p":
                self.bytes_body(b"%PDF-1.4\n% mock\n", "application/pdf")
            elif fid == "ebf-2" and what in ("content", "download"):
                self.bytes_body(TEXT_BOOK.encode(), "text/plain; charset=utf-8")
            elif fid == "ebf-3" and what == "pages":
                self.send_json({"pages": len(self.comic_pages()), "right_to_left": False})
            elif fid == "ebf-3" and what.startswith("page/"):
                pages = self.comic_pages()
                n = int(what.split("/")[1])
                if n >= len(pages):
                    self.error(404, "not_found")
                else:
                    self.file(pages[n], "image/jpeg")
            else:
                self.error(404, "not_found")
            return True
        return False

    def comic_pages(self):
        names = sorted(n for n in os.listdir(self.images) if n.endswith(".jpg") and ("backdrop" in n or n.startswith("chapter")))
        return [os.path.join(self.images, n) for n in names][:6]

    def ebook_row(self, book):
        p = EB_PROGRESS.get(book["id"])
        return {**book, "fraction": p["fraction"] if p else None, "finished": bool(p and p.get("finished"))}

    def bytes_body(self, data, content_type):
        """Answers with `data`, honouring a single Range."""
        size = len(data)
        start, end = 0, size - 1
        ranged = re.fullmatch(r"bytes=(\d*)-(\d*)", self.headers.get("Range") or "")
        if ranged and ranged.group(1):
            start = min(int(ranged.group(1)), size)
            if ranged.group(2):
                end = min(int(ranged.group(2)), size - 1)
        self.send_response(206 if ranged else 200)
        self.send_header("Content-Type", content_type)
        self.send_header("Accept-Ranges", "bytes")
        self.send_header("Content-Length", str(max(end - start + 1, 0)))
        if ranged:
            self.send_header("Content-Range", f"bytes {start}-{end}/{size}")
        self.end_headers()
        try:
            self.wfile.write(data[start:end + 1])
        except (BrokenPipeError, ConnectionResetError):
            pass

    def do_DELETE(self):
        if not self.authed():
            return
        if self.path == "/api/users/me/avatar":
            PROFILE["avatar"] = None
            sys.stderr.write("mock: avatar removed\n")
            return self.send_json({"avatar_url": None})
        m = re.fullmatch(r"/api/music/playlists/([^/]+)", self.path)
        if m:
            before = len(PLAYLISTS)
            PLAYLISTS[:] = [p for p in PLAYLISTS if p["id"] != m.group(1)]
            sys.stderr.write(f"mock: playlist deleted {m.group(1)}\n")
            return self.no_content() if len(PLAYLISTS) < before else self.error(404, "not_found")
        m = re.fullmatch(r"/api/audiobooks/bookmarks/([^/]+)", self.path)
        if m:
            before = len(AB_BOOKMARKS)
            AB_BOOKMARKS[:] = [b for b in AB_BOOKMARKS if b["id"] != m.group(1)]
            sys.stderr.write(f"mock: bookmark deleted {m.group(1)}\n")
            return self.no_content() if len(AB_BOOKMARKS) < before else self.error(404, "not_found")
        m = re.fullmatch(r"/api/playback/([^/]+)", self.path)
        if m and SESSIONS.pop(m.group(1), None):
            self.send_response(204)
            self.end_headers()
            return
        return self.error(404, "unknown_session")

    def file(self, path, content_type, delay=0.0):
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
                    if delay:
                        time.sleep(delay)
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
