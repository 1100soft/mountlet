# The scenes for the Google Photos permissions, in the order of the scopes in
# docs/oauth-clients.md. Change both together.

import time

from recording import DELETE, FIRST_ROW, ROW, Recording

# Albums cannot be deleted through rclone. With the time in its name, the new one is the last
# in the list, after those of earlier recordings.
ALBUM = time.strftime("Mountlet demo %m-%d %H.%M")
ALBUMS = "https://photos.google.com/albums?hl=en"
LIBRARY = "https://photos.google.com/?hl=en"
# The photos on a page of Google Photos.
PHOTO = 'a[href*="/photo/"]'


class Photos(Recording):
    provider = "gphotos"
    remote = "Demo__Google Photos"
    first_view = "Mountlet now shows the folders of Google Photos."
    afterwards = f"The album '{ALBUM}' and three photos are still in the account."

    @staticmethod
    def fill_cloud(cloud):
        for name in ("album", "feature", "media", "shared-album", "upload"):
            (cloud / name).mkdir(parents=True)

    def library(self):
        """How often the library has the third photo."""
        names = self.names("upload" if self.rehearsal else "media/all")
        return sum(name.startswith("demo-3") for name in names or [])

    def show_album(self, photos, caption):
        def find():
            self.browser.open(ALBUMS)
            self.browser.click(ALBUM, "a")
            self.browser.settle()
            return self.browser.run(f"document.querySelectorAll('{PHOTO}').length") == photos
        self.show_in_google(caption, find)

    def film_permissions(self):
        album = f"album/{ALBUM}"
        with self.scene("photoslibrary.appendonly: the user creates an album."):
            self.open_row(0)
            self.new_folder(ALBUM)
            self.expect("the album exists", lambda: ALBUM in (self.names("album") or []))

        def find_album():
            self.browser.open(ALBUMS)
            return self.browser.find(ALBUM, "a")
        self.show_in_google("The new album in Google Photos.", find_album)

        with self.scene("photoslibrary.appendonly: the user uploads photos to that album."):
            self.open_with_keys("End")
            self.upload(0, 1)
            self.expect("the album has both photos", lambda: self.names(album) == ["demo-1.jpg", "demo-2.jpg"])
        self.show_album(2, "Both photos are in the album in Google Photos.")

        before = self.library()
        with self.scene("photoslibrary.appendonly: the user uploads a photo to the library, without an album."):
            self.open_root()
            self.open_with_keys("End")
            self.upload(2)
            self.expect("the library has the photo", lambda: self.library() > before)

        def find_photo():
            self.browser.open(LIBRARY)
            return self.browser.find(selector=PHOTO)
        self.show_in_google("The photo is in the library in Google Photos.", find_photo)

        with self.scene("photoslibrary.readonly.appcreateddata: the user views a photo that Mountlet uploaded."):
            self.open_root()
            self.open_with_keys("Home")
            self.open_with_keys("End")
            self.stage.click(*FIRST_ROW, repeat=2)
            viewer = self.stage.window("^demo-1.jpg", 60)
            self.stage.tool("windowactivate", viewer)
            time.sleep(4)
            self.stage.key("q")
        self.show_app()

        with self.scene("photoslibrary.edit.appcreateddata: the user removes a photo from an album that Mountlet created."):
            self.stage.click(FIRST_ROW[0], FIRST_ROW[1] + ROW)
            self.stage.key("Delete")
            time.sleep(3)
            self.stage.click(*DELETE)
            self.expect("the album has one photo", lambda: self.names(album) == ["demo-1.jpg"])
        self.show_album(1, "The photo is no longer in the album in Google Photos.")
