# The inside of the sandbox for `record.py`: a window manager, Mountlet with an empty home
# folder and a file manager, all on the screen of `record.py`.
#
# The sandbox has no network. One relay leads to the proxy of `record.py`, which lets only
# Google through. The other lets the browser outside answer rclone after the sign-in.

import json
import os
import pathlib
import shutil
import socket
import subprocess
import threading
import time

OUTPUT = pathlib.Path("/output")
HOME = pathlib.Path.home()
TOOLS = pathlib.Path("/tmp/tools")
options = json.loads((OUTPUT / "options.json").read_text())


def relay(server, connect):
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
            try:
                upstream = connect()
            except OSError:
                client.close()
                continue
            for ends in ((client, upstream), (upstream, client)):
                threading.Thread(target=copy, args=ends, daemon=True).start()

    threading.Thread(target=accept, daemon=True).start()


def connect_to_proxy():
    upstream = socket.socket(socket.AF_UNIX)
    upstream.connect(str(OUTPUT / "app-proxy"))
    return upstream


def write(path, text, mode=0o600):
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_text(text)
    path.chmod(mode)


def prepare_home():
    write(HOME / ".config/rclone/rclone.conf", options["rclone_config"])
    write(HOME / ".config/mountlet/config.toml", options["settings"])
    write(HOME / ".config/kwinrc", "[Desktops]\nNumber=1\n[Compositing]\nEnabled=false\n[org.kde.kdecoration2]\nButtonsOnLeft=\n")
    # Mountlet would otherwise open where there is space, which depends on what starts first.
    frames = [("Mountlet", 1, options["mountlet"])]
    if options.get("browser_frame"):
        frames.append(("Mountlet Files", 2, options["browser_frame"]))
    rule_ids = ",".join(str(number) for number in range(1, len(frames) + 1))
    rules = f"[General]\ncount={len(frames)}\nrules={rule_ids}\n"
    for number, (title, match, (x, y, width, height)) in enumerate(frames, 1):
        rules += (f"[{number}]\nDescription={title}\ntitle={title}\ntitlematch={match}\ntypes=1\n"
                  f"position={x},{y}\npositionrule=2\nsize={width},{height}\nsizerule=2\n")
    write(HOME / ".config/kwinrulesrc", rules)
    if options.get("dark_desktop"):
        scheme = pathlib.Path("/usr/share/color-schemes/BreezeDark.colors")
        write(HOME / ".config/kdeglobals", "[General]\nColorScheme=BreezeDark\n" + scheme.read_text())
    write(HOME / ".config/dolphinrc", "[General]\nShowFullPath=false\nRememberOpenedTabs=false\nShowStatusBar=false\n[MainWindow]\nMenuBar=Disabled\n")
    shutil.copytree(OUTPUT / "home", HOME, dirs_exist_ok=True)
    # rclone opens the sign-in page with xdg-open, and Mountlet opens files with it.
    write(TOOLS / "xdg-open", """#!/bin/sh
case "$1" in
  http*) printf %s "$1" > /output/open-address.new && mv /output/open-address.new /output/open-address ;;
  *.txt) exec kwrite "$1" ;;
  *) exec display -title %f -geometry +360+140 "$1" ;;
esac
""", 0o755)
    if options["rehearsal"]:
        write(TOOLS / "rclone", (OUTPUT / "fake_rclone.py").read_text(), 0o755)


def main():
    os.makedirs("/tmp/.X11-unix", exist_ok=True)
    os.symlink("/output/screen", f"/tmp/.X11-unix/X{options['display']}")
    if not options.get("offline_demo"):
        relay(socket.create_server(("127.0.0.1", 3128)), connect_to_proxy)
        relay(socket.create_server(str(OUTPUT / "sign-in"), family=socket.AF_UNIX), lambda: socket.create_connection(("127.0.0.1", 53682)))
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
