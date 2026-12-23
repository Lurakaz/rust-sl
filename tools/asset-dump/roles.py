"""Extract role templates: health, ragdolls, Hume Shield controllers and subroutine order."""
import json
import sys
from pathlib import Path
from dump import Dump, OUTPUT, PPtr, TypeTreeNode

# Roles that hardcode RoleTypeId instead of serializing it.
FIXED_IDS = {
    "PlayerRoles.NoneRole": -1, "PlayerRoles.Spectating.SpectatorRole": 2,
    "PlayerRoles.PlayableScps.Scp079.Scp079Role": 7, "PlayerRoles.Spectating.OverwatchRole": 21,
    "PlayerRoles.Filmmaker.FilmmakerRole": 22, "PlayerRoles.DestroyedRole": 24,
    "PlayerRoles.ChaosCar.ChaosCarRole": 31,
}


def finite(value):
    return value if abs(value) != float("inf") else None


def extract(dump):
    resources = dump.files["resources.assets"]
    prefabs = json.loads((OUTPUT / "prefabs.json").read_text(encoding="utf8"))
    behaviours = {(p["file"], b["pathId"]): p for p in prefabs for b in p["behaviours"]}

    def fields(obj):
        # Some roles end with managed references. Read only the plain prefix.
        nodes = dump.tree(*dump.script(obj)).m_Children
        end = next((i for i, n in enumerate(nodes) if n.m_Name == "references"), len(nodes))
        return obj.read_typetree(nodes=TypeTreeNode(0, "MonoBehaviour", "Base", 0, 0, nodes[:end]),
                                 check_read=False)

    def deref(ptr):
        if not ptr or ptr["m_PathID"] == 0:
            return None
        return PPtr(assetsfile=resources, **ptr).deref()

    def ragdoll(ptr):
        obj = deref(ptr)
        if obj is None:
            return None
        prefab = behaviours[obj.assets_file.name, obj.path_id]
        t = prefab["transform"]
        return dict(asset=prefab["assetId"], name=prefab["name"], cls=dump.script(obj)[1],
                    position=list(t["localPosition"].values()), rotation=list(t["localRotation"].values()),
                    scale=list(t["localScale"].values()))

    def hume(ptr):
        obj = deref(ptr)
        if obj is None:
            return None
        a = fields(obj)
        record = dict(cls=dump.script(obj)[1].split(".")[-1])
        if "ShieldOverHealth" in a:
            # Unity treats infinite tangents as steps. JSON has no infinity, so they become null.
            record.update(curve=[[finite(k[f]) for f in ("time", "value", "inSlope", "outSlope")]
                                 for k in a["ShieldOverHealth"]["m_Curve"]],
                          regen=a["RegenerationRate"], cooldown=a["RegenerationCooldown"])
        if "_shieldBreakSound" in a:
            record["breakSound"] = a["_shieldBreakSound"]["m_PathID"] != 0
        for key in ("_penaltyThresholdTime", "_humePenaltyDrainRatePercent"):
            if key in a:
                record[key[1:]] = a[key]
        return record

    def subroutines(ptr, damage):
        obj = deref(ptr)
        if obj is None:
            return []
        names = []
        for ptr in fields(obj)["AllSubroutines"]:
            sub = deref(ptr)
            name = dump.script(sub)[1].split(".")[-1]
            names.append(name)
            if name == "Scp3114DamageProcessor":
                a = fields(sub)
                damage.update(explosion=a["_explosionDamageMultiplier"],
                              disguisedShield=a["_disguisedHumeShieldDamageMultiplier"],
                              disguisedHealth=a["_disguisedBaseHealthDamageMultiplier"])
            if name == "Scp953EssenceController":
                damage["regenDelay"] = fields(sub)["<RegenerationActivateCountdown>k__BackingField"]
        return names

    def role(obj):
        a = fields(obj)
        name = dump.script(obj)[1]
        key = a.get("_roleId", a.get("_roleTypeId", FIXED_IDS.get(name)))
        go = obj.parse_monobehaviour_head().m_GameObject.read()
        damage = {}
        if "_armorEfficacy" in a:
            damage["armor"] = a["_armorEfficacy"]
        if "<RegularDisguisedDamageScale>k__BackingField" in a:
            damage.update(disguised=a["<RegularDisguisedDamageScale>k__BackingField"],
                          early=a["<RoundStartDisguiseDamageScale>k__BackingField"])
        subs = subroutines(a.get("<SubroutineModule>k__BackingField"), damage)
        return key, a, dict(cls=name.split(".")[-1], name=go.m_Name, active=go.m_IsActive,
                            health=a.get("_maxHealth"), ragdoll=ragdoll(a.get("<Ragdoll>k__BackingField")),
                            hume=hume(a.get("<HumeShieldModule>k__BackingField")),
                            subroutines=subs, **({"damage": damage} if damage else {}))

    db, = (o for o in resources.objects.values() if o.type.name == "MonoBehaviour"
           and dump.script(o)[1] == "FastResources.FastResourcesDatabase")
    pairs = fields(db)["_resources"]
    roles = {}
    for pair in pairs:
        if not pair["TypeName"].startswith("PlayerRoles.PlayerRoleBase,"):
            continue
        for ptr in pair["Resources"]:
            key, a, record = role(deref(ptr))
            module = deref(a.get("<VariantsModule>k__BackingField"))
            variants = {}
            if module is not None:
                for v in fields(module)["_variants"]:
                    _, _, variant = role(deref(v["<Result>k__BackingField"]))
                    variants[v["<Holiday>k__BackingField"]] = variant
            record["variants"] = variants
            assert key not in roles, key
            roles[key] = record
    return dict(sorted(roles.items()))


if __name__ == "__main__":
    data = extract(Dump(Path(sys.argv[1]).resolve()))
    text = json.dumps(data, separators=(",", ":"), allow_nan=False)
    (OUTPUT / "roles.json").write_text(text + "\n", encoding="utf8", newline="\n")
    print(len(data), "roles")
