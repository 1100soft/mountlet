#!/usr/bin/python3
# Stands in for rclone in a rehearsal: a folder takes the place of Google Photos, and a local
# page takes the place of Google's sign-in.

import http.server
import os
import pathlib
import re
import subprocess
import sys

CLOUD = pathlib.Path("/output/cloud")
SIGNED_IN = pathlib.Path("/tmp/signed-in")
PAGE = b"<title>Rehearsal</title><h1>REHEARSAL - not Google</h1><p>The real sign-in appears here.</p>"

arguments = sys.argv[1:]


def sign_in():
    class Page(http.server.BaseHTTPRequestHandler):
        def do_GET(self):
            self.send_response(200)
            self.end_headers()
            self.wfile.write(PAGE)

        def log_message(self, *_):
            pass

    server = http.server.ThreadingHTTPServer(("127.0.0.1", 53682), Page)
    server.daemon_threads = True
    address = "http://127.0.0.1:53682/auth?state=rehearsal"
    print(f"NOTICE: If your browser doesn't open automatically go to the following link: {address}", file=sys.stderr, flush=True)
    print("NOTICE: Waiting for code...", file=sys.stderr, flush=True)
    subprocess.Popen(["xdg-open", address], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    server.timeout = 0.2
    # `record.py` ends the wait, as the person would by allowing access.
    while not pathlib.Path("/output/allowed").exists():
        server.handle_request()
    for name in ("album", "feature", "media", "shared-album", "upload"):
        (CLOUD / name).mkdir(parents=True, exist_ok=True)
    SIGNED_IN.touch()


if "reconnect" in arguments or ("update" in arguments and "config" in arguments):
    sign_in()
    sys.exit(0)

if any(re.match(r"[^/:]+:", part) for part in arguments) and not SIGNED_IN.exists():
    print('ERROR : couldn\'t fetch token - maybe it has expired? - refresh with "rclone config reconnect"', file=sys.stderr)
    sys.exit(1)

# `name:path` becomes a path of the folder. The configuration file keeps its place.
translated = [re.sub(r"^[^/:-][^/:]*:(.*)$", lambda match: str(CLOUD / match[1].lstrip("/")), part) for part in arguments]
os.execv("/usr/bin/rclone", ["rclone", *translated])
