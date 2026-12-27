"""Export prefab-local collision shapes and indexed Unity meshes."""
import json
import struct
from itertools import product
from math import dist, hypot
from collections import Counter
from functools import cache
from UnityPy.helpers.MeshHelper import MeshHandler
from dump import OUTPUT


def xyz(v):
    return (v.x, v.y, v.z)


def add(a, b):
    return tuple(x+y for x, y in zip(a, b))


def mul(a, b):
    return tuple(x*y for x, y in zip(a, b))


def rotate(q, v):
    x, y, z, w = q
    a, b, c = v
    i, j, k = y*c-z*b, z*a-x*c, x*b-y*a
    return (a+2*(w*i+y*k-z*j), b+2*(w*j+z*i-x*k), c+2*(w*k+x*j-y*i))


def compose(q, r):
    a, b, c, d = q
    x, y, z, w = r
    return (d*x+a*w+b*z-c*y, d*y+b*w+c*x-a*z, d*z+c*w+a*y-b*x, d*w-a*x-b*y-c*z)


BASIS = ((1,0,0),(0,1,0),(0,0,1))
IDENTITY = (0,0,0,1)


def apply(matrix, v):
    return tuple(sum(mul(row, v)) for row in zip(*matrix))


def validate(chain, center, matrix, position):
    # Independently transform the center and the unit box from leaf to root.
    for offset in [(0,0,0), *product((-1,1), repeat=3)]:
        point = add(center, offset)
        for p, r, scale in chain:
            point = add(p, rotate(r, mul(scale, point)))
        assert dist(point, add(position, apply(matrix, offset))) < 1e-5


# PhysicsMaterial assets referenced by colliders. Index 0 is Unity's default
# material, used when both the collider and PhysicsManager leave it empty.
MATERIALS = ("", "Grenade", "_PhysMat_MagClutter-nextbounce", "MaxFriction", "018", "Ice", "WeaponRack", "ZeroFriction")


def material(collider):
    return MATERIALS.index(collider.m_Material.read().m_Name if collider.m_Material else "")


def export_physics(dump, settings):
    """physics.json: materials by index and the layer collision matrix."""
    found = {}
    for file in dump.files.values():
        for obj in file.objects.values():
            if obj.type.name in ("PhysicMaterial", "PhysicsMaterial"):
                m = obj.read_typetree()
                values = [m["m_DynamicFriction"], m["m_StaticFriction"], m["m_Bounciness"],
                          m["m_FrictionCombine"], m["m_BounceCombine"]]
                assert found.setdefault(m["m_Name"], values) == values, m["m_Name"]
    assert not settings["PhysicsManager"]["m_DefaultMaterial"]["m_PathID"]
    result = {"materials": [[0.6, 0.6, 0.0, 0, 0], *(found[n] for n in MATERIALS[1:])],
              "collisions": settings["PhysicsManager"]["m_LayerCollisionMatrix"]}
    (OUTPUT / "physics.json").write_text(json.dumps(result) + "\n", newline="\n")


def unspawned_clutter(dump, file):
    """GameObjects that ClutterSpawner.GenerateClutter removes when no holiday is active.

    Mostly seasonal props. Their placeholders in the room prefabs are solid."""
    removed = set()
    for obj in file.objects.values():
        if obj.type.name != "MonoBehaviour" or dump.script(obj)[1] != "ClutterSpawner":
            continue
        spawner = obj.read_typetree(nodes=dump.tree(*dump.script(obj)))
        for entry in spawner["clutters"]:
            holidays = entry["targetHolidays"]
            # HolidayType.None counts as active while there is no holiday.
            active = not holidays or 0 in holidays
            component = entry["clutterComponent"]["m_PathID"]
            if not component or entry["chanceToSpawn"] > 0 and active != bool(entry["invertTimespan"]):
                continue
            assert entry["clutterComponent"]["m_FileID"] == 0
            clutter = file.objects[component]
            fields = clutter.read_typetree(nodes=dump.tree(*dump.script(clutter)))
            removed.add(fields["m_GameObject"]["m_PathID"])
            removed.add(fields["holderObject"]["m_PathID"])
    return removed - {0}


def export(dump, roots, walls, door_leaves, interactables, variants, rigs):
    managers = dump.files["globalgamemanagers"].objects.values()
    settings = {o.type.name: o.read_typetree() for o in managers
                if o.type.name in ("TagManager", "PhysicsManager")}
    export_physics(dump, settings)
    player = settings["TagManager"]["layers"].index("Player")
    ray_layers = {"Door": 16, "VisionBlocker": 32, "Glass": 64, "ScpOnly": 128}
    mask = settings["PhysicsManager"]["m_LayerCollisionMatrix"][player]
    contact = settings["PhysicsManager"]["m_DefaultContactOffset"]
    layers = settings["TagManager"]["layers"]
    assert settings["PhysicsManager"]["m_QueriesHitTriggers"]
    names = {key: dump.files[file].objects[go].read().m_Name
             for (file, go), (key, _, _) in door_leaves.items()}
    blobs = bytearray()
    counts = Counter()
    records = []
    meshes = {}

    def bake(ident, vertices, faces=()):
        if ident not in meshes:
            meshes[ident] = len(blobs)
            points = list(vertices)
            blobs.extend(struct.pack("<II", len(points), len(faces)))
            for v in points:
                blobs.extend(struct.pack("<3f", *v))
            for f in faces:
                blobs.extend(struct.pack("<3I", *f))
        return meshes[ident]

    batches = [(f, m, {}, None) for f, m in roots.items()]
    batches += [(f, m, o, next(iter(m.values()))) for f, m, o in variants]
    for file, mapping, overrides, context in batches:
        for root, key in mapping.items():
            names[key] = file.objects[root].read().m_Name
        clutter = unspawned_clutter(dump, file)
        @cache
        def pose(go_id):
            go = file.objects[go_id].read()
            if go_id in mapping:
                scale = xyz(go.m_Component[0].component.read().m_LocalScale)
                root = (0,0,0), IDENTITY, scale
                return mapping[go_id], (0,0,0), IDENTITY, tuple(mul(v, scale) for v in BASIS), 0, (root,)
            if go_id in clutter or not go.m_IsActive and (file.name != "resources.assets" or go_id not in walls):
                return
            t = go.m_Component[0].component.read()
            if not t.m_Father:
                return
            parent = pose(t.m_Father.read().m_GameObject.path_id)
            if not parent:
                return
            key, pos, q, matrix, wall, chain = parent
            r = t.m_LocalRotation
            local = xyz(t.m_LocalPosition), (*xyz(r), r.w), xyz(t.m_LocalScale)
            if go_id in overrides:
                local = (*local[:2], overrides[go_id])
            p, r, scale = local
            columns = tuple(apply(matrix, rotate(r, mul(scale, v))) for v in BASIS)
            return (key, add(pos, apply(matrix, p)), compose(q, r), columns,
                    walls.get(go_id, wall) if file.name == "resources.assets" else 0,
                    (local, *chain))

        @cache
        def interactable(go_id):
            # TryGetComponentInParent<InteractableCollider>.
            go = file.objects[go_id].read()
            if any(entry.component.type.name == "MonoBehaviour" and
                   dump.script(entry.component.deref())[1].split(".")[-1] in interactables
                   for entry in go.m_Component if entry.component):
                return True
            father = go.m_Component[0].component.read().m_Father
            return bool(father) and go_id not in mapping and interactable(father.read().m_GameObject.path_id)

        for obj in file.objects.values():
            kind = obj.type.name
            if kind not in ("BoxCollider", "CapsuleCollider", "SphereCollider", "MeshCollider", "TerrainCollider"):
                continue
            c = obj.read()
            if not c.m_Enabled:
                continue
            go = c.m_GameObject.read()
            flags = int(go.m_Layer == 0) | (2 if not c.m_IsTrigger and mask & (1 << go.m_Layer) else 0)
            flags |= ray_layers.get(settings["TagManager"]["layers"][go.m_Layer], 0)
            tr = pose(c.m_GameObject.path_id)
            if interactable(c.m_GameObject.path_id):
                flags |= 4
            layer = go.m_Layer | (int(bool(c.m_IsTrigger)) << 5)
            if layers[go.m_Layer] in ("CCTV", "Hitbox"):
                layer |= 64
            if any(e.component.type.name == "MonoBehaviour" and
                   dump.script(e.component.deref())[1].endswith("PitKiller") for e in go.m_Component if e.component):
                layer |= 128
            if not tr:
                continue
            key, pos, q, matrix, wall, chain = tr
            # KeycardPickup.ProcessCollision reads the KeycardButton next to the collider.
            if any(e.component.type.name == "MonoBehaviour" and
                   dump.script(e.component.deref())[1].endswith("KeycardButton") for e in go.m_Component if e.component):
                counts["keycard buttons"] += 1
                wall |= 128
            if kind == "BoxCollider":
                passable = go.m_Layer == 14
                t = go.m_Component[0].component.read()
                while t:
                    door = door_leaves.get((file.name, t.m_GameObject.path_id))
                    if door:
                        passable = go.m_Layer in (14, 27) and door[2]
                        if obj.path_id not in door[1] and not any(
                            e.component.type.name == "MonoBehaviour" and
                            dump.script(e.component.deref())[1].endswith("ButtonVariant")
                            for e in go.m_Component):
                            key = door[0]
                        break
                    t = t.m_Father.read() if t.m_Father else None
                if passable:
                    flags |= 8
            size = tuple(hypot(*v) for v in matrix)
            if min(size) < 1e-7:
                continue
            center = xyz(c.m_Center) if hasattr(c, "m_Center") else (0,0,0)
            pos = add(pos, apply(matrix, center))
            validate(chain, center, matrix, pos)
            if file.name == "sharedassets2.assets" and obj.path_id == 323981:
                assert go.m_Name == "Wall (3)"
                assert dist(pos, (5.67487636, 11.99975687, -14.38188697)) < 1e-5
            # Columns must match the composed rotation, including reflected axes.
            aligned = all(min(dist(column, mul(rotate(q, v), (sign*length,)*3))
                              for sign in (-1,1)) < 2e-6*length
                          for column, v, length in zip(matrix, BASIS, size))
            if kind == "BoxCollider":
                if aligned:
                    shape = (0, *mul(size, xyz(c.m_Size)))
                else:
                    half = mul(xyz(c.m_Size), (0.5,)*3)
                    corners = (apply(matrix, mul(half, v)) for v in product((-1,1), repeat=3))
                    shape = (4, bake((matrix, half), corners), 1,1,1)
                    q = IDENTITY
                    counts["affine boxes"] += 1
            elif kind in ("SphereCollider", "CapsuleCollider"):
                axis = getattr(c,"m_Direction",1)
                # Unity scales a sphere by the largest axis, and a capsule
                # radius by the larger of the two transverse axes.
                if kind == "SphereCollider":
                    shape = (1, c.m_Radius * max(size))
                else:
                    radius = c.m_Radius * max(x for i, x in enumerate(size) if i != axis)
                    shape = (2, axis, max(0, c.m_Height*size[axis]/2-radius), radius)
            elif kind == "TerrainCollider":
                h = c.m_TerrainData.deref().read_typetree()["m_Heightmap"]
                assert not h["m_Holes"] and aligned
                shape = (5, len(blobs), h["m_Resolution"], *mul(size,h["m_Scale"].values()))
                blobs.extend(struct.pack(f"<{len(h['m_Heights'])}h", *h["m_Heights"]))
            else:
                # ProBuilderMesh.ToMesh populates MeshCollider.sharedMesh at runtime.
                mesh = c.m_Mesh.deref() if c.m_Mesh else next((
                    e.component.deref() for e in go.m_Component
                    if e.component.type.name == "MonoBehaviour" and
                    dump.script(e.component.deref())[1].endswith(".ProBuilderMesh")), None)
                if mesh is None:
                    continue
                # The scale stays apart: PhysX orders the triangles by where they are without it.
                signs = [1 if dist(column, mul(rotate(q, v), (length,)*3)) < 2e-6*length else -1
                         for column, v, length in zip(matrix, BASIS, size)]
                ident = (mesh.assets_file.name, mesh.path_id, None if aligned else matrix)
                if ident not in meshes:
                    if not c.m_Mesh:
                        fields = mesh.read_typetree(nodes=dump.tree(*dump.script(mesh)))
                        vertices = [tuple(v[k] for k in "xyz") for v in fields["m_Positions"]]
                        faces = []
                        for face in fields["m_Faces"]:
                            indices = iter(face["m_Indexes"])
                            faces.extend(zip(indices, indices, indices, strict=True))
                        if not faces:
                            continue
                        assert all(0 <= i < len(vertices) for tri in faces for i in tri)
                        counts["ProBuilderMesh"] += 1
                    else:
                        data = MeshHandler(mesh.read())
                        data.process()
                        if not data.m_Vertices:
                            assert not data.src.m_LocalAABB.m_Extent.x and not data.src.m_IndexBuffer
                            counts["empty"] += 1
                            continue
                        vertices = data.m_Vertices
                        faces = [f for group in data.get_triangles() for f in group]
                    if not aligned:
                        if sum(scale < 0 for _, _, scales in chain for scale in scales) % 2:
                            faces = [(a,d,b) for a,b,d in faces]
                        vertices = [apply(matrix, v) for v in vertices]
                        counts["affine meshes"] += 1
                    bake(ident, vertices, faces)
                if aligned:
                    shape = (4 if c.m_Convex else 3, meshes[ident], *mul(size, signs))
                else:
                    shape = (4 if c.m_Convex else 3, meshes[ident], 1,1,1)
                    q = IDENTITY
            counts[kind] += 1
            tag, *args = shape
            rig, bone, box = rigs.bones.get((context, file.name, c.m_GameObject.path_id), (0xFFFF, -1, -1))
            if kind != "BoxCollider":
                box = -1
            assert box < 0 or shape[0] == 0
            records.append(struct.pack("<IBBBBHBB7f", key, flags, layer, wall, tag | (material(c) << 4),
                                       rig, bone & 0xFF, box & 0xFF, *pos, *q)
                           + struct.pack(("<II3f" if tag==5 else "<I3f" if tag in (3,4)
                                          else f"<{len(args)}f"), *args))
        pose.cache_clear()
    print(counts, len(meshes), "distinct meshes")
    header = bytearray(struct.pack("<4sfI", b"SLG4", contact, len(names)))
    for key, name in sorted(names.items()):
        raw = name.encode("utf8")
        header.extend(struct.pack("<IH", key, len(raw)) + raw)
    (OUTPUT / "geometry.bin").write_bytes(header + struct.pack("<I", len(records)) + b"".join(records) + blobs)
