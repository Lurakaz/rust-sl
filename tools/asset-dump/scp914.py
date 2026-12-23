"""Extract the Scp914ItemProcessor attached to each loaded item."""
from pathlib import Path
import json
import sys
from dump import Dump, OUTPUT
from keycards import item_templates


def extract(dump):
    processors = {}
    for key, a, ref, fields in item_templates(dump):
        for c in ref(a["m_GameObject"]).read().m_Component:
            obj = c.component.deref()
            if obj.type.name != "MonoBehaviour" or not dump.script(obj)[1].startswith("Scp914."):
                continue
            d = fields(obj)
            proc = dict(kind=dump.script(obj)[1].split(".")[-1].removesuffix("ItemProcessor"))
            if "_roughOutputs" in d:
                proc["outputs"] = [d[f"_{k}Outputs"] for k in ("rough","coarse","oneToOne","fine","veryFine")]
            if d.get("_fireUpgradeTrigger"):
                proc["trigger"] = True
            if "_previousAmmo" in d:
                proc["price"] = a["UnitPrice"]
                proc["ammo"] = [d["_previousAmmo"], d["_oneToOne"], d["_nextAmmo"]]
            processors[key] = proc
    return dict(sorted(processors.items()))


if __name__ == "__main__":
    data = extract(Dump(Path(sys.argv[1]).resolve()))
    (OUTPUT / "scp914.json").write_text(json.dumps(data, indent=2) + "\n", encoding="utf8", newline="\n")
