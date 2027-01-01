#!/usr/bin/env python3
# Records the videos that Google asks for before it verifies the permissions of Mountlet.
#
#   python3 scripts/google-demo/record.py sign-in                  first: sign in to Google
#   python3 scripts/google-demo/record.py photos [--output FILE]   the real recording
#   python3 scripts/google-demo/record.py drive                    the same for Google Drive
#   python3 scripts/google-demo/record.py photos --rehearse        everything without Google
#
# A separate Mountlet runs in the sandbox of `run-isolated.mjs`, on an invisible screen. The
# browser on that screen runs outside the sandbox, with the profile in PROFILE. You sign in to
# that profile yourself. After that the script does everything, also allowing the access. The
# running Mountlet, its drives and your usual browser are not touched. Linux with KDE only.
#
# The sandbox is deleted at the end. PROFILE stays for the next recording, with the sign-in to
# Google. Delete it after the last one.

import argparse
import pathlib
import re
import signal
import subprocess
import sys
import tempfile
import time

sys.dont_write_bytecode = True
from browser import Browser, arguments  # noqa: E402
from demo_stage import Stage  # noqa: E402
from drive import Drive  # noqa: E402
from photos import Photos  # noqa: E402
from recording import MOUNTLET_FRAME, SETTINGS  # noqa: E402

APP = pathlib.Path(__file__).resolve().parents[2]
PROFILE = pathlib.Path.home() / ".cache/mountlet-demo-browser"
BINARY = APP / "src-tauri/target/demo/debug/mountlet"
SERVICES = {"photos": Photos, "drive": Drive}


def client(provider):
    """The client ID and secret of Mountlet, as the build takes them."""
    file = APP.parent / ".dev.vars"
    name = f"MOUNTLET_{provider.upper()}_CLIENT"
    values = dict(re.findall(rf"^({name}_\w+)=[\"']?([^\"'\n]*)", file.read_text(), re.M)) if file.exists() else {}
    client_id, client_secret = values.get(f"{name}_ID", ""), values.get(f"{name}_SECRET", "")
    if not client_id.endswith(".apps.googleusercontent.com") or not client_secret:
        raise SystemExit(f"{file} has no valid {name}_ID and {name}_SECRET.")
    return client_id, client_secret


def build():
    print("Building Mountlet. The first time takes a few minutes.", flush=True)
    subprocess.run(["npx", "vite", "build"], cwd=APP, check=True, stdout=subprocess.DEVNULL)
    subprocess.run(["cargo", "build", "--locked", "--quiet", "--features", "tauri/custom-protocol", "--target-dir", str(BINARY.parents[1])],
                   cwd=APP / "src-tauri", check=True)


def make_photos(folder):
    folder.mkdir(parents=True)
    for number, color in enumerate(("steelblue", "seagreen", "goldenrod"), 1):
        subprocess.run(["convert", "-size", "1200x800", f"xc:{color}", "-gravity", "center", "-pointsize", "90", "-fill", "white",
                        "-annotate", "0", f"Mountlet demo {number}",
                        # Google Photos ignores a photo that it already has.
                        "-pointsize", "40", "-annotate", "+0+120", time.strftime("%Y-%m-%d %H:%M"), str(folder / f"demo-{number}.jpg")], check=True)


def stage_options(service, rehearsal):
    client_id, client_secret = ("rehearsal", "rehearsal") if rehearsal else client(service.provider)
    remote = (f"[{service.remote}]\ntype = {service.provider}\nmountlet_oauth_client = mountlet\nmountlet_oauth_local = true\n"
              f"client_id = {client_id}\nclient_secret = {client_secret}\n")
    return {"rehearsal": rehearsal, "rclone_config": remote, "settings": SETTINGS, "mountlet": MOUNTLET_FRAME}


def sign_in(browser):
    PROFILE.mkdir(mode=0o700, parents=True, exist_ok=True)
    print("Sign in to an account that shows nothing private, in English. For a passkey, first add the extension of your\n"
          "password manager from https://chromewebstore.google.com. Then close the window.", flush=True)
    subprocess.run([*arguments(browser, PROFILE), "https://accounts.google.com/?hl=en"], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)


def main():
    parser = argparse.ArgumentParser(description="Records a verification video for Google.")
    parser.add_argument("service", choices=["sign-in", *SERVICES])
    parser.add_argument("--rehearse", action="store_true", help="use a local folder in place of Google")
    parser.add_argument("--output", type=pathlib.Path, help="default: ~/Videos/mountlet-google-SERVICE-verification.mp4")
    parser.add_argument("--browser", type=pathlib.Path, default=pathlib.Path("/usr/bin/google-chrome"), help="Google Chrome")
    parser.add_argument("--skip-build", action="store_true", help="use the program of the last run")
    options = parser.parse_args()
    # Also clean up when the terminal is closed.
    for stop in (signal.SIGTERM, signal.SIGHUP):
        signal.signal(stop, lambda *_: sys.exit("Stopped."))
    if options.service == "sign-in":
        return sign_in(options.browser)
    output = options.output or pathlib.Path.home() / f"Videos/mountlet-google-{options.service}-verification.mp4"
    if output.exists():
        raise SystemExit(f"{output} exists. Move it, or choose another --output.")
    service = SERVICES[options.service]
    stage_setup = stage_options(service, options.rehearse)
    if not options.skip_build:
        build()
    with tempfile.TemporaryDirectory(prefix="mountlet-demo-") as folder:
        folder = pathlib.Path(folder)
        make_photos(folder / "home/Demo photos")
        service.fill_home(folder / "home")
        profile = folder / "browser" if options.rehearse else PROFILE
        profile.mkdir(mode=0o700, parents=True, exist_ok=True)
        with Stage(stage_setup, BINARY, folder / "home") as stage:
            browser = Browser(stage, options.browser, profile)
            try:
                if not options.rehearse:
                    browser.open("https://accounts.google.com/?hl=en")
                    if not browser.address().startswith("https://myaccount.google.com/"):
                        raise SystemExit("The browser is not signed in to Google. Run this first: record.py sign-in")
                recording = service(stage, browser, folder, options.rehearse)
                recording.run()
            finally:
                browser.close()
        recording.finish(output)
    if not options.rehearse:
        print(f"Watch it in full before you send it. {service.afterwards}")
        print(f"After the last recording, delete the browser profile with the sign-in: rm -r {PROFILE}")


if __name__ == "__main__":
    main()
