"""Export HitboxIdentity colliders of every role model, posed by its idle clip.

Shapes are local to the owner's transform: FirstPersonMovementModule.SetModel
parents the model to the hub with the template's local pose.
"""
import json
import struct
import sys
from math import cos, hypot, sin, sqrt
from pathlib import Path
from zlib import crc32

from dump import Dump, OUTPUT, PPtr
from geometry import BASIS, IDENTITY, add, apply, compose, mul, rotate, xyz

# HumanTrait.MuscleFromBone: (human bone, x twist, y, z) in Avatar bone order.
MUSCLES = [
    (7, 2, 1, 0), (8, 5, 4, 3), (9, 8, 7, 6), (10, 11, 10, 9), (11, 14, 13, 12),
    (1, 23, 22, 21), (3, 25, None, 24), (5, None, 27, 26), (20, None, None, 28),
    (2, 31, 30, 29), (4, 33, None, 32), (6, None, 35, 34), (21, None, None, 36),
    (12, None, 38, 37), (14, 41, 40, 39), (16, 43, None, 42), (18, None, 45, 44),
    (13, None, 47, 46), (15, 50, 49, 48), (17, 52, None, 51), (19, None, 54, 53),
]
ROOT, MUSCLE = 7, 42
heads = {}
# Idle state of the base layer when it is not simply the first idle clip.
IDLE = {"SCP-096 Model": "SCP-096|C.096_DIdle.F", "SCP-096 Model Halloween": "SCP-096|C.096_DIdle.F"}
# Other poses of a model, exported as "model@stance".
STANCES = {
    "SCP-096": {"enraged": "SCP-096|C.096_AIdle.F", "charge": "SCP-096|C.096_AChrge.L", "cry": "SCP-096|C.096_Dtry1.F"},
    "SCP-939": {"focus": "939_crouched"},
    "SCP-953": {"hunt": "953_hunt_idle"},
}


def quat(q):
    return q["x"], q["y"], q["z"], q["w"]


def vec(v):
    return v["x"], v["y"], v["z"]


def conjugate(q):
    return -q[0], -q[1], -q[2], q[3]


def normalize(v):
    n = hypot(*v)
    return tuple(x / n for x in v)


def sub(a, b):
    return tuple(x - y for x, y in zip(a, b))


def cross(a, b):
    return a[1]*b[2]-a[2]*b[1], a[2]*b[0]-a[0]*b[2], a[0]*b[1]-a[1]*b[0]


def look(right, up):
    """Rotation whose Y axis is up and whose X axis is closest to right."""
    y = normalize(up)
    z = normalize(cross(right, y))
    x = cross(y, z)
    m = [[x[i], y[i], z[i]] for i in range(3)]
    trace = m[0][0] + m[1][1] + m[2][2]
    if trace > 0:
        s = 2 * sqrt(trace + 1)
        return (m[2][1]-m[1][2])/s, (m[0][2]-m[2][0])/s, (m[1][0]-m[0][1])/s, s/4
    i = max(range(3), key=lambda k: m[k][k])
    j, k = (i+1) % 3, (i+2) % 3
    s = 2 * sqrt(1 + m[i][i] - m[j][j] - m[k][k])
    q = [0, 0, 0, (m[k][j]-m[j][k])/s]
    q[i], q[j], q[k] = s/4, (m[j][i]+m[i][j])/s, (m[k][i]+m[i][k])/s
    return tuple(q)


def sample(clip):
    """Value of every curve at time zero, keyed by (path, typeID, attribute)."""
    data = clip["m_MuscleClip"]["m_Clip"]["data"]
    stream, dense = data["m_StreamedClip"], data["m_DenseClip"]
    values = [0.] * stream["curveCount"]
    raw = struct.pack(f"<{len(stream['data'])}I", *stream["data"])
    at = 0
    while at < len(raw):
        time, count = struct.unpack_from("<fi", raw, at)
        at += 8
        if time > 0:
            break
        for _ in range(count):
            index, *_, value = struct.unpack_from("<i4f", raw, at)
            values[index] = value
            at += 20
    values += dense["m_SampleArray"][:dense["m_CurveCount"]] + data["m_ConstantClip"]["data"]
    result, at = {}, 0
    for b in clip["m_ClipBindingConstant"]["genericBindings"]:
        size = {1: 3, 2: 4, 3: 3, 4: 3}[b["attribute"]] if b["typeID"] == 4 else 1
        result[b["path"], b["typeID"], b["attribute"]] = values[at:at+size]
        at += size
    assert at == len(values), (at, len(values))
    return result


def humanoid(avatar, curves):
    """Animator-space pose of each human bone from the muscle curves."""
    human = avatar["m_Human"]["data"]
    skeleton = human["m_Skeleton"]["data"]
    rest = human["m_SkeletonPose"]["data"]["m_X"]
    bones = human["m_HumanBoneIndex"]
    muscle = lambda i: curves.get((0, 95, MUSCLE + i), [0.])[0]

    def forward(rotations):
        pose = []
        for i, node in enumerate(skeleton["m_Node"]):
            t, q, s = vec(rest[i]["t"]), rotations.get(i, quat(rest[i]["q"])), vec(rest[i]["s"])
            if node["m_ParentId"] >= 0:
                p, r, k = pose[node["m_ParentId"]]
                t, q, s = add(p, rotate(r, mul(k, t))), compose(r, q), mul(k, s)
            pose.append((t, q, s))
        return pose

    def body(pose):
        """Center of mass and orientation Unity stores as the body transform."""
        at = lambda b: pose[bones[b]][0]
        mid = lambda a, b: mul(add(a, b), (.5, .5, .5))
        mass, center = 0, (0, 0, 0)
        for i, m in enumerate(human["m_HumanBoneMass"]):
            if m and bones[i] >= 0:
                axes = skeleton["m_AxesArray"][skeleton["m_Node"][bones[i]]["m_AxesId"]]
                p, q, _ = pose[bones[i]]
                # Bone axes point along X of the post-rotated frame.
                tip = add(p, rotate(compose(q, quat(axes["m_PostQ"])), (axes["m_Length"], 0, 0)))
                center = add(center, mul(mid(p, tip), (m, m, m)))
                mass += m
        legs, arms = mid(at(1), at(2)), mid(at(14), at(15))
        right = add(sub(at(2), at(1)), sub(at(15), at(14)))
        return tuple(c / mass for c in center), look(right, sub(arms, legs))

    reference = body(forward({}))
    rotations = {}
    for bone, *axes in MUSCLES:
        node = bones[bone]
        if node < 0:
            continue
        a = skeleton["m_AxesArray"][skeleton["m_Node"][node]["m_AxesId"]]
        angle = []
        for axis, index in zip("xyz", axes):
            v = 0 if index is None else muscle(index)
            limit = a["m_Limit"]
            v *= limit["m_Max"][axis] if v >= 0 else -limit["m_Min"][axis]
            angle.append(v * a["m_Sgn"][axis])
        swing = hypot(angle[1], angle[2])
        k = sin(swing / 2) / swing if swing else 0
        q = compose((0, angle[1]*k, angle[2]*k, cos(swing/2)),
                    (sin(angle[0]/2), 0, 0, cos(angle[0]/2)))
        rotations[node] = compose(compose(quat(a["m_PreQ"]), q), conjugate(quat(a["m_PostQ"])))
    pose = forward(rotations)
    center, orientation = body(pose)
    root = [curves[0, 95, ROOT + i][0] for i in range(7)]
    scale = human["m_Scale"]
    turn = compose(root[3:], conjugate(orientation))
    stored = human["m_RootX"]
    # The avatar's own rest center corrects the per-bone mass approximation.
    bias = rotate(conjugate(reference[1]), sub(vec(stored["t"]), reference[0]))
    move = sub(mul(root[:3], (scale,)*3), rotate(turn, add(center, rotate(orientation, bias))))
    error = (hypot(*sub(reference[0], vec(stored["t"]))),
             1 - abs(sum(a*b for a, b in zip(reference[1], quat(stored["q"])))))
    ids = avatar["m_AvatarSkeleton"]["data"]["m_ID"]
    return {ids[index]: (add(rotate(turn, pose[i][0]), move), compose(turn, pose[i][1]))
            for i, index in enumerate(avatar["m_HumanSkeletonIndexArray"]) if i}, error


def transform(go):
    return next(c.component.read() for c in go.m_Component
                if c.component.type.name in ("Transform", "RectTransform"))


def model(dump, obj, stance=None, clip=None):
    template = obj.parse_monobehaviour_head().m_GameObject.read()
    fields = obj.read_typetree(nodes=dump.tree(*dump.script(obj)), check_read=False)
    hardpoints = {h["m_PathID"]: i for i, h in enumerate(fields["Hardpoints"])}
    boxes, frames, secondary = {}, {}, []
    report = ""

    def walk(t, pos, rot, matrix, anim):
        nonlocal report
        go = t.m_GameObject.read()
        components = [c.component.deref() for c in go.m_Component]
        p, q, s = xyz(t.m_LocalPosition), (*xyz(t.m_LocalRotation), t.m_LocalRotation.w), xyz(t.m_LocalScale)
        world = None
        if anim:
            parent, curves, bones, (ap, ar, am) = anim
            path = f"{parent}/{go.m_Name}" if parent else go.m_Name
            key = crc32(path.encode())
            p = curves.get((key, 4, 1), p)
            q = curves.get((key, 4, 2), q)
            s = curves.get((key, 4, 3), s)
            anim = path, curves, bones, (ap, ar, am)
            if key in bones:
                bp, br = bones[key]
                world = add(ap, apply(am, bp)), compose(ar, br)
        parent_scale = tuple(hypot(*v) for v in matrix)
        pos, rot = add(pos, apply(matrix, p)), compose(rot, q)
        if world:
            pos, rot = world
            matrix = tuple(rotate(rot, mul(axis, mul(parent_scale, s))) for axis in BASIS)
        else:
            matrix = tuple(apply(matrix, rotate(q, mul(axis, s))) for axis in BASIS)
        frames[t.object_reader.path_id] = pos, rot, matrix
        for x in components:
            if x.type.name == "Animator":
                a = x.read()
                clips = [c.deref() for c in a.m_Controller.read().m_AnimationClips] if a.m_Controller else []
                names = [c.read().m_Name for c in clips]
                wanted = clip or IDLE.get(template.m_Name)
                pick = next((c for c, n in zip(clips, names)
                             if (n == wanted if wanted else "idle" in n.lower())), None)
                if pick is None:
                    report += " no idle clip"
                    continue
                curves, bones = sample(pick.read_typetree()), {}
                if a.m_Avatar and (0, 95, MUSCLE) in curves:
                    bones, error = humanoid(a.m_Avatar.deref().read_typetree()["m_Avatar"], curves)
                    report += " root error %.4f m %.5f" % error
                report += " " + pick.read().m_Name
                anim = "", curves, bones, (pos, rot, matrix)
            elif x.type.name == "MonoBehaviour" and dump.script(x)[1].endswith("SecondaryRigsSubcontroller"):
                secondary.extend(x.read_typetree(nodes=dump.tree(*dump.script(x)))["_secondaryBones"])
            elif x.type.name == "MonoBehaviour" and dump.script(x)[1] == "HitboxIdentity" \
                    and x.path_id in hardpoints:
                kind = x.read_typetree(nodes=dump.tree(*dump.script(x)))["_dmgMultiplier"]
                boxes[hardpoints[x.path_id]] = kind, t.object_reader.path_id, [
                    c.read() for c in components if c.type.name.endswith("Collider")]
        for child in t.m_Children:
            c = child.read()
            if c.m_GameObject.read().m_IsActive:
                walk(c, pos, rot, matrix, anim)

    walk(transform(template), (0, 0, 0), IDENTITY, BASIS, None)
    result = []
    targets = {b["Target"]["m_PathID"]: b["Original"]["m_PathID"] for b in secondary}
    for _, (kind, node, colliders) in sorted(boxes.items()):
        if node in targets:
            # SecondaryRigsSubcontroller.Match copies the original's pose.
            pos, rot, matrix = frames[targets[node]]
        else:
            pos, rot, matrix = frames[node]
        scale = tuple(hypot(*v) for v in matrix)
        shapes = []
        for a in colliders:
            if not a.m_Enabled:
                continue
            center = add(pos, apply(matrix, xyz(a.m_Center)))
            if a.object_reader.type.name == "BoxCollider":
                shape = {"Box": [v / 2 for v in mul(scale, xyz(a.m_Size))]}
            else:
                axis = a.m_Direction
                radius = max(v for i, v in enumerate(scale) if i != axis) * a.m_Radius
                shape = {"Capsule": [axis, max(0, scale[axis] * a.m_Height / 2 - radius), radius]}
            shapes.append([center, rot, shape])
        result.append([kind, pos, shapes])
    print(template.m_Name, len(result), report)
    # The two overlapping rigs of a model with a secondary rig share every shape.
    rounded = json.loads(json.dumps(result), parse_float=lambda v: round(float(v), 5))
    unique = []
    for box in rounded:
        if box not in unique:
            unique.append(box)
    # Scp096CharacterModel.Head, a transform under the head bone.
    key = f"{template.m_Name}@{stance}" if stance else template.m_Name
    head = obj.read_typetree(nodes=dump.tree(*dump.script(obj)), check_read=False).get("<Head>k__BackingField")
    if head:
        heads[key] = [round(v, 5) for v in frames[head["m_PathID"]][0]]
    return key, unique


if __name__ == "__main__":
    dump = Dump(Path(sys.argv[1]).resolve())
    resources = dump.files["resources.assets"]
    roles = json.loads((OUTPUT / "roles.json").read_text())
    names = {r["name"]: [int(k), 0] for k, r in roles.items()}
    names |= {v["name"]: [int(k), int(h)] for k, r in roles.items() for h, v in r["variants"].items()}
    models, assigned, roots = {}, {}, {}
    for obj in resources.objects.values():
        if obj.type.name != "MonoBehaviour" or not dump.script(obj)[1].endswith("MovementModule"):
            continue
        name = obj.parse_monobehaviour_head().m_GameObject.read().m_Name
        fields = obj.read_typetree(nodes=dump.tree(*dump.script(obj)), check_read=False)
        if "CharacterModelTemplate" not in fields or name not in names:
            print("skipped", name)
            continue
        pointer = fields["CharacterModelTemplate"]
        if name == "Scp953":
            # The serialized model is empty: Scp953DisguiseController applies the reveal form.
            reveal, = (o for o in resources.objects.values() if o.type.name == "MonoBehaviour"
                       and dump.script(o)[1].endswith(".Scp953RevealForm"))
            pointer = reveal.read_typetree(nodes=dump.tree(*dump.script(reveal)), check_read=False)["_modelTemplate"]
        template = PPtr(assetsfile=resources, **pointer).read()
        script = next(c.component.deref() for c in template.m_Component
                      if c.component.type.name == "MonoBehaviour"
                      and "Hardpoints" in c.component.deref().read_typetree(
                          nodes=dump.tree(*dump.script(c.component.deref())), check_read=False))
        if template.m_Name not in models:
            # Where the hub holds the root, the pivot of the model's scale.
            roots[template.m_Name] = [round(v, 5) for v in xyz(template.m_Component[0].component.read().m_LocalPosition)]
            models.update([model(dump, script)])
            for stance, clip in STANCES.get(template.m_Name.split(" ")[0], {}).items():
                models.update([model(dump, script, stance, clip)])
        role, holiday = names[name]
        assigned.setdefault(role, {})[holiday] = template.m_Name
    text = json.dumps({"roles": dict(sorted(assigned.items())), "models": models, "heads": heads, "roots": roots},
                      separators=(",", ":"), allow_nan=False)
    (OUTPUT / "hitboxes.json").write_text(text + "\n", encoding="utf8", newline="\n")
