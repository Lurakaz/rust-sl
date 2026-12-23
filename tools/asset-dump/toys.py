"""Export the AdminToys prefabs and PrimitiveToyMeshPair meshes to toys.json."""
import json
import sys
from pathlib import Path

from UnityPy.classes import PPtr
from UnityPy.helpers.MeshHelper import MeshHandler

from dump import Dump, OUTPUT
from pickup_colliders import colliders
from geometry import BASIS, IDENTITY, add, apply, compose, mul, rotate, xyz


def fields(dump, obj):
    return obj.read_typetree(nodes=dump.tree(*dump.script(obj)))


def scripts(dump, go):
    for entry in go.m_Component:
        obj = entry.component.deref()
        if obj.type.name == "MonoBehaviour":
            yield obj, dump.script(obj)[1]


def walk(go, pos=(0, 0, 0), rot=IDENTITY, matrix=BASIS, root=True):
    """Yield every active GameObject with its root-local pose."""
    if not go.m_IsActive:
        return
    t = go.m_Component[0].component.read()
    if not root:
        q = (*xyz(t.m_LocalRotation), t.m_LocalRotation.w)
        pos = add(pos, apply(matrix, xyz(t.m_LocalPosition)))
        rot = compose(rot, q)
        matrix = tuple(apply(matrix, rotate(q, mul(axis, xyz(t.m_LocalScale)))) for axis in BASIS)
    yield go, pos, rot
    for child in t.m_Children:
        yield from walk(child.read().m_GameObject.read(), pos, rot, matrix, False)


def meshes(dump):
    result = {}
    for file in dump.files.values():
        for obj in file.objects.values():
            if obj.type.name != "MonoBehaviour" or not dump.script(obj)[1].endswith("PrimitiveToyMeshPair"):
                continue
            pair = fields(dump, obj)
            mesh = MeshHandler(PPtr(assetsfile=file, **pair["Mesh"]).deref().read())
            mesh.process()
            result[pair["Type"]] = [mesh.m_Vertices, [f for g in mesh.get_triangles() for f in g]]
    return result


if __name__ == "__main__":
    dump = Dump(Path(sys.argv[1]).resolve())
    objects = dump.files["resources.assets"].objects
    toys = {}
    for p in json.loads((OUTPUT / "prefabs.json").read_text(encoding="utf8")):
        name = next((b["class"] for b in p["behaviours"] if b["class"].startswith("AdminToys.")), "")
        if p["file"] != "resources.assets" or not name or name.endswith("SpawnableCullingParent"):
            continue
        go = objects[p["pathId"]].read()
        toy = {"class": name.split(".")[-1], "name": go.m_Name, "colliders": list(colliders(go))}
        # Where StandardDistanceVerification measures each InteractableCollider.
        toy["buttons"] = {}
        for child, pos, rot in walk(go):
            for obj, script in scripts(dump, child):
                data = fields(dump, obj)
                if script == "Interactables.InteractableCollider":
                    offset = tuple(data["VerificationOffset"].values())
                    toy["buttons"][data["ColliderId"]] = add(pos, rotate(rot, offset))
                elif script == "AdminToys.ShootingTarget":
                    eye = PPtr(assetsfile=obj.assets_file, **data["_bullsEye"]).deref().path_id
                    toy["command"] = "Target" + data["_targetName"]
                elif script == "AdminToys.Scp079CameraToy":
                    toy["command"] = "Camera" + data["_commandName"]
                elif script.endswith(".Scp079Camera"):
                    toy["label"] = data["Label"]
                    toy["constraints"] = [list(data[f"{a}Axis"]["_constraints"].values())
                                          for a in ("Vertical", "Horizontal", "Zoom")]
        if name.endswith("ShootingTarget"):
            toy["bullseye"], = (pos for child, pos, _ in walk(go)
                                if child.m_Component[0].component.path_id == eye)
        toys[p["assetId"]] = toy
    result = {"toys": toys, "meshes": meshes(dump)}
    (OUTPUT / "toys.json").write_text(json.dumps(result, sort_keys=True) + "\n", newline="\n")
