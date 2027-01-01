#!/usr/bin/python3
# Stands in for rclone in a rehearsal: a folder takes the place of Google, and a local
# page takes the place of Google's sign-in.

import http.server
import json
import os
import pathlib
import re
import subprocess
import sys

CLOUD = pathlib.Path("/output/cloud")
SIGNED_IN = pathlib.Path("/tmp/signed-in")
PAGE = b"<title>Sign in - Rehearsal</title><h1>REHEARSAL - not Google</h1><p>The real sign-in appears here.</p>"

arguments = sys.argv[1:]
offline_demo = json.loads(pathlib.Path("/output/options.json").read_text()).get("offline_demo", False)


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
    SIGNED_IN.touch()


if "reconnect" in arguments or ("update" in arguments and "config" in arguments):
    sign_in()
    sys.exit(0)

if not offline_demo and any(re.match(r"[^/:]+:", part) for part in arguments) and not SIGNED_IN.exists():
    print('ERROR : couldn\'t fetch token - maybe it has expired? - refresh with "rclone config reconnect"', file=sys.stderr)
    sys.exit(1)

# The homepage sample accounts have separate storage totals as well as separate files.
if offline_demo and "about" in arguments:
    remote = next((part.split(":", 1)[0] for part in arguments if re.match(r"[^/:]+:", part)), "")
    used, total = {"Work__Google Drive": (2_400_000_000, 15_000_000_000),
                   "Personal__Dropbox": (740_000_000, 2_000_000_000)}[remote]
    print(json.dumps({"used": used, "total": total, "free": total - used}))
    sys.exit(0)

# `name:path` becomes a path of the folder. The configuration file keeps its place.
def local_path(match):
    root = CLOUD / match[1] if offline_demo else CLOUD
    return str(root / match[2].lstrip("/"))


translated = [re.sub(r"^([^/:-][^/:]*):(.*)$", local_path, part) for part in arguments]
os.execv("/usr/bin/rclone", ["rclone", *translated])
