"""Export ItemPickupBase colliders in pickup-local space for Physics.OverlapBox."""
import json
import sys
from math import hypot
from pathlib import Path

from dump import Dump
from items import extract
from UnityPy.helpers.MeshHelper import MeshHandler
from geometry import BASIS, IDENTITY, OUTPUT, add, apply, compose, material, mul, rotate, xyz


def colliders(go, pos=(0, 0, 0), rot=IDENTITY, matrix=BASIS, root=True, nested=True):
    """Without `nested`, children with their own Rigidbody are left out."""
    if not go.m_IsActive and not root:
        return
    components = [c.component for c in go.m_Component]
    if not root and not nested and any(c.type.name == "Rigidbody" for c in components):
        return
    t = next(c.read() for c in components if c.type.name in ("Transform", "RectTransform"))
    q = IDENTITY if root else (*xyz(t.m_LocalRotation), t.m_LocalRotation.w)
    if not root:
        pos = add(pos, apply(matrix, xyz(t.m_LocalPosition)))
    rot = compose(rot, q)
    matrix = tuple(apply(matrix, rotate(q, mul(axis, xyz(t.m_LocalScale)))) for axis in BASIS)
    scale = tuple(hypot(*v) for v in matrix)
    for c in components:
        if not c.type.name.endswith("Collider"):
            continue
        a = c.read()
        if not a.m_Enabled:
            continue
        # Layer (bit 5 marks a trigger) and physics.json material index.
        contact = [go.m_Layer | int(bool(a.m_IsTrigger)) << 5, material(a)]
        if c.type.name == "MeshCollider":
            assert a.m_Convex
            mesh = MeshHandler(a.m_Mesh.read())
            mesh.process()
            yield [pos, IDENTITY, {"Hull": [apply(matrix, v) for v in mesh.m_Vertices]}, *contact]
            continue
        center = add(pos, apply(matrix, xyz(a.m_Center)))
        if c.type.name == "BoxCollider":
            shape = {"Box": [v / 2 for v in mul(scale, xyz(a.m_Size))]}
        elif c.type.name == "SphereCollider":
            shape = {"Sphere": max(scale) * a.m_Radius}
        else:
            assert c.type.name == "CapsuleCollider"
            axis = a.m_Direction
            radius = max(v for i, v in enumerate(scale) if i != axis) * a.m_Radius
            shape = {"Capsule": [axis, max(0, scale[axis] * a.m_Height / 2 - radius), radius]}
        yield [center, rot, shape, *contact]
    for child in t.m_Children:
        yield from colliders(child.read().m_GameObject.read(), pos, rot, matrix, False, nested)


if __name__ == "__main__":
    dump = Dump(Path(sys.argv[1]).resolve())
    objects = dump.files["resources.assets"].objects
    ids = {v["pickup"] for v in json.loads((OUTPUT / "items.json").read_text()).values() if "pickup" in v}
    result = {}
    for p in json.loads((OUTPUT / "prefabs.json").read_text(encoding="utf8")):
        if p["file"] == "resources.assets" and (p["assetId"] in ids or any(
                b["class"].endswith(("Pickup", "Projectile", "Grenade")) for b in p["behaviours"])):
            result[p["assetId"]] = list(colliders(objects[p["pathId"]].read()))
    assert ids <= result.keys()
    # FirearmPickup instantiates Template.WorldModel under the shared pickup.
    models = {}
    extract(dump, models)
    for kind, model in models.items():
        result[-kind] = list(colliders(model))
        assert result[-kind], model.m_Name
    (OUTPUT / "pickup_colliders.json").write_text(json.dumps(result, sort_keys=True) + "\n")
    rigidbodies = {}
    for p in json.loads((OUTPUT / "prefabs.json").read_text(encoding="utf8")):
        if p["file"] != "resources.assets" or p["assetId"] not in result:
            continue
        for entry in objects[p["pathId"]].read().m_Component:
            if entry.component.type.name == "Rigidbody":
                rb = entry.component.deref().read_typetree()
                rigidbodies[p["assetId"]] = [rb["m_Mass"], rb["m_LinearDamping"], rb["m_AngularDamping"]]
    (OUTPUT / "pickup_bodies.json").write_text(json.dumps(rigidbodies, sort_keys=True) + "\n", newline="\n")
