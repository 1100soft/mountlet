# The inside of the sandbox for `record.py`: a window manager, Mountlet with an empty home
# folder, a browser and a file manager, all on the nested screen.
#
# The sandbox has no network. Two relays lead to the proxies of `record.py`, which let only
# Google through, and for the browser also the website of Mountlet.

import json
import os
import pathlib
import socket
import subprocess
import threading
import time

OUTPUT = pathlib.Path("/output")
HOME = pathlib.Path.home()
TOOLS = pathlib.Path("/tmp/tools")
options = json.loads((OUTPUT / "options.json").read_text())


def relay(port, target):
    server = socket.create_server(("127.0.0.1", port))

    def copy(source, sink):
        try:
            while data := source.recv(65536):
                sink.sendall(data)
        except OSError:
            pass
        for end in (source, sink):
            try:
                end.shutdown(socket.SHUT_RDWR)
            except OSError:
                pass

    def accept():
        while True:
            client, _ = server.accept()
            upstream = socket.socket(socket.AF_UNIX)
            try:
                upstream.connect(str(target))
            except OSError:
                client.close()
                continue
            for ends in ((client, upstream), (upstream, client)):
                threading.Thread(target=copy, args=ends, daemon=True).start()

    threading.Thread(target=accept, daemon=True).start()


def write(path, text, mode=0o600):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text)
    path.chmod(mode)


def prepare_home():
    write(HOME / ".config/rclone/rclone.conf", options["rclone_config"])
    write(HOME / ".config/mountlet/config.toml", options["settings"])
    write(HOME / ".config/kwinrc", "[Desktops]\nNumber=1\n[Compositing]\nEnabled=false\n[org.kde.kdecoration2]\nButtonsOnLeft=\n")
    write(HOME / ".config/dolphinrc", "[General]\nShowFullPath=false\nRememberOpenedTabs=false\nShowStatusBar=false\n[MainWindow]\nMenuBar=Disabled\n")
    photos = HOME / "Demo photos"
    photos.mkdir()
    for image in (OUTPUT / "photos").iterdir():
        (photos / image.name).write_bytes(image.read_bytes())
    browser = f"""#!/bin/sh
exec /output/browser/chrome --no-sandbox --test-type --no-first-run --no-default-browser-check \\
  --password-store=basic --disable-features=Translate --simulate-outdated-no-au='Tue, 31 Dec 2099 23:59:59 GMT' --lang=en-US --proxy-server=http://127.0.0.1:3129 \\
  --proxy-bypass-list='127.0.0.1' --user-data-dir={HOME}/browser --window-position=0,0 --window-size=1920,1080 "$@"
"""
    # rclone opens the sign-in page with xdg-open.
    for name in ("browser", "xdg-open"):
        write(TOOLS / name, browser, 0o755)
    if options["rehearsal"]:
        write(TOOLS / "rclone", (OUTPUT / "fake_rclone.py").read_text(), 0o755)


def main():
    os.makedirs("/tmp/.X11-unix", exist_ok=True)
    os.symlink("/output/screen", f"/tmp/.X11-unix/X{options['display']}")
    relay(3128, OUTPUT / "app-proxy")
    relay(3129, OUTPUT / "browser-proxy")
    prepare_home()
    os.environ.update(
        DISPLAY=f":{options['display']}",
        PATH=f"{TOOLS}:/usr/bin:/bin",
        LANG="en_US.UTF-8",
        XDG_SESSION_TYPE="x11",
        XDG_CURRENT_DESKTOP="KDE",
        QT_QPA_PLATFORM="xcb",
        HTTPS_PROXY="http://127.0.0.1:3128",
        NO_PROXY="127.0.0.1,localhost",
        LIBGL_ALWAYS_SOFTWARE="1",
        WEBKIT_DISABLE_COMPOSITING_MODE="1",
    )
    if options["rehearsal"]:
        os.environ["RCLONE_BINARY"] = str(TOOLS / "rclone")
    log = open(OUTPUT / "stage.log", "w")

    def start(command):
        return subprocess.Popen(command, stdout=log, stderr=log, stdin=subprocess.DEVNULL)

    start(["kwin_x11"])
    time.sleep(3)
    (OUTPUT / "started").touch()
    # `record.py` asks for programs with numbered files.
    number = 0
    while not (OUTPUT / "stop").exists():
        request = OUTPUT / f"start-{number}.json"
        if request.exists():
            start(json.loads(request.read_text()))
            number += 1
        time.sleep(0.1)


main()
