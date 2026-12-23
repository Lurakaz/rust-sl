from pathlib import Path
import json
import sys
from dump import Dump, OUTPUT, PPtr


def item_templates(dump):
    resources = dump.files["resources.assets"]

    def fields(obj):
        return obj.read_typetree(nodes=dump.tree(*dump.script(obj)), check_read=False)

    def ref(ptr):
        return PPtr(assetsfile=resources, **ptr).deref()

    db, = (o for o in resources.objects.values() if o.type.name == "MonoBehaviour"
           and dump.script(o)[1] == "FastResources.FastResourcesDatabase")
    for pair in fields(db)["_resources"]:
        if not pair["TypeName"].startswith("InventorySystem.Items.ItemBase,"):
            continue
        for ptr in pair["Resources"]:
            a = fields(ref(ptr))
            key = a["ItemTypeId"]
            yield key, a, ref, fields


def extract(dump):
    words = {}
    cards = {}
    for key, a, ref, fields in item_templates(dump):
        if "<Details>k__BackingField" not in a:
            continue
        card = dict(custom=bool(a["<Customizable>k__BackingField"]), details=[])
        cards[key] = card
        for ptr in a["<Details>k__BackingField"]:
            obj = ref(ptr)
            kind = dump.script(obj)[1].split(".")[-1].removesuffix("Detail")
            d = fields(obj)
            detail = dict(kind=kind)
            card["details"].append(detail)
            if kind == "Nametag":
                def collection(p):
                    if not p["m_PathID"]:
                        return None
                    obj = ref(p)
                    # The generated type tree mistakes string[] for a single string.
                    reader = obj.reader
                    reader.Position = obj.byte_start + 28
                    reader.read_aligned_string()
                    words[obj.path_id] = [reader.read_aligned_string() for _ in range(reader.read_int())]
                    assert reader.Position == obj.byte_start + obj.byte_size, (reader.Position-obj.byte_start, obj.byte_size)
                    return obj.path_id
                detail.update(people=collection(d["_fakeNamesPeople"]), machine=collection(d["_fakeNamesScp914"]),
                              fallback=collection(d["_fallbackPrefix"]),
                              roles=[[r["Roles"],collection(r["Prefix"])] for r in d["_roleBasedPrefixes"]])
            elif kind == "SerialNumber":
                detail.update(length=d["_serialLen"], suffix=d["_suffixLen"])
            elif kind == "CustomRank":
                detail.update(count=len(d["_options"]))
            elif not kind.startswith("Custom"):
                detail.update({k[1:]: v for k,v in d.items() if k.startswith("_")})
    return dict(words=words, cards=cards)


if __name__ == "__main__":
    data = extract(Dump(Path(sys.argv[1]).resolve()))
    (OUTPUT / "keycards.json").write_text(json.dumps(data, indent=2) + "\n", encoding="utf8", newline="\n")
