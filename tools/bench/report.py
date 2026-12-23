"""Prints the results as Markdown tables: report.py <results dir>. Averages the repetitions."""
import glob
import json
import os
import statistics
import sys

runs = {}
for path in sorted(glob.glob(os.path.join(sys.argv[1], "*.json"))):
    with open(path) as f:
        d = json.load(f)
    runs.setdefault((d["players"], d["kind"]), []).append(d)


def mean(rows, phase, *keys):
    values = []
    for row in rows:
        value = row[phase]
        for key in keys:
            value = value[key]
        values.append(value)
    return statistics.fmean(values), max(values) - min(values)


for phase in ("standing", "active"):
    print(f"\n### {phase}\n\n| players | server | runs | CPU avg | CPU p95 | RSS MB | frames/s | frame p50 ms | frame p95 ms | frame p99 ms | actions |")
    print("|--:|---|--:|--:|--:|--:|--:|--:|--:|--:|--:|")
    for (players, kind), rows in sorted(runs.items()):
        if phase not in rows[0]:
            continue
        cells = [mean(rows, phase, *k) for k in (("cpu", "avg"), ("cpu", "p95"), ("rss_mb", "avg"), ("frame", "fps"),
                                                 ("frame", "p50_ms"), ("frame", "p95_ms"), ("frame", "p99_ms"))]
        text = " | ".join(f"{v:.1f} (±{spread / 2:.1f})" for v, spread in cells)
        print(f"| {players} | {kind} | {len(rows)} | {text} | {'/'.join(str(r[phase]['actions']) for r in rows)} |")

print()
for kind in ("original", "rust"):
    rows = [r for (_, k), rs in runs.items() if k == kind for r in rs]
    starts = [r["startup_s"] for r in rows]
    print(f"{kind}: startup median {statistics.median(starts):.2f} s ({min(starts):.2f} to {max(starts):.2f}, {len(starts)} runs), "
          f"max steal {max(r[p]['steal_pct'] for r in rows for p in ('standing', 'active') if p in r):.2f}%, "
          f"late steps {sum(r.get('active', {}).get('late_steps', 0) for r in rows)}, "
          f"unmatched replies {sum(len(r['unmatched']) for r in rows)}")
