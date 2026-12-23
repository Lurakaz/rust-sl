"""Runs the load scenario against one server and writes a JSON with the samples.

    bench.py <original|rust> <players> <output.json> [--active 90] [--standing 30]

Every command is sent on a fixed schedule, so both servers get the same ones.
"""
import argparse
import json
import os
import re
import statistics
import time

import config
from server import Server

TICK = 0.2
HZ = os.sysconf("SC_CLK_TCK")
PAGE = os.sysconf("SC_PAGE_SIZE")

# RoleTypeId. Each block of ten players has five gunners, a medic, a grenadier and three SCPs.
SERGEANT, RIFLEMAN, CLASS_D, SCIENTIST = 11, 18, 1, 6
SCPS = [5, 16, 9, 3, 0, 10]  # 049, 939, 096, 106, 173, 049-2
# ItemType.
MEDKIT, GRENADE = 14, 25
# Primary attack every second.
ATTACKS = {
    5: ("Scp049AttackAbility", "Shoot->Click"),
    16: ("Scp939ClawAbility", "Shoot->Click"),
    9: ("Scp096AttackAbility", "Shoot->Click"),
    3: ("Scp106Attack", "Shoot->Click"),
    0: ("Scp173SnapAbility", "Shoot->Click"),
    10: ("ZombieAttackAbility", "Shoot->Click"),
}
# Secondary abilities every five seconds.
ABILITIES = {
    5: [("Scp049CallAbility", "Reload->Click"), ("Scp049SenseAbility", "ToggleFlashlight->Click")],
    16: [("Scp939LungeAbility", "Shoot->Click"), ("Scp939AmnesticCloudAbility", "ToggleFlashlight->Click")],
    9: [("Scp096RageCycleAbility", "Reload->Click"), ("Scp096TryNotToCryAbility", "Zoom->Click")],
    3: [("Scp106StalkAbility", "Run->Click")],
    0: [("Scp173BreakneckSpeedsAbility", "Run->Click"), ("Scp173TantrumAbility", "ToggleFlashlight->Click")],
}


def roles_for(players):
    block = [SERGEANT, RIFLEMAN, None, CLASS_D, SERGEANT, None, SCIENTIST, RIFLEMAN, None, SERGEANT]
    roles, scps = [], 0
    for i in range(players):
        role = block[i % 10]
        if role is None:
            role = SCPS[scps % len(SCPS)]
            scps += 1
        roles.append(role)
    return roles


def ids(group):
    return "".join(f"{i}." for i in group)


class Scenario:
    """The commands of each 200 ms step."""

    def __init__(self, players):
        # Player id 1 is the host.
        self.roles = {i + 2: role for i, role in enumerate(roles_for(players))}
        self.all = list(self.roles)
        self.of = lambda *r: [i for i, role in self.roles.items() if role in r]

    def spawn(self, server):
        def ask(command, reply):
            assert server.ask(command, reply, 20)[0], command
        ask("forcestart", "Forced round start")
        ask("/roundlock enable", "Round lock enabled")
        for i in self.all:
            ask(f"/dummy spawn Bot{i}", "DUMMY#A dummy has been spawned")
        # The original only accepts roles and god mode after Start of the new objects.
        time.sleep(2)
        for role in dict.fromkeys(self.roles.values()):
            count = len(self.of(role))
            ask(f"/forceclass {ids(self.of(role))} {role}", f"Changed role of {count} player")
        if self.all:
            ask(f"/god {ids(self.all)} enable", f"affected {len(self.all)} player")
        time.sleep(1)
        for command in self.equip():
            server.send(command)
        time.sleep(3)

    def act(self, group, module, action):
        if group:
            yield f"/dummy action {ids(group)} {module} {action}"

    def give(self, group, *items):
        if group:
            yield f"/give {ids(group)} {'.'.join(map(str, items))}"

    def equip(self):
        yield from self.act(self.of(SERGEANT), "GunE11SR_(ANY)", "Equip")
        yield from self.act(self.of(RIFLEMAN), "GunAK_(ANY)", "Equip")

    def step(self, n):
        # Walking at 2.5 m/s while turning.
        yield from self.act(self.all, "Motor", "Walk_forward_0.5m")
        yield from self.act(self.all[n % 2::2], "MouseLook", "CurrentHorizontal+10")
        if n % 5 == 0:
            yield from self.act(self.all[n // 5 % 3::3], "FpcJumpController", "Jump")
            for role, action in ATTACKS.items():
                yield from self.act(self.of(role), *action)
        if n % 25 == 10:
            for role, actions in ABILITIES.items():
                for action in actions:
                    yield from self.act(self.of(role), *action)
        # Ten second cycles: six of automatic fire, then a reload. Half of the guns start five later.
        # Every third cycle they respawn, which refills the ammunition.
        for half in (0, 1):
            t = (n + half * 25) % 50
            respawn = (n + half * 25) % 150 // 50 == 2
            for role, gun in ((SERGEANT, "GunE11SR_(ANY)"), (RIFLEMAN, "GunAK_(ANY)")):
                group = self.of(role)[half::2]
                if t == 0:
                    yield from self.act(group, gun, "Shoot->Hold")
                elif t == 30:
                    yield from self.act(group, gun, "Shoot->Release")
                elif t == 32 and not respawn:
                    yield from self.act(group, gun, "Reload->Click")
                elif t == 32 and group:
                    yield f"/forceclass {ids(group)} {role}"
                elif t == 37 and respawn:
                    yield from self.act(group, gun, "Equip")
        # Neither server gives dummies a way to throw a grenade (the last action matches 0 of them),
        # so grenades are only given and equipped until the inventory is full.
        for role, item, name, use in ((CLASS_D, MEDKIT, "Medkit_(ANY)", "UsableItem->Start"),
                                      (SCIENTIST, GRENADE, "GrenadeHE_(ANY)", "Shoot->Click")):
            group = self.of(role)
            t = n % 50
            if t == 1:
                yield from self.give(group, item)
            elif t == 3:
                yield from self.act(group, name, "Equip")
            elif t == 13:
                yield from self.act(group, name, use)


def cpu_seconds(pid):
    with open(f"/proc/{pid}/stat") as f:
        fields = f.read().rsplit(")", 1)[1].split()
    return (int(fields[11]) + int(fields[12])) / HZ


def rss_mb(pid):
    with open(f"/proc/{pid}/statm") as f:
        return int(f.read().split()[1]) * PAGE / 1e6


def steal_seconds():
    with open("/proc/stat") as f:
        return int(f.readline().split()[8]) / HZ


class Run:
    def __init__(self, server):
        self.server = server
        self.tps_sent = []
        self.unmatched = []

    def collect(self, out):
        for at, text in self.server.drain():
            if m := re.search(r"TPS: (-?\d+)/", text):
                sent = self.tps_sent.pop(0)
                out["tps"].append(int(m[1]))
                out["latency_ms"].append((at - sent) * 1000)
            elif m := re.search(r"Action requested on (\d+)", text):
                out["actions"] += int(m[1])
                out["replies"] += 1
            elif re.search(r"DUMMY#|GIVE#Failed|execution failed", text):
                self.unmatched.append(text[:200])

    def phase(self, seconds, commands=None, warmup=0.):
        """One sample per second, keeping a 200 ms schedule."""
        out = {k: [] for k in ("cpu", "rss_mb", "tps", "latency_ms", "driver_cpu")}
        out.update(actions=0, replies=0, sent=0, late_steps=0)
        pid = self.server.proc.pid
        start = time.monotonic()
        last = None
        for n in range(round((seconds + warmup) / TICK)):
            due = start + n * TICK
            wait = due - time.monotonic()
            if wait > 0:
                time.sleep(wait)
            elif wait < -TICK:
                out["late_steps"] += 1
            if n % 5 == 0:
                self.collect(out)
                now = (time.monotonic(), cpu_seconds(pid), time.process_time(), steal_seconds())
                if n * TICK >= warmup:
                    if last:
                        wall = now[0] - last[0]
                        out["cpu"].append(100 * (now[1] - last[1]) / wall)
                        out["driver_cpu"].append(100 * (now[2] - last[2]) / wall)
                        out["rss_mb"].append(rss_mb(pid))
                    else:
                        out["steal0"] = (now[0], now[3])
                        out["from"] = now[0]
                        out["tps"].clear()
                        out["latency_ms"].clear()
                    last = now
                self.tps_sent.append(time.monotonic())
                self.server.send("/tps")
            for command in commands(n) if commands else ():
                self.server.send(command)
                out["sent"] += 1
        time.sleep(1)
        self.collect(out)
        at, steal = out.pop("steal0")
        out["window"] = [out.pop("from"), last[0]]
        out["steal_pct"] = 100 * (steal_seconds() - steal) / (time.monotonic() - at)
        return out


def frame_stats(times, window):
    times = [t for t in times if window[0] <= t <= window[1]]
    ms = sorted((b - a) * 1000 for a, b in zip(times, times[1:]))
    pick = lambda q: round(ms[min(len(ms) - 1, int(q * len(ms)))], 2)
    return {"fps": round(len(ms) / (times[-1] - times[0]), 2), "avg_ms": round(statistics.fmean(ms), 2),
            "p50_ms": pick(.5), "p95_ms": pick(.95), "p99_ms": pick(.99), "max_ms": round(ms[-1], 2)}


def summary(phase):
    def stats(values):
        ordered = sorted(values)
        pick = lambda q: round(ordered[min(len(ordered) - 1, int(q * len(ordered)))], 2)
        return {"avg": round(statistics.fmean(values), 2), "p5": pick(.05), "p95": pick(.95), "max": round(ordered[-1], 2)}
    return {k: stats(v) if isinstance(v, list) and v else v for k, v in phase.items()}


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("kind", choices=["original", "rust"])
    ap.add_argument("players", type=int)
    ap.add_argument("output")
    ap.add_argument("--active", type=float, default=90)
    ap.add_argument("--standing", type=float, default=30)
    a = ap.parse_args()

    config.write()
    server = Server(a.kind, config.INSTALL, config.RUST, log=a.output.replace(".json", ".log"),
                    frames=os.path.abspath(a.output.replace(".json", ".frames")))
    try:
        assert server.ready.wait(90), "the server did not start"
        result = {"kind": a.kind, "players": a.players, "startup_s": round(server.ready_at, 2)}
        time.sleep(5)
        scenario, run = Scenario(a.players), Run(server)
        scenario.spawn(server)
        server.drain()
        standing = run.phase(a.standing, warmup=5)
        result["standing"] = summary(standing)
        raw = {"standing": standing}
        if a.players:
            active = run.phase(a.active, scenario.step, warmup=10)
            result["active"] = summary(active)
            raw["active"] = active
        times = server.frame_times()
        for name in raw:
            result[name]["frame"] = frame_stats(times, raw[name]["window"])
        result["unmatched"] = run.unmatched[:5]
        with open("/proc/%d/status" % server.proc.pid) as f:
            result["peak_rss_mb"] = round(int(re.search(r"VmHWM:\s+(\d+)", f.read())[1]) * 1024 / 1e6, 1)
        result["raw"] = raw
        with open(a.output, "w") as f:
            json.dump(result, f)
        print(json.dumps({k: v for k, v in result.items() if k != "raw"}, indent=1))
    finally:
        server.stop()


if __name__ == "__main__":
    main()
