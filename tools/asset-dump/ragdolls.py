"""Export the Rigidbodies, CharacterJoints and colliders of the DynamicRagdolls."""
import json
import sys
from pathlib import Path

from dump import Dump
from geometry import BASIS, IDENTITY, OUTPUT, add, apply, compose, mul, rotate, xyz
from pickup_colliders import colliders

# Prefabs whose LinkedRigidbodiesTransforms the server measures distances to.
# SCP-173 leaves that list empty and the other SCPs are plain BasicRagdolls.
DYNAMIC = ("DynamicRagdoll", "AutoHumanRagdoll", "Scp3114Ragdoll")
FLAMINGOS = {  # Scp1507Ragdoll.SpawnVariant, by RoleTypeId.
    "_regularVariants": 25,
    "_alphaVariants": 26,
    "_zombieVariants": 27,
    "_ntfVariants": 28,
    "_ciVariants": 29,
}


def compact(v):
    """Micrometers are plenty for the gib meshes, which dominate the file."""
    if isinstance(v, float):
        return round(v, 6)
    if isinstance(v, dict):
        return {k: compact(x) for k, x in v.items()}
    return [compact(x) for x in v] if isinstance(v, (list, tuple)) else v


def transform(go):
    return next(c.component.deref_parse_as_object() for c in go.m_Component
                if c.component.type.name in ("Transform", "RectTransform"))


def component(go, name):
    return next((c.component for c in go.m_Component if c.component.type.name == name), None)


def body(go, pos, rot, matrix):
    rb = component(go, "Rigidbody").deref().read_typetree()
    # m_IsKinematic is left out: Scp1507Ragdoll releases its gibs after spawning.
    assert rb["m_UseGravity"] and not rb["m_Constraints"], go.m_Name
    # colliders() applies the scale of `go` itself.
    local = xyz(transform(go).m_LocalScale)
    scale = [sum(v * v for v in axis) ** 0.5 / s for axis, s in zip(matrix, local)]
    basis = tuple(mul(axis, scale) for axis in BASIS)
    return {
        "name": go.m_Name,
        "position": pos,
        "rotation": rot,
        "mass": rb["m_Mass"],
        "damping": [rb["m_LinearDamping"], rb["m_AngularDamping"]],
        "colliders": list(colliders(go, matrix=basis, nested=False)),
    }


def joint(go, ids):
    pointer = component(go, "CharacterJoint")
    if pointer is None:
        return None
    j = pointer.deref().read_typetree()
    vec = lambda v: [v["x"], v["y"], v["z"]]
    assert vec(j["m_Anchor"]) == [0, 0, 0] and j["m_AutoConfigureConnectedAnchor"]
    assert not j["m_EnableCollision"]
    if j["m_EnableProjection"]: print("projection",go.m_Name,j["m_ProjectionDistance"],j["m_ProjectionAngle"])
    assert j["m_MassScale"] == j["m_ConnectedMassScale"] == 1
    limits = [j[k] for k in ("m_LowTwistLimit", "m_HighTwistLimit", "m_Swing1Limit", "m_Swing2Limit")]
    assert not any(v["bounciness"] for v in limits)
    return {
        "parent": ids.index(j["m_ConnectedBody"]["m_PathID"]),
        "axis": vec(j["m_Axis"]),
        "swing_axis": vec(j["m_SwingAxis"]),
        "preprocessing": bool(j["m_EnablePreprocessing"]),
        "limits": [v["limit"] for v in limits],
        "twist_spring": [j["m_TwistLimitSpring"]["spring"], j["m_TwistLimitSpring"]["damper"]],
        "swing_spring": [j["m_SwingLimitSpring"]["spring"], j["m_SwingLimitSpring"]["damper"]],
    }


def bodies(go, at_root=True):
    """Every active Rigidbody below `go`, posed relative to it."""
    found = []

    def walk(go, pos, rot, matrix, root):
        t = transform(go)
        if not root or not at_root:
            if not go.m_IsActive:
                return
            pos = add(pos, apply(matrix, xyz(t.m_LocalPosition)))
            q = (*xyz(t.m_LocalRotation), t.m_LocalRotation.w)
            rot = compose(rot, q)
            matrix = tuple(apply(matrix, rotate(q, mul(axis, xyz(t.m_LocalScale)))) for axis in BASIS)
        if component(go, "Rigidbody"):
            found.append((go, body(go, pos, rot, matrix)))
        for child in t.m_Children:
            walk(child.deref_parse_as_object().m_GameObject.read(), pos, rot, matrix, False)

    walk(go, (0, 0, 0), IDENTITY, BASIS, True)
    ids = [component(go, "Rigidbody").path_id for go, _ in found]
    for go, entry in found:
        entry["joint"] = joint(go, ids)
    return ids, [entry for _, entry in found]


if __name__ == "__main__":
    dump = Dump(Path(sys.argv[1]).resolve())
    objects = dump.files["resources.assets"].objects

    def behaviour(go, names):
        for c in go.m_Component:
            if c.component.type.name == "MonoBehaviour":
                script = dump.script(c.component.deref())
                if script[1].split(".")[-1] in names:
                    return c.component.deref().read_typetree(dump.tree(*script))
        return None

    used = {r["ragdoll"]["asset"] for r in json.loads((OUTPUT / "roles.json").read_text(encoding="utf8")).values() if r.get("ragdoll")}
    prefabs, flamingos = {}, {}
    for p in json.loads((OUTPUT / "prefabs.json").read_text(encoding="utf8")):
        if p["file"] != "resources.assets" or p["assetId"] not in used:
            continue
        go = objects[p["pathId"]].read()
        if flock := behaviour(go, ("Scp1507Ragdoll",)):
            for field, role in FLAMINGOS.items():
                flamingos[role] = [bodies(objects[v["m_PathID"]].read(), False)[1] for v in flock[field]]
        fields = behaviour(go, DYNAMIC)
        if not fields or not fields["LinkedRigidbodiesTransforms"]:
            continue
        ids, parts = bodies(go)
        assert sorted(ids) == sorted(v["m_PathID"] for v in fields["LinkedRigidbodies"]), go.m_Name
        for entry in parts:
            entry["hitbox"] = None
        for hitbox in fields["Hitboxes"]:
            parts[ids.index(hitbox["Target"]["m_PathID"])]["hitbox"] = hitbox["RelatedHitbox"]
        prefabs[p["assetId"]] = parts
    bones = []
    for o in objects.values():
        if o.type.name == "MonoBehaviour" and dump.script(o)[1].endswith("Scp3114RagdollToBonesConverter"):
            for v in o.read_typetree(dump.tree(*dump.script(o)))["_boneParts"]:
                go = objects[v["m_PathID"]].read()
                t = transform(go)
                # Instantiated under the ragdoll root with its own scale.
                q = (*xyz(t.m_LocalRotation), t.m_LocalRotation.w)
                matrix = tuple(rotate(q, mul(axis, xyz(t.m_LocalScale))) for axis in BASIS)
                bones.append(body(go, xyz(t.m_LocalPosition), q, matrix))
    result = {"prefabs": prefabs, "flamingos": flamingos, "bones": bones}
    (OUTPUT / "ragdolls.json").write_text(json.dumps(compact(result), sort_keys=True, separators=(",", ":")) + "\n", newline="\n")
