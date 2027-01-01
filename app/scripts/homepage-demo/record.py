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
OVERVIEW = (960, 530, 1.06)
ACCOUNTS = (520, 450, 2.0)
FILES = (1420, 520, 2.0)
FILE_DETAIL = (1420, 485, 2.0)
REMOTES = {
    "Work__Google Drive": ("drive", {
        "Archive/2026 notes.txt": "Archived project notes",
        "Projects/Project plan.txt": "Project plan\n\n1. Design\n2. Review\n3. Launch\n",
        "Projects/Roadmap.txt": "Design, implementation, release\n",
        "Meeting notes.txt": "Notes from the weekly project meeting\n",
        "Budget.csv": "Item,Amount\nDesign,1500\nTravel,400\n",
    }),
    "Personal__Dropbox": ("dropbox", {
        "Photos/Travel album.txt": "Summer travel photos",
        "Recipes/Pasta.txt": "Pasta recipe",
        "Project plan checklist.txt": "Project checklist\n\n- Review draft\n- Send feedback\n",
        "Travel itinerary.txt": "Day 1: arrival\nDay 2: sightseeing\n",
    }),
}


def config():
    return "\n".join(f'[{name}]\ntype = {provider}\ntoken = {{"access_token":"sample"}}\n'
                     for name, (provider, _) in REMOTES.items())


def build():
    subprocess.run(["npx", "vite", "build"], cwd=APP, check=True)
    subprocess.run(["cargo", "build", "--locked", "--quiet", "--features", "tauri/custom-protocol",
                    "--target-dir", str(BINARY.parents[1])], cwd=APP / "src-tauri", check=True)


class Homepage(Recording):
    def prepare(self):
        for name, (_, files) in REMOTES.items():
            for relative, text in files.items():
                path = self.stage.output / "cloud" / name / relative
                path.parent.mkdir(parents=True, exist_ok=True)
                path.write_text(text)
        self.stage.start("xsetroot", "-solid", "#141922")
        self.stage.start("/output/mountlet")
        self.stage.window("^Mountlet$", 50)
        self.stage.window("Mountlet Files$", 50)
        self.see("Projects", "Budget.csv", region="756x520+982+275")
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
        with self.scene(name):
            self.shot_start = time.monotonic() - 1
            yield

    def focus(self, target, seconds=1.15):
        """Record a smooth camera move before the corresponding UI action."""
        now = time.monotonic() - self.shot_start
        track = self.camera_tracks[-1]
        track.append((now, self.camera))
        if abs(target[0] - self.camera[0]) > 600:
            seconds = 1.6
            track.append((now + seconds / 2, OVERVIEW))
        track.append((now + seconds, target))
        self.camera = target
        time.sleep(seconds)

    def run(self):
        self.prepare()
        with self.shot("Browse a folder"):
            self.stage.move(950, 850)
            self.focus(FILES)
            self.stage.click(1150, 603, repeat=2)
            self.see("Projects", "Roadmap", region="756x520+982+275")
            time.sleep(1.2)
        with self.shot("Switch accounts"):
            self.focus(ACCOUNTS)
            self.stage.click(450, 480)
            self.focus(FILES)
            self.see("Project plan checklist", "Travel itinerary", region="756x520+982+275")
            time.sleep(1.2)
        with self.shot("Search across accounts"):
            self.focus(ACCOUNTS)
            self.stage.click(430, 373)
            self.stage.type("Project plan")
            self.see("Project plan", "checklist", region="756x230+180+352")
            time.sleep(1.3)
        with self.shot("Open a search result"):
            self.stage.click(410, 485)
            self.stage.move(850, 553)
            self.stage.move(1120, 552)
            self.focus(FILES)
            self.see("Projects", "Roadmap", region="756x520+982+275")
            time.sleep(1.2)
        with self.shot("Keep a file offline"):
            self.focus(FILE_DETAIL)
            self.stage.click(1234, 451)
            self.stage.start("sh", "-c", 'until find ~/Mountlet/offline -name "Project plan.txt" | grep -q .; do sleep .2; done; touch /output/offline')
            wait_for((self.stage.output / "offline").exists, 20, "the saved offline copy")
            self.stage.move(1120, 552)
            time.sleep(1.8)
            self.focus(OVERVIEW)

    def finish(self, output):
        def encode(number):
            path, _ = self.scenes[number]
            track = self.camera_tracks[number]
            part = self.folder / f"part-{number}.mp4"
            center_x, center_y, zoom = (camera_expression(track, axis) for axis in range(3))
            # An oversampled source keeps the pan smooth even when zoompan rounds crop coordinates.
            filters = ("scale=2560:1440:flags=bilinear,"
                       f"zoompan=z='{zoom}':x='clip(({center_x})*4/3-iw/zoom/2,0,iw-iw/zoom)':"
                       f"y='clip(({center_y})*4/3-ih/zoom/2,0,ih-ih/zoom)':d=1:s=1280x720:fps=30,"
                       "setpts=0.85*PTS")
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
        options = dict(rehearsal=True, offline_demo=True, rclone_config=config(), settings=SETTINGS, mountlet=FRAME,
                       browser_frame=BROWSER_FRAME, dark_desktop=True)
        with Stage(options, BINARY, home) as stage:
            demo = Homepage(stage, None, folder, False)
            demo.run()
        demo.finish(args.output)


if __name__ == "__main__":
    main()
