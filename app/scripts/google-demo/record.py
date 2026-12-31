#!/usr/bin/env python3
# Records the video that Google asks for before it verifies the Google Photos permissions.
#
#   python3 scripts/google-demo/record.py --rehearse        everything without Google
#   python3 scripts/google-demo/record.py [--output FILE]   the real recording
#
# A separate Mountlet runs in the sandbox of `run-isolated.mjs`, on a nested screen, with a
# browser that has no history. So no account, notification or drive of this computer can be
# in the picture, and the running Mountlet is not touched. You sign in to Google yourself, in
# the nested window. The script does and films the rest, and asks in the terminal when it
# needs you. The sign-in is deleted with the sandbox. Linux with KDE only.
#
# The steps follow the scopes in docs/oauth-clients.md. Change both together.

import argparse
import concurrent.futures
import contextlib
import pathlib
import re
import signal
import subprocess
import sys
import tempfile
import time

sys.dont_write_bytecode = True
from demo_stage import HEIGHT, WIDTH, Stage, wait_for  # noqa: E402

APP = pathlib.Path(__file__).resolve().parents[2]
BINARY = APP / "src-tauri/target/demo/debug/mountlet"
ALBUM = "Mountlet demo"
CAPTION_HEIGHT = 100
SETTINGS = """[app]
auto_mount = false
integrated_file_edits = true
start_at_login = false

[ui]
window_mode = "single"
theme = "light"
zoom_steps = 4

[shortcuts]
browser_root = "Alt+Home"
"""

# Mountlet at 140 % places itself here. The file manager goes above it.
MOUNTLET = (204, 588, 1512, 492)
FILES = (204, 30, 1512, 500)
SKIP_TUTORIAL = (523, 973)
SIGN_IN = (1432, 891)
FIRST_ROW, ROW = (1100, 866), 50
EMPTY_LIST = (1500, 1000)
NEW_FOLDER = (1225, 1018)
UPLOAD = (1227, 879)
DELETE = (1231, 891)
PHOTOS = [(434 + 138 * number, 125) for number in range(3)]


def client():
    """The client ID and secret of Mountlet, as the build takes them."""
    file = APP.parent / ".dev.vars"
    values = dict(re.findall(r"^(MOUNTLET_GPHOTOS_CLIENT_\w+)=[\"']?([^\"'\n]*)", file.read_text(), re.M)) if file.exists() else {}
    client_id = values.get("MOUNTLET_GPHOTOS_CLIENT_ID", "")
    if not client_id.endswith(".apps.googleusercontent.com"):
        raise SystemExit(f"{file} has no valid MOUNTLET_GPHOTOS_CLIENT_ID.")
    return client_id, values["MOUNTLET_GPHOTOS_CLIENT_SECRET"]


def build():
    print("Building Mountlet. The first time takes a few minutes.", flush=True)
    subprocess.run(["npx", "vite", "build"], cwd=APP, check=True, stdout=subprocess.DEVNULL)
    subprocess.run(["cargo", "build", "--locked", "--quiet", "--features", "tauri/custom-protocol", "--target-dir", str(BINARY.parents[1])],
                   cwd=APP / "src-tauri", check=True)


def make_photos(folder):
    for number, color in enumerate(("steelblue", "seagreen", "goldenrod"), 1):
        subprocess.run(["convert", "-size", "1200x800", f"xc:{color}", "-gravity", "center", "-pointsize", "90", "-fill", "white",
                        "-annotate", "0", f"Mountlet demo {number}", str(folder / f"demo-{number}.jpg")], check=True)


class Recording:
    def __init__(self, stage, folder, rehearsal):
        self.stage, self.folder, self.rehearsal = stage, folder, rehearsal
        self.scenes = []
        self.browser = None

    @contextlib.contextmanager
    def scene(self, caption):
        path = self.folder / f"scene-{len(self.scenes)}.mkv"
        camera = self.stage.film(path)
        time.sleep(1)
        try:
            yield
            time.sleep(1.5)
        finally:
            camera.communicate(b"q")
        if camera.returncode or not path.stat().st_size:
            raise SystemExit("Filming failed.")
        self.scenes.append((path, caption))
        print(f"  filmed: {caption}", flush=True)

    def ask(self, text):
        if self.rehearsal:
            print(f"  (you would be asked: {text})", flush=True)
            time.sleep(1)
        else:
            input(f"\n>>> {text}\n    Then press Enter here. ")

    # The browser

    def browse(self, address):
        if self.rehearsal and "mountlet.app" not in address:
            address = f"data:text/html,<title>Rehearsal</title><h1>REHEARSAL: {address}</h1>"
        self.stage.start("browser", address)
        self.browser = self.browser or self.stage.window("Chrome|^Rehearsal|^REHEARSAL|Brave", 40)
        time.sleep(1)
        self.show_browser()

    def show_browser(self):
        self.stage.tool("windowactivate", self.browser)
        time.sleep(0.8)

    def show_app(self):
        if self.browser:
            self.stage.tool("windowminimize", self.browser)
        self.stage.tool("windowactivate", self.files)
        self.stage.tool("windowactivate", self.app)
        time.sleep(0.8)

    def show_in_google(self, address, instruction, caption):
        self.browse(address)
        self.ask(instruction)
        self.show_browser()
        with self.scene(caption):
            time.sleep(4)
        self.show_app()

    # Mountlet

    def open_row(self, number):
        self.stage.click(FIRST_ROW[0], FIRST_ROW[1] + ROW * number, repeat=2)
        time.sleep(2)

    def open_root(self):
        self.stage.click(*FIRST_ROW)
        self.stage.key("alt+Home")
        time.sleep(2)

    def upload(self, *numbers):
        self.stage.click(*PHOTOS[numbers[0]])
        for number in numbers[1:]:
            self.stage.tool("keydown", "ctrl")
            self.stage.click(*PHOTOS[number])
            self.stage.tool("keyup", "ctrl")
        self.stage.drag(PHOTOS[numbers[-1]], EMPTY_LIST)
        time.sleep(1.5)
        self.stage.click(*UPLOAD)

    def expect(self, instruction, *files, missing=()):
        """Waits until the step has worked. In a rehearsal the files prove it. With Google you judge it, and can help."""
        if not self.rehearsal:
            return self.ask(f"FILMING. Wait until {instruction}. If it does not happen, do it yourself in Mountlet.")
        cloud = self.stage.output / "cloud"
        wait_for(lambda: all((cloud / file).exists() for file in files) and not any((cloud / file).exists() for file in missing),
                 15, f"this: {instruction}")
        time.sleep(1)

    def prepare(self):
        self.stage.start("/output/mountlet")
        self.stage.start("dolphin", "--new-window", "/home/mountlet-test/Demo photos")
        self.app = self.stage.window("^Mountlet$", 40)
        self.files = self.stage.window("^Demo photos", 60)
        self.stage.place(self.files, *FILES)
        time.sleep(4)
        self.stage.tool("windowactivate", self.app)
        place = dict(line.split("=") for line in self.stage.tool("getwindowgeometry", "--shell", self.app).split())
        if tuple(int(place[key]) for key in ("X", "Y", "WIDTH", "HEIGHT")) != MOUNTLET:
            raise SystemExit(f"Mountlet has another size than expected: {place}. Update the positions in this script.")
        self.stage.click(*SKIP_TUTORIAL)
        if not self.rehearsal:
            self.browse("https://accounts.google.com/?hl=en")
            self.ask("In the window 'Mountlet demo recording', sign in to a test account without private photos and without an "
                     f"album '{ALBUM}'. Set its language to English (United States). This is not filmed.")

    def sign_in(self):
        with self.scene("The user signs in to Google from Mountlet. Every requested permission is shown."):
            self.stage.click(*SIGN_IN)
            if self.browser is None:
                self.browser = self.stage.window("Chrome|^Rehearsal|^REHEARSAL|Brave", 40)
            time.sleep(1.5)
            self.show_browser()
            self.ask("FILMING. Choose the account and continue past any warning, until the page with the permissions is open. "
                     "Show all details, but do not allow yet.")
            time.sleep(2)
        with self.scene("The address of this page contains Mountlet's OAuth client ID (client_id)."):
            self.stage.key("ctrl+l", "Home")
            time.sleep(1.5)
            for _ in range(45):
                self.stage.key("ctrl+Right")
                time.sleep(0.12)
            self.stage.key("Escape", "Escape")
        with self.scene("The user allows the access."):
            self.ask("FILMING. Tick all permissions, continue, and wait for the page that says 'Success!'.")
            if self.rehearsal:
                (self.stage.output / "allowed").touch()
        self.show_app()
        with self.scene("Mountlet now shows the folders of Google Photos."):
            time.sleep(4)
        self.ask("Check that Mountlet lists the folders album, feature, media, shared-album and upload.")

    def run(self):
        self.prepare()
        self.browse("https://mountlet.app")
        time.sleep(3)
        with self.scene("Mountlet: a desktop app to browse and manage your own cloud storage."):
            time.sleep(3)
        self.show_app()
        self.sign_in()

        with self.scene("photoslibrary.appendonly: the user creates an album."):
            self.open_row(0)
            self.stage.click(*EMPTY_LIST, button=3)
            self.stage.move(EMPTY_LIST[0] + 38, EMPTY_LIST[1] + 18)
            time.sleep(0.6)
            self.stage.click(*NEW_FOLDER)
            time.sleep(1)
            self.stage.key("ctrl+a")
            self.stage.type(ALBUM)
            time.sleep(0.8)
            self.stage.key("Return")
            self.expect(f"Mountlet lists the album '{ALBUM}'", f"album/{ALBUM}")
            time.sleep(1.5)
        self.show_in_google("https://photos.google.com/albums?hl=en", f"Make the album '{ALBUM}' visible, without other private photos.",
                            "The new album in Google Photos.")

        with self.scene("photoslibrary.appendonly: the user uploads photos to that album."):
            self.stage.key("Home")
            self.stage.key("Return")
            time.sleep(2.5)
            self.upload(0, 1)
            self.expect("Mountlet lists both photos", f"album/{ALBUM}/demo-1.jpg", f"album/{ALBUM}/demo-2.jpg")
            time.sleep(2)
        self.show_in_google("https://photos.google.com/albums?hl=en", f"Open the album '{ALBUM}', so that both photos are visible.",
                            "Both photos are in the album in Google Photos.")

        with self.scene("photoslibrary.appendonly: the user uploads a photo to the library, without an album."):
            self.open_root()
            self.stage.key("End")
            self.stage.key("Return")
            time.sleep(2.5)
            self.upload(2)
            self.expect("the upload has ended", "upload/demo-3.jpg")
            time.sleep(2)
        self.show_in_google("https://photos.google.com/?hl=en", "Make the photo 'Mountlet demo 3' visible, without other private photos.",
                            "The photo is in the library in Google Photos.")

        self.view_and_remove()

    def view_and_remove(self):
        with self.scene("photoslibrary.readonly.appcreateddata: the user views a photo that Mountlet uploaded."):
            self.open_root()
            # With keys, because the list keeps its scroll position.
            for _ in ("album", ALBUM):
                self.stage.key("Home")
                time.sleep(0.5)
                self.stage.key("Return")
                time.sleep(2.5)
            self.stage.click(*FIRST_ROW, repeat=2)
            if self.rehearsal:
                self.stage.window("demo-1.jpg", 15)
            else:
                self.ask("FILMING. Wait until the photo is open in the browser.")
            self.show_browser()
            time.sleep(3)
        self.show_app()

        with self.scene("photoslibrary.edit.appcreateddata: the user removes a photo from an album that Mountlet created."):
            self.stage.click(FIRST_ROW[0], FIRST_ROW[1] + ROW)
            self.stage.key("Delete")
            time.sleep(3)
            self.stage.click(*DELETE)
            self.expect("Mountlet lists one photo", f"album/{ALBUM}/demo-1.jpg", missing=[f"album/{ALBUM}/demo-2.jpg"])
            time.sleep(1.5)
        self.show_in_google("https://photos.google.com/albums?hl=en", f"Open the album '{ALBUM}', so that the one remaining photo is visible.",
                            "The photo is no longer in the album in Google Photos.")

        with self.scene("Files go directly between the user's device and Google. Mountlet's servers never receive them."):
            time.sleep(4)

    def finish(self, output):
        """Puts the captions in a strip below the picture, and the scenes one after the other."""
        def encode(number):
            path, caption = self.scenes[number]
            text, part = self.folder / f"caption-{number}.txt", self.folder / f"part-{number}.mp4"
            text.write_text(("REHEARSAL: " if self.rehearsal else "") + caption)
            strip = (f"pad={WIDTH}:{HEIGHT + CAPTION_HEIGHT}:0:0:color=0x17202e,"
                     f"drawtext=font='Noto Sans':textfile='{text}':expansion=none:fontcolor=white:fontsize=32:"
                     f"x=(w-text_w)/2:y={HEIGHT}+({CAPTION_HEIGHT}-text_h)/2")
            subprocess.run(["ffmpeg", "-loglevel", "error", "-y", "-i", str(path), "-vf", strip, "-r", "30", "-c:v", "libx264",
                            "-preset", "veryfast", "-crf", "18", "-pix_fmt", "yuv420p", str(part)], check=True)
            return part
        with concurrent.futures.ThreadPoolExecutor(3) as pool:
            parts = list(pool.map(encode, range(len(self.scenes))))
        listing = self.folder / "parts.txt"
        listing.write_text("".join(f"file '{part}'\n" for part in parts))
        output.parent.mkdir(parents=True, exist_ok=True)
        subprocess.run(["ffmpeg", "-loglevel", "error", "-y", "-f", "concat", "-safe", "0", "-i", str(listing), "-c", "copy",
                        "-movflags", "+faststart", str(output)], check=True)
        start = 0.0
        print("\nScenes:")
        for part, (_, caption) in zip(parts, self.scenes):
            print(f"  {int(start) // 60}:{int(start) % 60:02}  {caption}")
            start += float(subprocess.run(["ffprobe", "-v", "error", "-show_entries", "format=duration", "-of", "csv=p=0", str(part)],
                                          capture_output=True, text=True, check=True).stdout)
        print(f"\nSaved {output} ({int(start) // 60}:{int(start) % 60:02}).")


def main():
    parser = argparse.ArgumentParser(description="Records the Google Photos verification video.")
    parser.add_argument("--rehearse", action="store_true", help="use a local folder in place of Google")
    parser.add_argument("--output", type=pathlib.Path, default=pathlib.Path.home() / "Videos/mountlet-google-photos-verification.mp4")
    parser.add_argument("--browser", type=pathlib.Path, default=pathlib.Path("/opt/google/chrome"), help="folder of Google Chrome")
    parser.add_argument("--skip-build", action="store_true", help="use the program of the last run")
    options = parser.parse_args()
    # Also clean up when the terminal is closed.
    for stop in (signal.SIGTERM, signal.SIGHUP):
        signal.signal(stop, lambda *_: sys.exit("Stopped."))
    if options.output.exists():
        raise SystemExit(f"{options.output} exists. Move it, or choose another --output.")
    client_id, client_secret = ("rehearsal", "rehearsal") if options.rehearse else client()
    if not options.skip_build:
        build()
    account = (f"[Demo__Google Photos]\ntype = gphotos\nmountlet_oauth_client = mountlet\nmountlet_oauth_local = true\n"
               f"client_id = {client_id}\nclient_secret = {client_secret}\n")
    stage_options = {"rehearsal": options.rehearse, "rclone_config": account, "settings": SETTINGS}
    with tempfile.TemporaryDirectory(prefix="mountlet-demo-") as folder:
        folder = pathlib.Path(folder)
        photos = folder / "photos"
        photos.mkdir()
        make_photos(photos)
        with Stage(stage_options, BINARY, options.browser, photos) as stage:
            recording = Recording(stage, folder, options.rehearse)
            recording.run()
        recording.finish(options.output)
    if not options.rehearse:
        print("Watch it in full before you send it. The album and photos are still in the test account.")


if __name__ == "__main__":
    main()
