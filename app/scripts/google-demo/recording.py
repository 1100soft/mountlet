# What the recordings of all Google services share: filming a scene with its caption, moving
# around in Mountlet, the sign-in, and joining the scenes to a video.
#
# The positions are of Mountlet at 140 % on the screen of the stage. After a change of the
# interface, run a rehearsal: it stops at the first step that has no effect.

import concurrent.futures
import contextlib
import html
import subprocess
import time
import urllib.error
import urllib.parse
import urllib.request

from demo_stage import HEIGHT, WIDTH, wait_for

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

# The window manager puts Mountlet here, and the file manager goes above it. The frame has a
# title bar that is not part of MOUNTLET.
MOUNTLET_FRAME = (204, 280, 1512, 800)
MOUNTLET = (204, 308, 1512, 772)
FILES = (204, 30, 1512, 220)
SKIP_TUTORIAL = (523, 973)
SIGN_IN = (1432, 751)
FIRST_ROW, ROW = (1100, 586), 50
EMPTY_LIST = (1500, 950)
NEW_FOLDER = (1225, 968)
UPLOAD = (1227, 739)
DELETE = (1231, 751)
PHOTOS = [(434 + 138 * number, 125) for number in range(3)]


class Recording:
    """A subclass for each service has the scenes, and these texts:

    `provider`    the type in rclone and the name in `.dev.vars`
    `remote`      the section in the configuration of rclone
    `first_view`  the caption after the sign-in
    `afterwards`  what remains in the account after the recording
    """

    def __init__(self, stage, browser, folder, rehearsal):
        self.stage, self.browser, self.folder, self.rehearsal = stage, browser, folder, rehearsal
        self.scenes = []
        self.window = None
        if rehearsal:
            self.fill_cloud(stage.output / "cloud")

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

    # The browser

    def show_browser(self):
        # Later it can be minimized, and then this search does not find it.
        self.window = self.window or self.stage.window("Google Chrome$", 40)
        self.stage.tool("windowactivate", self.window)
        time.sleep(0.8)

    def show_app(self):
        if self.window:
            self.stage.tool("windowminimize", self.window)
        self.stage.tool("windowactivate", self.files)
        self.stage.tool("windowactivate", self.app)
        time.sleep(0.8)

    def show_in_google(self, caption, find):
        """Films the page that `find` opens. It returns whether the page shows the result yet."""
        self.show_browser()
        if self.rehearsal:
            self.open_rehearsal_page(caption)
        else:
            wait_for(find, 90, f"this in Google: {caption}")
            self.browser.settle()
        with self.scene(caption):
            time.sleep(4)
        self.show_app()

    def open_rehearsal_page(self, text):
        self.browser.open(f"data:text/html,<title>Rehearsal</title><h1>REHEARSAL: {html.escape(text)}</h1>")

    # Mountlet

    def open_row(self, number):
        self.stage.click(FIRST_ROW[0], FIRST_ROW[1] + ROW * number, repeat=2)
        time.sleep(2)

    def open_with_keys(self, *keys):
        """For a row whose place on the screen is not known."""
        self.stage.key(*keys)
        time.sleep(0.5)
        self.stage.key("Return")
        time.sleep(2.5)

    def open_root(self):
        self.stage.click(*FIRST_ROW)
        self.stage.key("alt+Home")
        time.sleep(2)

    def new_folder(self, name):
        self.stage.click(*EMPTY_LIST, button=3)
        self.stage.move(EMPTY_LIST[0] + 38, EMPTY_LIST[1] + 18)
        time.sleep(0.6)
        self.stage.click(*NEW_FOLDER)
        time.sleep(1)
        self.stage.key("ctrl+a")
        self.stage.type(name)
        time.sleep(0.8)
        self.stage.key("Return")

    def upload(self, *numbers):
        self.stage.click(*PHOTOS[numbers[0]])
        for number in numbers[1:]:
            self.stage.tool("keydown", "ctrl")
            self.stage.click(*PHOTOS[number])
            self.stage.tool("keyup", "ctrl")
        self.stage.drag(PHOTOS[numbers[-1]], EMPTY_LIST)
        time.sleep(1.5)
        self.stage.click(*UPLOAD)

    def names(self, folder):
        """What rclone lists in a folder of the cloud, independently of Mountlet."""
        listing = self.stage.rclone("lsf", f"{self.remote}:{folder}")
        return None if listing is None else sorted(name.rstrip("/") for name in listing.splitlines())

    def expect(self, what, check):
        """Waits until the step has worked in the cloud and Mountlet has had time to show it."""
        wait_for(check, 20 if self.rehearsal else 90, f"this: {what}")
        time.sleep(1 if self.rehearsal else 5)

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

    def open_sign_in(self):
        # A click is lost when Mountlet draws the panel again at that moment.
        for _ in range(3):
            self.stage.click(*SIGN_IN)
            with contextlib.suppress(SystemExit):
                return self.stage.sign_in_address(10)
        raise SystemExit("The sign-in page did not open.")

    def google_address(self, address):
        """Where rclone leads the browser. `prompt` shows the permissions also if the account has allowed them before."""
        class Stay(urllib.request.HTTPRedirectHandler):
            def redirect_request(self, *_):
                return None
        try:
            urllib.request.build_opener(urllib.request.ProxyHandler({}), Stay).open(address, timeout=20)
        except urllib.error.HTTPError as answer:
            target = answer.headers.get("Location", "")
            if target.startswith("https://accounts.google.com/"):
                return f"{target}&{urllib.parse.urlencode({'prompt': 'select_account consent', 'hl': 'en'})}"
        raise SystemExit("rclone did not lead to the sign-in of Google.")

    def sign_in(self):
        browser = self.browser
        with self.scene("The user signs in to Google from Mountlet."):
            address = self.open_sign_in()
            browser.open(address if self.rehearsal else self.google_address(address))
            self.show_browser()
        with self.scene("The address of this page contains Mountlet's OAuth client ID (client_id)."):
            time.sleep(5)
        if self.rehearsal:
            (self.stage.output / "allowed").touch()
        else:
            with self.scene("Google shows every permission that Mountlet requests, and the user allows them."):
                self.allow()
        self.show_app()
        with self.scene(self.first_view):
            time.sleep(5)

    def allow(self):
        """From the choice of the account to the answer for rclone."""
        browser = self.browser
        browser.click(selector="[data-identifier]")
        end = time.monotonic() + 120
        while not browser.address().startswith("http://127.0.0.1:"):
            if time.monotonic() > end:
                raise SystemExit("The sign-in to Google did not end.")
            browser.settle()
            # Which pages and buttons there are depends on the account and on what it has allowed before.
            for step in (("^Go to Mountlet",), ("^Advanced$",), ("", "input[type=checkbox]:not(:checked)"), ("^(Continue|Allow)$", "button")):
                if browser.find(*step):
                    time.sleep(3)
                    browser.click(*step)
                    break
            time.sleep(1)
        time.sleep(1)

    def run(self):
        self.prepare()
        self.before_sign_in()
        self.browser.open("https://mountlet.app")
        self.show_browser()
        time.sleep(1)
        with self.scene("Mountlet: a desktop app to browse and manage your own cloud storage."):
            time.sleep(3)
        self.show_app()
        self.film_start()
        self.sign_in()
        self.film_permissions()
        with self.scene("Files go directly between the user's device and Google. Mountlet's servers never receive them."):
            time.sleep(4)

    @staticmethod
    def fill_home(home):
        """Adds files to the home folder of the sandbox."""

    def before_sign_in(self):
        """Prepares the account. This is not filmed."""

    def film_start(self):
        """Films what the account has before the sign-in."""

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
