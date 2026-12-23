"""Extract the CASSIE line database (API name, duration, category)."""
import json
import sys
from pathlib import Path
from dump import Dump, OUTPUT


def extract(dump):
    for f in dump.files.values():
        for obj in f.objects.values():
            if obj.type.name != "MonoBehaviour":
                continue
            try:
                script = dump.script(obj)
            except Exception:
                continue
            if script[1].split(".")[-1] != "CassieLineDatabase":
                continue
            data = obj.read_typetree(nodes=dump.tree(*script))
            lines = data["<AllLines>k__BackingField"]
            return [[l["ApiName"], l["Duration"], l["Type"]] for l in lines]
    raise SystemExit("CassieLineDatabase not found")


if __name__ == "__main__":
    lines = extract(Dump(Path(sys.argv[1]).resolve()))
    print(len(lines), "lines")
    text = json.dumps(lines, separators=(",", ":"), allow_nan=False)
    (OUTPUT / "cassie.json").write_text(text + "\n", encoding="utf8", newline="\n")
