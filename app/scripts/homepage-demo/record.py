#!/usr/bin/env python3
# Records a silent homepage demonstration of the real app with disposable sample remotes.

import argparse
import concurrent.futures
import contextlib
import os
import pathlib
import signal
import subprocess
import sys
import tempfile
import time
import zipfile

sys.dont_write_bytecode = True
HERE = pathlib.Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "google-demo"))
from demo_stage import Stage, wait_for  # noqa: E402
from recording import Recording, SETTINGS  # noqa: E402

APP = HERE.parents[1]
BINARY = APP / "src-tauri/target/demo/debug/mountlet"
FRAME = (180, 180, 756, 620)
BROWSER_FRAME = (982, 275, 756, 600)
SETTINGS = SETTINGS.replace('window_mode = "single"', 'window_mode = "multiple"').replace('theme = "light"', 'theme = "dark"')
OVERVIEW = (960, 530, 1.13)
EDITOR_DETAIL = (1280, 500, 1.38)
BROWSER_REGION = "756x520+982+275"
ACCOUNT_ROW = 425
FILE_ROW = 552
ROW_HEIGHT = 50
COPY, CUT, PASTE, OFFLINE = (1017, 451), (1072, 451), (1126, 451), (1234, 451)
WORK, PERSONAL, DROPBOX, ONEDRIVE, ICLOUD = (
    "Work__Google Drive", "Personal__Google Drive", "Dropbox__Dropbox", "OneDrive__OneDrive", "iCloud__iCloud Drive"
)
REMOTES = {
    WORK: ("drive", (2_400_000_000, 15_000_000_000), {
        "Projects/Project plan.txt": "Project plan\n\n1. Design\n2. Review\n3. Launch\n",
        "Projects/Roadmap.txt": "Design, implementation, release\n",
        "Brand mark.png": "Mountlet brand artwork",
        "Budget.csv": "Item,Amount\nDesign,1500\nTravel,400\n",
        "Launch brief.pdf": "Launch brief\nFinalize the product artwork.\nReview the release checklist.\nPrepare the announcement.",
    }),
    PERSONAL: ("drive", (6_800_000_000, 15_000_000_000), {
        "Photos/Weekend getaway.jpg": "Weekend getaway",
        "Packing list.txt": "Camera\nCharger\nPassport\n",
        "Trip itinerary.pdf": "Weekend itinerary\nFriday: arrival\nSaturday: explore the city\nSunday: return home",
        "Travel budget.csv": "Item,Cost\nTransport,120\nHotel,260\n",
    }),
    DROPBOX: ("dropbox", (740_000_000, 2_000_000_000), {
        "Client assets/Deliverables.txt": "Brand artwork and launch materials",
        "Meeting notes.txt": "Launch meeting\n\n- Review design\n- Confirm budget\n- Prepare announcement\n",
        "Reference.jpg": "Design reference",
    }),
    ONEDRIVE: ("onedrive", (3_200_000_000, 5_000_000_000), {
        "Reports/Annual summary.txt": "Annual summary\n",
        "Launch budget.csv": "Item,Amount\nAdvertising,900\nProduction,1200\n",
        "Quarterly review.pdf": "Quarterly review\nProject delivery: on track\nBudget: approved\nNext milestone: launch",
    }),
    ICLOUD: ("iclouddrive", (1_600_000_000, 5_000_000_000), {
        "Documents/Ideas.md": "# Ideas\n- New projects\n- Weekend plans\n",
        "Archive.zip": "Archived notes\n",
        "Notes.md": "# Notes\n- Review travel plans\n",
        "Travel checklist.txt": "Tickets\nBooking confirmation\nCamera\n",
    }),
}


def config():
    extras = {"onedrive": "drive_id = sample\ndrive_type = personal\n",
              "iclouddrive": "apple_id = demo@example.invalid\npassword = sample\n"}
    return "\n".join(f'[{name}]\ntype = {provider}\ntoken = {{"access_token":"sample"}}\n{extras.get(provider, "")}'
                     for name, (provider, _, _) in REMOTES.items())


def write_fixture(path, text):
    """Create actual files of the types visible in the browser."""
    path.parent.mkdir(parents=True, exist_ok=True)
    if path.suffix == ".pdf":
        from reportlab.pdfgen import canvas
        page = canvas.Canvas(str(path), pagesize=(595, 842))
        title, *lines = text.splitlines()
        page.setFont("Helvetica-Bold", 26)
        page.drawString(52, 750, title)
        page.setFont("Helvetica", 14)
        for number, line in enumerate(lines):
            page.drawString(52, 700 - 24 * number, line)
        page.save()
    elif path.suffix in (".png", ".jpg"):
        icon = APP.parent / "web/assets/mountlet-icon.png"
        subprocess.run(["convert", str(icon), "-resize", "280x280", "-background", "#172033", "-gravity", "center",
                        "-extent", "720x440", "-alpha", "remove", str(path)], check=True)
    elif path.suffix == ".zip":
        with zipfile.ZipFile(path, "w", zipfile.ZIP_DEFLATED) as archive:
            archive.writestr("Notes.txt", text)
    else:
        path.write_text(text)


def build():
    subprocess.run(["npx", "vite", "build"], cwd=APP, check=True)
    subprocess.run(["cargo", "build", "--locked", "--quiet", "--features", "tauri/custom-protocol",
                    "--target-dir", str(BINARY.parents[1])], cwd=APP / "src-tauri", check=True)


class Homepage(Recording):
    def prepare(self):
        self.cloud = self.stage.output / "cloud"
        for name, (_, _, files) in REMOTES.items():
            for relative, text in files.items():
                write_fixture(self.cloud / name / relative, text)
        self.stage.start("xsetroot", "-solid", "#141922")
        self.stage.start("/output/mountlet")
        self.stage.window("^Mountlet$", 50)
        self.stage.window("Mountlet Files$", 50)
        self.see("Projects", "Budget.csv", region=BROWSER_REGION)
        self.stage.click(500, 693)  # Dismiss first-run tutorial.
        self.camera = OVERVIEW
        self.camera_tracks = []

    def see(self, *words, region):
        """Check the visible UI before continuing to the next action."""
        picture = self.folder / "check.png"

        def visible():
            self.stage.picture(picture)
            subprocess.run(["convert", str(picture), "-crop", region, "+repage", "-colorspace", "gray",
                            "-negate", "-threshold", "65%", "-resize", "150%", str(picture)], check=True)
            result = subprocess.run(["tesseract", str(picture), "stdout", "--psm", "11"],
                                    capture_output=True, text=True, check=True,
                                    env={**os.environ, "OMP_THREAD_LIMIT": "1"}).stdout.casefold()
            return all(word.casefold() in result for word in words)

        wait_for(visible, 20, ", ".join(words))

    @contextlib.contextmanager
    def shot(self, name):
        track = [(0.0, self.camera)]
        self.camera_tracks.append(track)
        with self.scene(name, lead=0.7, tail=0.8):
            self.shot_start = time.monotonic() - 0.7
            yield

    def focus(self, target, seconds=1.15):
        """Record a smooth camera move before the corresponding UI action."""
        now = time.monotonic() - self.shot_start
        track = self.camera_tracks[-1]
        track.append((now, self.camera))
        track.append((now + seconds, target))
        self.camera = target
        time.sleep(seconds)

    def switch(self, remote, *visible, leave=True):
        index = list(REMOTES).index(remote)
        y = ACCOUNT_ROW + 56 * index
        self.stage.click(420, y)
        self.see(*visible, region=BROWSER_REGION)
        if leave:
            self.stage.move(955, y)

    def action(self, position):
        self.stage.move(*position)
        time.sleep(0.65)
        self.stage.tool("click", 1)
        time.sleep(0.4)

    def select_file(self, row, repeat=1):
        self.stage.click(1150, FILE_ROW + ROW_HEIGHT * row, repeat=repeat)

    def run(self):
        self.prepare()
        with self.shot("Browse five cloud accounts"):
            self.stage.move(950, 850)
            time.sleep(1.0)
            self.switch(PERSONAL, "Packing list", "Travel budget", leave=False)
            self.switch(DROPBOX, "Meeting notes", "Reference.jpg", leave=False)
            self.switch(ONEDRIVE, "Launch budget", "Quarterly review", leave=False)
            self.switch(ICLOUD, "Archive.zip", "Travel checklist", leave=False)
            self.switch(WORK, "Brand mark", "Budget.csv")
        with self.shot("Copy a file from Google Drive to Dropbox"):
            self.select_file(1)
            self.action(COPY)
            self.switch(DROPBOX, "Meeting notes", "Reference.jpg")
            self.action(PASTE)
            source = self.cloud / WORK / "Brand mark.png"
            destination = self.cloud / DROPBOX / "Brand mark.png"
            wait_for(lambda: destination.is_file() and destination.read_bytes() == source.read_bytes(), 20, "the copied artwork")
            self.see("Brand mark", "Meeting notes", region=BROWSER_REGION)
            time.sleep(0.7)
        with self.shot("Move a file from Dropbox to OneDrive"):
            self.select_file(2)
            self.action(CUT)
            self.switch(ONEDRIVE, "Launch budget", "Quarterly review")
            self.action(PASTE)
            source = self.cloud / DROPBOX / "Meeting notes.txt"
            destination = self.cloud / ONEDRIVE / "Meeting notes.txt"
            wait_for(lambda: not source.exists() and destination.is_file(), 20, "the moved notes")
            self.stage.click(1648, 356)
            self.see("Meeting notes", "Launch budget", region=BROWSER_REGION)
            self.switch(DROPBOX, "Brand mark", "Reference.jpg")
        with self.shot("Open copied artwork"):
            self.select_file(1, repeat=2)
            viewer = self.stage.window("Brand mark.png", 30)
            self.stage.place(viewer, 836, 220, 720, 440)
            time.sleep(1.4)
            self.stage.key("q")
            self.switch(ONEDRIVE, "Meeting notes", "Launch budget")
        with self.shot("Edit cloud files locally"):
            self.select_file(2, repeat=2)
            editor = self.stage.window("^Meeting notes", 40)
            self.stage.place(editor, 780, 155, 960, 620)
            self.focus(EDITOR_DETAIL)
            self.stage.key("ctrl+End", "Return")
            new_line = "Action: Send final assets on Friday."
            self.stage.type(new_line)
            self.stage.key("ctrl+s")
            edited = self.cloud / ONEDRIVE / "Meeting notes.txt"
            wait_for(lambda: new_line in edited.read_text(), 30, "the saved edit in OneDrive")
            time.sleep(0.8)
            self.stage.key("ctrl+q")
            self.focus(OVERVIEW)
        with self.shot("Find files across accounts"):
            self.stage.click(430, 373)
            self.stage.type("Launch")
            self.see("Launch brief", "Launch budget", region="756x230+180+352")
            time.sleep(1.0)
            self.stage.click(770, 373)
            self.switch(ICLOUD, "Travel checklist", "Archive.zip")
        with self.shot("Save a file for offline use"):
            self.select_file(3)
            self.action(OFFLINE)
            self.stage.start("sh", "-c", 'until find ~/Mountlet/offline -name "Travel checklist.txt" | grep -q .; do sleep .2; done; touch /output/offline')
            wait_for((self.stage.output / "offline").exists, 20, "the saved offline copy")
            self.stage.move(1150, 702)
            time.sleep(1.5)

    def finish(self, output):
        def encode(number):
            path, _ = self.scenes[number]
            track = self.camera_tracks[number]
            part = self.folder / f"part-{number}.mp4"
            if len(track) == 1:
                # Most shots hold the full two-window composition without camera movement.
                filters = "crop=1698:954:110:52,scale=1280:720:flags=lanczos,setpts=0.72*PTS"
            else:
                center_x, center_y, zoom = (camera_expression(track, axis) for axis in range(3))
                # An oversampled source keeps the brief editor close-up smooth.
                filters = ("scale=2560:1440:flags=bilinear,"
                           f"zoompan=z='{zoom}':x='clip(({center_x})*4/3-iw/zoom/2,0,iw-iw/zoom)':"
                           f"y='clip(({center_y})*4/3-ih/zoom/2,0,ih-ih/zoom)':d=1:s=1280x720:fps=30,"
                           "setpts=0.78*PTS")
            subprocess.run(["ffmpeg", "-loglevel", "error", "-y", "-i", str(path), "-vf", filters,
                            "-an", "-c:v", "libx264", "-preset", "medium", "-crf", "22",
                            "-pix_fmt", "yuv420p", "-r", "30", str(part)], check=True)
            return part

        with concurrent.futures.ThreadPoolExecutor(2) as pool:
            parts = list(pool.map(encode, range(len(self.scenes))))
        listing = self.folder / "parts.txt"
        listing.write_text("".join(f"file '{part}'\n" for part in parts))
        output.parent.mkdir(parents=True, exist_ok=True)
        subprocess.run(["ffmpeg", "-loglevel", "error", "-y", "-f", "concat", "-safe", "0", "-i", str(listing),
                        "-c", "copy", "-movflags", "+faststart", str(output)], check=True)
        print(f"Saved {output}")


def camera_expression(track, axis):
    """Interpolate each camera move with an ease-in and ease-out."""
    expression = str(track[-1][1][axis])
    for (start, before), (end, after) in reversed(list(zip(track, track[1:]))):
        a, b = before[axis], after[axis]
        if a == b:
            value = str(a)
        else:
            progress = f"clip((on/30-{start:.4f})/{end-start:.4f},0,1)"
            value = f"{a}+({b-a})*({progress})*({progress})*(3-2*({progress}))"
        expression = f"if(lt(on/30,{end:.4f}),{value},{expression})"
    return expression


def main():
    parser = argparse.ArgumentParser(description="Record the isolated homepage product demo.")
    parser.add_argument("--output", type=pathlib.Path, default=APP.parent / "web/assets/mountlet-demo.mp4")
    parser.add_argument("--skip-build", action="store_true")
    args = parser.parse_args()
    for stop in (signal.SIGTERM, signal.SIGHUP):
        signal.signal(stop, lambda *_: sys.exit("Stopped."))
    if not args.skip_build:
        build()
    with tempfile.TemporaryDirectory(prefix="mountlet-homepage-") as folder:
        folder = pathlib.Path(folder)
        home = folder / "home"
        home.mkdir()
        options = dict(rehearsal=True, offline_demo={name: usage for name, (_, usage, _) in REMOTES.items()},
                       rclone_config=config(), settings=SETTINGS, mountlet=FRAME,
                       browser_frame=BROWSER_FRAME, dark_desktop=True)
        with Stage(options, BINARY, home) as stage:
            demo = Homepage(stage, None, folder, False)
            demo.run()
        demo.finish(args.output)


if __name__ == "__main__":
    main()
