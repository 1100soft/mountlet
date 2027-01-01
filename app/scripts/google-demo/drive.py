# The scenes for the Google Drive permission. They use files that were added on
# drive.google.com, because access to such files is the reason to ask for the whole Drive.

import time

from demo_stage import wait_for
from recording import DELETE, FIRST_ROW, ROW, Recording

FOLDER = "Project files"
NEW_LINE = "This line was added with Mountlet."
FILES = {
    "Budget.csv": "Item,Amount\nTravel,1200\nHardware,800\n",
    "Meeting notes.txt": "Meeting notes\n\n1. Plan the release\n2. Test the installer\n",
    "Old draft.txt": "An old draft that is no longer needed.\n",
}
# The buttons above the list of files.
CUT, PASTE, SAVE_OFFLINE = (1006, 484), (1060, 484), (1169, 484)
# In the menu of the first file.
RENAME = (1153, 827)
# The files and folders on a page of Google Drive.
ROWS = "[role=main] [role=row]"
WEBSITE = "https://drive.google.com/drive/my-drive?hl=en"


def fill(folder):
    folder.mkdir(parents=True)
    for name, text in FILES.items():
        (folder / name).write_text(text)


class Drive(Recording):
    provider = "drive"
    remote = "Demo__Google Drive"
    first_view = "drive: the user sees all files and folders of the Drive, also those that were not added with Mountlet."
    afterwards = f"The folder '{FOLDER}' is still in the account. Delete it before the next recording."

    @staticmethod
    def fill_home(home):
        fill(home / FOLDER)

    @staticmethod
    def fill_cloud(cloud):
        fill(cloud / FOLDER)

    def before_sign_in(self):
        if self.rehearsal:
            return
        browser = self.browser
        browser.open(WEBSITE)
        self.show_browser()
        if browser.find(f"^{FOLDER}", ROWS):
            raise SystemExit(f"Google Drive already has the folder '{FOLDER}'. Delete it, then try again.")
        browser.choose(self.folder / "home" / FOLDER, "^New$", "^Folder upload")
        wait_for(lambda: "upload complete" in browser.text().lower(), 90, "the upload on drive.google.com")
        browser.open(WEBSITE)
        browser.click(f"^{FOLDER}", ROWS, repeat=2)
        wait_for(lambda: "/folders/" in browser.address(), 20, "the folder in Google Drive")
        self.website = browser.address()

    def film_start(self):
        self.show_in_google("The user already has files in Google Drive. They were added on drive.google.com.",
                            lambda: self.browser.open(self.website) or self.website_shows(*FILES))

    def website_shows(self, *names):
        """Whether the folder on the page has exactly these items. Google's own list can be a few seconds late."""
        rows = self.browser.run(f"[...document.querySelectorAll('{ROWS}')].map(row => row.innerText.trim().split('\\n')[0])") or []
        return sorted(row for row in rows if row != "Name") == sorted(names)

    def folder_names(self, folder=""):
        return self.names(f"{FOLDER}/{folder}".rstrip("/"))

    def address_of(self, name):
        listing = self.stage.rclone("lsf", "--format", "ip", "--separator", "|", f"{self.remote}:{FOLDER}")
        return next(line.split("|")[0] for line in listing.splitlines() if line.split("|")[1].rstrip("/") == name)

    def click_row(self, number):
        self.stage.click(FIRST_ROW[0], FIRST_ROW[1] + ROW * number)
        time.sleep(0.6)

    def film_permissions(self):
        # Mountlet lists folders first, in the order of their names.
        folders = self.stage.rclone("lsf", "--dirs-only", f"{self.remote}:").splitlines()
        with self.scene("drive: the user opens a folder that was added on drive.google.com."):
            self.stage.click(*FIRST_ROW)
            self.open_with_keys("Home", *["Down"] * sorted(folders, key=str.lower).index(f"{FOLDER}/"))

        with self.scene("drive: the user opens a file in a desktop app and edits it. Mountlet uploads the change."):
            self.open_row(1)
            editor = self.stage.window("^Meeting notes", 60)
            self.stage.place(editor, 360, 60, 1200, 460)
            time.sleep(1)
            self.stage.key("ctrl+End")
            self.stage.type(NEW_LINE)
            time.sleep(0.8)
            self.stage.key("ctrl+s")
            self.expect("the change is uploaded",
                        lambda: NEW_LINE in (self.stage.rclone("cat", f"{self.remote}:{FOLDER}/Meeting notes.txt") or ""))
            self.stage.key("ctrl+q")
            time.sleep(1.5)

        def find_change():
            self.browser.open(f"https://drive.google.com/file/d/{self.address_of('Meeting notes.txt')}/view?hl=en")
            return NEW_LINE in self.browser.text()
        self.show_in_google("The change is in the file in Google Drive.", find_change)

        with self.scene("drive: the user renames a file."):
            self.click_row(0)
            self.stage.click(*FIRST_ROW, button=3)
            time.sleep(0.8)
            self.stage.click(*RENAME)
            time.sleep(1)
            self.stage.key("ctrl+a")
            self.stage.type("Budget 2027.csv")
            time.sleep(0.8)
            self.stage.key("Return")
            self.expect("the file has its new name", lambda: self.folder_names() == ["Budget 2027.csv", "Meeting notes.txt", "Old draft.txt"])

        with self.scene("drive: the user keeps a file available offline. Mountlet keeps the copy in sync."):
            self.click_row(0)
            self.stage.click(*SAVE_OFFLINE)
            # Only the sandbox has the copy, so a program in the sandbox looks for it.
            self.stage.start("sh", "-c", 'until find ~/Mountlet/offline -name "Budget 2027.csv" | grep -q .; do sleep .2; done; touch /output/offline')
            self.expect("the copy exists", (self.stage.output / "offline").exists)

        with self.scene("drive: the user creates a folder and moves a file to it."):
            self.new_folder("Archive")
            self.expect("the folder exists", lambda: "Archive" in (self.folder_names() or []))
            self.click_row(2)
            self.stage.click(*CUT)
            self.open_row(0)
            time.sleep(1)
            self.stage.click(*PASTE)
            self.expect("the file is in the folder", lambda: self.folder_names("Archive") == ["Meeting notes.txt"]
                        and "Meeting notes.txt" not in (self.folder_names() or []))

        with self.scene("drive: the user uploads a file from this computer."):
            self.upload(0)
            self.expect("the file is uploaded", lambda: self.folder_names("Archive") == ["Meeting notes.txt", "demo-1.jpg"])

        with self.scene("drive: the user deletes a file."):
            self.click_row(0)
            self.stage.key("BackSpace")
            time.sleep(2.5)
            self.click_row(2)
            self.stage.key("Delete")
            time.sleep(3)
            self.stage.click(*DELETE)
            self.expect("the file is gone", lambda: self.folder_names() == ["Archive", "Budget 2027.csv"])

        def find_folder():
            self.browser.open(self.website)
            return self.website_shows("Archive", "Budget 2027.csv")
        self.show_in_google("Google Drive shows the renamed file and the new folder. The deleted file is gone.", find_folder)

        def find_archive():
            self.browser.open(f"https://drive.google.com/drive/folders/{self.address_of('Archive')}?hl=en")
            return self.website_shows("Meeting notes.txt", "demo-1.jpg")
        self.show_in_google("The moved file and the uploaded file are in the new folder.", find_archive)
