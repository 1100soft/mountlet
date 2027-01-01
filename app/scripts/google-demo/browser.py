# The browser for `record.py`: Google Chrome with a profile of its own, where the script finds
# the buttons of a page and sees what it shows. The clicks themselves are made with the pointer
# of the screen, so that the video shows them.
#
# Chrome takes the commands through a pipe and not through a port, because every program on
# this computer could use a port to control the signed-in browser.

import contextlib
import itertools
import json
import os
import subprocess
import threading
import time

from demo_stage import HEIGHT, WIDTH, wait_for

# The smallest visible element with the text, or the element of the selector. The real checkbox
# below a drawn one is transparent.
FIND = """(wanted, selector) => {
  const shown = element => { const box = element.getBoundingClientRect(); return box.width > 4 && box.height > 4 && element.checkVisibility({visibilityProperty: true, opacityProperty: element.type !== "checkbox"}); };
  const text = element => (element.getAttribute("aria-label") || element.innerText || "").trim().replace(/\\s+/g, " ");
  const found = [...document.querySelectorAll(selector)].filter(element => shown(element) && (!wanted || new RegExp(wanted).test(text(element))));
  const size = element => { const box = element.getBoundingClientRect(); return box.width * box.height; };
  return found.sort((left, right) => size(left) - size(right))[0];
}"""


def arguments(executable, profile):
    return [str(executable), f"--user-data-dir={profile}", "--password-store=basic", "--no-first-run", "--no-default-browser-check",
            "--hide-crash-restore-bubble", "--disable-features=Translate", "--lang=en-US"]


class Browser:
    def __init__(self, stage, executable, profile):
        self.stage = stage
        self.answers, self.events = {}, []
        self.changed = threading.Condition()
        self.numbers = itertools.count(1)
        self.session = None
        commands, self.commands = os.pipe()
        self.results, results = os.pipe()
        environment = {key: value for key, value in stage.environment.items() if key != "WAYLAND_DISPLAY"} | {"LANGUAGE": "en_US"}
        # Chrome expects the pipe at the numbers 3 and 4.
        self.process = subprocess.Popen(
            ["bash", "-c", f'exec "$@" 3<&{commands} 4>&{results}', "chrome", *arguments(executable, profile), "--remote-debugging-pipe",
             "--ozone-platform=x11", "--simulate-outdated-no-au=Tue, 31 Dec 2099 23:59:59 GMT", "--window-position=0,0",
             f"--window-size={WIDTH},{HEIGHT}", "about:blank"],
            env=environment, pass_fds=(commands, results), stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
            start_new_session=True)
        os.close(commands)
        os.close(results)
        threading.Thread(target=self.read, daemon=True).start()
        page = wait_for(lambda: next((target for target in self.call("Target.getTargets")["targetInfos"] if target["type"] == "page"), None),
                        20, "the browser")
        self.session = self.call("Target.attachToTarget", targetId=page["targetId"], flatten=True)["sessionId"]
        self.call("Page.enable")

    def read(self):
        rest = b""
        with contextlib.suppress(OSError):
            while data := os.read(self.results, 1 << 20):
                *messages, rest = (rest + data).split(b"\0")
                with self.changed:
                    for message in map(json.loads, messages):
                        if "id" in message:
                            self.answers[message["id"]] = message
                        else:
                            self.events.append(message)
                    self.changed.notify_all()
                for message in map(json.loads, messages):
                    if message.get("method") == "Page.javascriptDialogOpening":
                        # Such as "Leave site?". The page answers nothing until it is closed.
                        self.send("Page.handleJavaScriptDialog", accept=True)

    def send(self, method, **parameters):
        number = next(self.numbers)
        message = {"id": number, "method": method, "params": parameters} | ({"sessionId": self.session} if self.session else {})
        os.write(self.commands, json.dumps(message).encode() + b"\0")
        return number

    def call(self, method, **parameters):
        number = self.send(method, **parameters)
        with self.changed:
            if not self.changed.wait_for(lambda: number in self.answers, 30):
                raise SystemExit(f"The browser did not answer: {method}")
            answer = self.answers.pop(number)
        if "error" in answer:
            raise SystemExit(f"The browser refused {method}: {answer['error']['message']}")
        return answer["result"]

    def run(self, script):
        """The value of a script in the page. None while the page changes."""
        answer = self.call("Runtime.evaluate", expression=script, returnByValue=True)
        return None if "exceptionDetails" in answer else answer["result"].get("value")

    def open(self, address):
        self.call("Page.navigate", url=address)
        self.settle()

    def settle(self):
        """Waits until the page has loaded and has stopped changing."""
        last, since, end = None, time.monotonic(), time.monotonic() + 30
        while time.monotonic() < end:
            state = self.run("document.readyState + location.href + document.body.innerHTML.length + document.images.length")
            if state != last or not (state or "").startswith("complete"):
                last, since = state, time.monotonic()
            elif time.monotonic() - since > 1.2:
                return
            time.sleep(0.2)

    def address(self):
        return self.run("location.href") or ""

    def text(self):
        return self.run("document.body.innerText") or ""

    def find(self, text="", selector="a,button,input,label,li,[role],[data-identifier]"):
        """The place on the screen of the middle of an element, or None."""
        point = self.run(f"""(() => {{
          const element = ({FIND})({json.dumps(text)}, {json.dumps(selector)});
          if (!element) return null;
          element.scrollIntoView({{block: "center", behavior: "smooth"}});
          const box = element.getBoundingClientRect();
          // A page can be zoomed, and then its units are not those of the screen.
          const zoom = devicePixelRatio, side = (outerWidth - innerWidth * zoom) / 2;
          return [Math.round(screenX + side + (box.x + box.width / 2) * zoom),
                  Math.round(screenY + outerHeight - side + (box.y + box.height / 2 - innerHeight) * zoom)];
        }})()""")
        return tuple(point) if point else None

    def click(self, text="", selector="a,button,input,label,li,[role],[data-identifier]", seconds=30, repeat=1):
        wait_for(lambda: self.find(text, selector), seconds, f"'{text or selector}' in the browser")
        # The page can still move or scroll.
        last = None
        while (place := self.find(text, selector)) != last or not place:
            last = place
            time.sleep(0.4)
        self.stage.click(*place, repeat=repeat)

    def choose(self, path, *buttons):
        """Clicks the buttons of a page that ask for a file or folder, and answers in place of the dialog."""
        self.call("Page.setInterceptFileChooserDialog", enabled=True)
        self.events.clear()
        for button in buttons:
            self.click(button)
        event = wait_for(lambda: next((event for event in self.events if event["method"] == "Page.fileChooserOpened"), None), 20, "the file dialog")
        self.call("DOM.setFileInputFiles", files=[str(path)], backendNodeId=event["params"]["backendNodeId"])
        self.call("Page.setInterceptFileChooserDialog", enabled=False)

    def close(self):
        if self.process.poll() is None:
            # Chrome saves the sign-in of the profile when it ends in this way.
            self.process.terminate()
            try:
                self.process.wait(10)
            except subprocess.TimeoutExpired:
                self.process.kill()
