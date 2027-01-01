# The outside of the sandbox for `record.py`: an invisible screen, the way to Google, and
# starting, clicking and filming what is on that screen. The real desktop is never filmed, and
# its pointer and keyboard layout have no effect here.

import json
import os
import pathlib
import shutil
import socket
import subprocess
import threading
import time

HERE = pathlib.Path(__file__).resolve().parent
SCRIPTS = HERE.parent
WIDTH, HEIGHT = 1920, 1080

# The app can reach only Google. Without mountlet.app a recording uses no license or trial.
GOOGLE = ("google.com", "googleapis.com", "googleusercontent.com")
# rclone waits here for Google's answer to the sign-in. Its client accepts no other port.
SIGN_IN_PORT = 53682


def allowed(host, domains):
    return any(host == domain or host.endswith(f".{domain}") for domain in domains)


def serve_proxy(path, domains):
    """An HTTPS proxy on a Unix socket, for these domains only."""
    server = socket.socket(socket.AF_UNIX)
    server.bind(str(path))
    server.listen(64)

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

    def handle(client):
        try:
            head = b""
            while b"\r\n\r\n" not in head:
                part = client.recv(4096)
                if not part or len(head) > 65536:
                    return client.close()
                head += part
            method, target, *_ = head.split(b"\r\n", 1)[0].decode("latin-1").split(" ")
            host, _, port = target.rpartition(":")
            if method != "CONNECT" or port != "443" or not allowed(host.lower(), domains):
                client.sendall(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n")
                return client.close()
            upstream = socket.create_connection((host, 443), timeout=15)
            upstream.settimeout(None)
            client.sendall(b"HTTP/1.1 200 Connection established\r\n\r\n")
            threading.Thread(target=copy, args=(upstream, client), daemon=True).start()
            copy(client, upstream)
        except (OSError, ValueError):
            client.close()

    def accept():
        while True:
            try:
                client, _ = server.accept()
            except OSError:
                return
            threading.Thread(target=handle, args=(client,), daemon=True).start()

    threading.Thread(target=accept, daemon=True).start()


def serve_sign_in(path):
    """Leads the answer of the browser to rclone in the sandbox. Nothing else listens there."""
    def listen():
        try:
            return socket.create_server(("127.0.0.1", SIGN_IN_PORT))
        except OSError:
            return None

    try:
        # Linux keeps a port for a minute after any program had it by chance for a connection.
        server = wait_for(listen, 70, "the port")
    except SystemExit:
        raise SystemExit(f"Port {SIGN_IN_PORT} is in use. Finish or cancel the open sign-in in Mountlet or rclone, then try again.") from None

    def copy(source, sink):
        try:
            while data := source.recv(65536):
                sink.sendall(data)
            sink.shutdown(socket.SHUT_WR)
        except OSError:
            pass

    def accept():
        while True:
            try:
                client, _ = server.accept()
            except OSError:
                return
            upstream = socket.socket(socket.AF_UNIX)
            try:
                upstream.connect(str(path))
            except OSError:
                client.close()
                continue
            for ends in ((client, upstream), (upstream, client)):
                threading.Thread(target=copy, args=ends, daemon=True).start()

    threading.Thread(target=accept, daemon=True).start()
    return server


def wait_for(condition, seconds, what):
    end = time.monotonic() + seconds
    while time.monotonic() < end:
        if result := condition():
            return result
        time.sleep(0.1)
    raise SystemExit(f"Gave up waiting for {what}.")


class Stage:
    def __init__(self, options, binary, home):
        self.display = next(n for n in range(90, 120) if not pathlib.Path(f"/tmp/.X11-unix/X{n}").exists())
        self.options = {**options, "display": self.display}
        self.environment = {**os.environ, "DISPLAY": f":{self.display}"}
        self.binary, self.home = binary, home
        self.started = self.answered = 0
        self.screen = self.sandbox = self.output = self.sign_in = None

    def __enter__(self):
        try:
            self.open()
        except BaseException:
            self.close()
            raise
        return self

    def __exit__(self, *_):
        self.close()

    def open(self):
        self.screen = subprocess.Popen(
            ["Xvfb", f":{self.display}", "-screen", "0", f"{WIDTH}x{HEIGHT}x24", "-nolisten", "tcp"],
            stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        display_socket = pathlib.Path(f"/tmp/.X11-unix/X{self.display}")
        wait_for(display_socket.exists, 10, "the invisible screen")
        # The official isolated runner: no home folder, network, FUSE or real processes.
        self.sandbox = subprocess.Popen(
            ["node", str(SCRIPTS / "run-isolated.mjs"), "exec", "sh", "-c",
             "while [ ! -e /output/ready ]; do sleep .1; done; exec dbus-run-session -- python3 /output/stage.py"],
            stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.PIPE, text=True, start_new_session=True)
        for line in self.sandbox.stderr:
            if "/output is " in line:
                self.output = pathlib.Path(line.split("/output is ", 1)[1].strip())
                break
        if not self.output:
            raise SystemExit("The sandbox did not start.")
        threading.Thread(target=lambda: [None for _ in self.sandbox.stderr], daemon=True).start()
        for name in ("stage.py", "fake_rclone.py"):
            shutil.copy(HERE / name, self.output / name)
        shutil.copy(self.binary, self.output / "mountlet")
        shutil.copytree(self.home, self.output / "home")
        (self.output / "options.json").write_text(json.dumps(self.options))
        # A second name for the socket of the screen, which the sandbox can reach.
        os.link(display_socket, self.output / "screen")
        if not self.options.get("offline_demo"):
            serve_proxy(self.output / "app-proxy", GOOGLE)
            self.sign_in = serve_sign_in(self.output / "sign-in")
        (self.output / "ready").touch()
        wait_for((self.output / "started").exists, 30, "the sandbox")

    def sign_in_address(self, seconds):
        """The address that rclone wants to open. The sandbox can ask for no other address."""
        request = self.output / "open-address"
        wait_for(request.exists, seconds, "the sign-in of Mountlet")
        address = request.read_text().strip()
        request.unlink()
        if not address.startswith((f"http://127.0.0.1:{SIGN_IN_PORT}/", f"http://localhost:{SIGN_IN_PORT}/")):
            raise SystemExit("Mountlet wants to open an unexpected address.")
        return address

    def close(self):
        if self.sign_in:
            self.sign_in.close()
        if self.output:
            (self.output / "stop").touch()
        for process in (self.sandbox, self.screen):
            if process and process.poll() is None:
                try:
                    process.wait(3 if process is self.sandbox else 0.1)
                except subprocess.TimeoutExpired:
                    process.terminate()
        if self.sandbox:
            try:
                self.sandbox.wait(5)
            except subprocess.TimeoutExpired:
                os.killpg(self.sandbox.pid, 9)
        # It holds the client IDs and the access to the account.
        if self.output:
            shutil.rmtree(self.output, ignore_errors=True)

    # What happens on the screen

    def start(self, *command):
        request = self.output / f"start-{self.started}.json"
        unfinished = request.with_suffix(".tmp")
        unfinished.write_text(json.dumps(command))
        unfinished.rename(request)
        self.started += 1

    def rclone(self, *arguments):
        """What rclone in the sandbox prints, with the sign-in of Mountlet. None if it fails."""
        answer = self.output / f"answer-{self.answered}"
        self.answered += 1
        self.start("sh", "-c", 'if rclone "$@" > "$0.part"; then mv "$0.part" "$0"; else touch "$0.failed"; fi', f"/output/{answer.name}", *arguments)
        failed = answer.with_name(f"{answer.name}.failed")
        wait_for(lambda: answer.exists() or failed.exists(), 60, "rclone")
        return answer.read_text() if answer.exists() else None

    def tool(self, *arguments, check=True):
        result = subprocess.run(["xdotool", *map(str, arguments)], env=self.environment, capture_output=True, text=True)
        if check and result.returncode:
            raise SystemExit(f"xdotool {arguments[0]} failed: {result.stderr.strip()}")
        return result.stdout.strip()

    def window(self, name, seconds=30):
        """The newest visible window with this title that is large enough to be one."""
        def find():
            for window in reversed(self.tool("search", "--onlyvisible", "--name", name, check=False).split()):
                size = dict(line.split("=") for line in self.tool("getwindowgeometry", "--shell", window, check=False).split() if "=" in line)
                if int(size.get("WIDTH", 0)) > 100:
                    return window
            return None
        return wait_for(find, seconds, f"the window {name}")

    def place(self, window, x, y, width, height):
        self.tool("windowsize", window, width, height)
        self.tool("windowmove", window, x, y)
        self.tool("windowactivate", window)
        time.sleep(0.5)

    def move(self, x, y, steps=18):
        """Moves the pointer at a speed that can be followed."""
        now = dict(line.split("=") for line in self.tool("getmouselocation", "--shell").split())
        x0, y0 = int(now["X"]), int(now["Y"])
        for step in range(1, steps + 1):
            part = step / steps
            part = part * part * (3 - 2 * part)
            self.tool("mousemove", round(x0 + (x - x0) * part), round(y0 + (y - y0) * part))
            time.sleep(0.02)

    def click(self, x, y, button=1, repeat=1):
        self.move(x, y)
        time.sleep(0.3)
        self.tool("click", "--repeat", repeat, "--delay", 120, button)
        time.sleep(0.4)

    def drag(self, start, end):
        self.move(*start)
        self.tool("mousedown", 1)
        time.sleep(0.3)
        self.move(start[0] + 25, start[1] + 10, steps=8)
        self.move(*end, steps=40)
        time.sleep(0.8)
        self.tool("mouseup", 1)
        time.sleep(0.8)

    def type(self, text):
        self.tool("type", "--delay", 70, text)

    def key(self, *keys):
        self.tool("key", "--delay", 90, *keys)

    def picture(self, path):
        subprocess.run(["import", "-window", "root", str(path)], env=self.environment, check=True)

    def film(self, path):
        return subprocess.Popen(
            ["ffmpeg", "-loglevel", "error", "-y", "-f", "x11grab", "-framerate", "30", "-video_size", f"{WIDTH}x{HEIGHT}",
             "-i", f":{self.display}", "-c:v", "libx264", "-preset", "ultrafast", "-crf", "12", "-pix_fmt", "yuv420p", str(path)],
            stdin=subprocess.PIPE, stderr=subprocess.PIPE)
