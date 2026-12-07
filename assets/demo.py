#!/usr/bin/env python3
# The README demo: drives the review in a pty and records it as an asciicast for agg.
# Needs git, python3, agg. Regenerate with: cargo build --release && python3 assets/demo.py
import json, os, pty, select, signal, subprocess, sys, time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
BIN = os.path.join(ROOT, "target/release/herdr-diff-reviewer")
WORK = "/tmp/herdr-diff-reviewer-folders"
CAST = os.path.join(WORK, "demo.cast")
GIF = os.path.join(ROOT, "assets/demo.gif")
COLS, ROWS = 130, 38
MOCHA = ("1e1e2e,cdd6f4,45475a,f38ba8,a6e3a1,f9e2af,89b4fa,f5c2e7,94e2d5,bac2de,"
         "585b70,f38ba8,a6e3a1,f9e2af,89b4fa,f5c2e7,94e2d5,a6adc8")

# (pause before, keys): text keys type one by one, like a person.
TAB, ENTER = "\t", "\r"
SCRIPT = [
    (5.5, "f"), (1.0, "f"), (0.5, "f"), (1.6, "f"), (0.4, "f"),
    (1.8, "FFFFF"), (0.8, TAB), (0.6, "jjjjj"),
    (0.6, "c"), (0.5, "type:Add a Limits section: 500 favorites per user, 409 after."),
    (0.6, ENTER),
    (1.2, "fffff"), (0.6, ":13"), (0.3, ENTER),
    (0.6, "c"), (0.5, "type:Enforce the 500 limit here."), (0.6, ENTER),
    (1.5, "s"),
    (4.5, "FFFFF"),
    (3.5, None),
]
QUIT = "q"


def main():
    subprocess.run(["bash", os.path.join(ROOT, "assets/demo-folders-fixture.sh"), BIN, WORK],
                   check=True)
    pid, fd = pty.fork()
    if pid == 0:
        os.environ.update(TERM="xterm-256color", COLORTERM="truecolor", COLUMNS=str(COLS),
                          LINES=str(ROWS))
        os.execvp("bash", ["bash", "-c", f"stty cols {COLS} rows {ROWS}; exec "
                           f"{WORK}/tools/demo-session"])
    start = time.monotonic()
    events = []

    def pump(seconds):
        end = time.monotonic() + seconds
        while (left := end - time.monotonic()) > 0:
            ready, _, _ = select.select([fd], [], [], left)
            if ready:
                try:
                    data = os.read(fd, 65536)
                except OSError:
                    return
                events.append([round(time.monotonic() - start, 4), "o",
                               data.decode("utf-8", "replace")])

    for pause, keys in SCRIPT:
        pump(pause)
        if keys is None:
            continue
        if keys.startswith("type:"):
            for ch in keys[5:]:
                os.write(fd, ch.encode())
                pump(0.045)
        else:
            for ch in keys:
                os.write(fd, ch.encode())
                pump(0.09 if len(keys) > 1 else 0)
    # The quit's screen restore stays out of the recording.
    shown = len(events)
    os.write(fd, QUIT.encode())
    pump(1.5)
    if os.waitpid(pid, os.WNOHANG) == (0, 0):
        os.kill(pid, signal.SIGTERM)
    events = events[:shown]
    # Startup's blank frames collapse into the first painted one.
    first = next(i for i, e in enumerate(events) if "Files" in e[2])
    lead = events[first][0]
    events = [[0.0, "o", "".join(e[2] for e in events[:first + 1])]] + [
        [round(e[0] - lead, 4), "o", e[2]] for e in events[first + 1:]]
    with open(CAST, "w") as out:
        out.write(json.dumps({"version": 2, "width": COLS, "height": ROWS}) + "\n")
        for event in events:
            out.write(json.dumps(event) + "\n")
    subprocess.run(["agg", "--theme", MOCHA, "--font-size", "14", "--idle-time-limit", "5",
                    "--last-frame-duration", "3", CAST, GIF], check=True)
    print(GIF)


if __name__ == "__main__":
    sys.exit(main())
