"""Checks the plugin events against the tests of sl-game.

Every test runs with a plugin that listens to everything. Then the tests an event came up in run
again, with a plugin that cancels it: what comes after the event must not happen, and the game
must not panic. Tests may fail there, since the game does not do what they expect.

    python tools/plugin-events.py [event...]
"""
import collections
import concurrent.futures
import os
import re
import subprocess
import sys
import tempfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
CRATE = os.path.join(ROOT, "crates", "sl-game")
TESTS_PER_EVENT = 6
# The game does these without asking too, like when a player who is locking a door dies.
UNASKED = {
    "PlayerUncuffing", "PlayerChangingItem", "PlayerCancellingItem", "Scp079UnlockingDoor", "Scp079ChangingCamera",
    # The facility still comes up, with the random seed.
    "MapGenerating",
}


def events():
    """The events in order as (kind, name)."""
    text = open(os.path.join(ROOT, "crates", "sl-plugin", "src", "events.rs"), encoding="utf-8").read()
    return re.findall(r"^    (cancel|change|after) (\w+) \{", text, re.M)


def build():
    command = ["cargo", "test", "-p", "sl-game", "--lib", "--no-run", "--config", "profile.test.package.sl-game.opt-level=1"]
    result = subprocess.run(command, cwd=ROOT, capture_output=True, text=True, encoding="utf-8")
    if result.returncode:
        sys.exit(result.stderr[-6000:])
    return os.path.join(ROOT, re.search(r"\((target.*?)\)", result.stderr).group(1))


def run(binary, tests=(), refuse=None, threads=None):
    """Runs tests. Returns the tests of every event and the output."""
    with tempfile.TemporaryDirectory() as folder:
        path = os.path.join(folder, "events")
        env = dict(os.environ, SL_SPY=path, RUST_BACKTRACE="0")
        if refuse:
            env["SL_REFUSE"] = refuse
        command = [binary, *tests] + (["--exact"] if tests else [])
        if threads:
            command.append(f"--test-threads={threads}")
        try:
            result = subprocess.run(command, cwd=CRATE, env=env, capture_output=True, text=True, encoding="utf-8", errors="replace", timeout=600)
            output = result.stdout + result.stderr
        except subprocess.TimeoutExpired:
            output = "timed out"
        seen = collections.defaultdict(list)
        if os.path.exists(path):
            for line in open(path, encoding="utf-8"):
                name, test = line.split(" ", 1)
                seen[name].append(test.strip())
        return seen, output


def panics(output):
    """The panics that come from the game and not from the tests."""
    found = []
    for place in re.findall(r"panicked at ([^\n]+?):\d+:?\n", output):
        file, line = place.rsplit(":", 1)
        path = os.path.join(ROOT, file)
        if not os.path.exists(path) or "tests" in file.replace("\\", "/").rsplit("/", 1)[-1]:
            continue
        lines = open(path, encoding="utf-8").read().split("\n")
        # Tests are at the end of a file, in a module or on their own.
        tests = next((i for i, text in enumerate(lines) if text.strip() in ("#[test]", "#[tokio::test]")), len(lines))
        if int(line) <= tests and not file.endswith(("range.rs", "replay.rs")):
            found.append(place)
    return found


def main():
    known = events()
    binary = build()
    seen, output = run(binary)
    print(re.search(r"test result.*", output).group(0) if "test result" in output else output[-3000:])
    for test in re.findall(r"^test (\S+) \.\.\. FAILED", output, re.M):
        print("fails with a listening plugin:", test)
    never = [name for _, name in known if name not in seen]
    print(f"{len(known) - len(never)} of {len(known)} events come up. Never:", " ".join(never))

    after = {}
    for i, (kind, name) in enumerate(known):
        if kind == "cancel" and i + 1 < len(known) and known[i + 1][0] == "after":
            after[name] = known[i + 1][1]
    wanted = [n for k, n in known if k == "cancel" and n in seen and (len(sys.argv) < 2 or n in sys.argv[1:])]

    def refuse(name):
        both = [t for t in seen[name] if t in seen.get(after.get(name), [])]
        tests = (both + [t for t in seen[name] if t not in both])[:TESTS_PER_EVENT]
        again, output = run(binary, tests, name, 2)
        problems = [f"{name}: the game panics at {p}" for p in panics(output)]
        if "timed out" in output:
            problems.append(f"{name}: {tests} do not end")
        if name not in again:
            problems.append(f"{name}: does not come again in {tests}")
        if after.get(name) in again and name not in UNASKED:
            problems.append(f"{name}: {after[name]} still comes in {again[after[name]]}")
        return problems

    with concurrent.futures.ThreadPoolExecutor(6) as pool:
        problems = [p for found in pool.map(refuse, wanted) for p in found]
    print(f"cancelled {len(wanted)} events, {len(problems)} problems")
    print("\n".join(problems))
    sys.exit(bool(problems))


main()
