"""Interactive check: probe.py <original|rust> < commands. `sleep N` waits."""
import sys
import time

import config
from server import Server

config.write()
s = Server(sys.argv[1], config.INSTALL, config.RUST, log=None)
print("ready", s.ready.wait(60), s.ready_at, flush=True)
for line in sys.stdin:
    line = line.strip()
    if line.startswith("sleep "):
        time.sleep(float(line[6:]))
    elif line:
        s.send(line)
        time.sleep(0.25)
    print(">>", line)
    for _, text in s.drain():
        print("  ", text[:900])
s.stop()
