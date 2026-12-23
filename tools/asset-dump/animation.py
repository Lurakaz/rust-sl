"""Sample the Animators that move colliders into rigid motions of their bones.

A rig is one AnimatorController layer driven by a bool. Bone motions are
expressed in the unscaled frame of the Animator: a point p that rests under
the bone moves to pivot + offset + rotation * (p - pivot).
"""
import json
import struct
from bisect import bisect_right
from itertools import product
from math import acos, cos, hypot, radians, sin, sqrt
from zlib import crc32

from dump import OUTPUT, PPtr
from geometry import BASIS, IDENTITY, add, apply, compose, mul, rotate, xyz

RATE = 32
TRANSFORM, GAME_OBJECT, BOX = 4, 1, 65
SIZES = {1: 3, 2: 4, 3: 3, 4: 3}
BOX_FIELDS = {crc32(f"{f}.{a}".encode()): (f, i) for f in ("m_Center", "m_Size") for i, a in enumerate("xyz")}


def conjugate(q):
    return -q[0], -q[1], -q[2], q[3]


def euler(degrees):
    """Quaternion.Euler: Z, then X, then Y."""
    x, y, z = (radians(v) / 2 for v in degrees)
    return compose((0, sin(y), 0, cos(y)), compose((sin(x), 0, 0, cos(x)), (0, 0, sin(z), cos(z))))


class Clip:
    """AnimationClip curves by (path hash, typeID, attribute)."""

    def __init__(self, obj):
        tree = obj.read_typetree()
        self.name = tree["m_Name"]
        muscle = tree["m_MuscleClip"]
        self.start = muscle["m_StartTime"]
        self.length = muscle["m_StopTime"] - self.start
        self.loop = bool(muscle["m_LoopTime"])
        data = muscle["m_Clip"]["data"]
        stream, self.dense = data["m_StreamedClip"], data["m_DenseClip"]
        self.constant = data["m_ConstantClip"]["data"]
        self.keys = [([], []) for _ in range(stream["curveCount"])]
        raw = struct.pack(f"<{len(stream['data'])}I", *stream["data"])
        at = 0
        while at < len(raw):
            time, count = struct.unpack_from("<fi", raw, at)
            at += 8
            for _ in range(count):
                index, *key = struct.unpack_from("<i4f", raw, at)
                times, values = self.keys[index]
                times.append(time)
                values.append(key)
                at += 20
        self.bindings, at = {}, 0
        for b in tree["m_ClipBindingConstant"]["genericBindings"]:
            size = SIZES[b["attribute"]] if b["typeID"] == TRANSFORM else 1
            self.bindings[b["path"], b["typeID"], b["attribute"]] = range(at, at + size)
            at += size
        assert at == len(self.keys) + self.dense["m_CurveCount"] + len(self.constant)

    def value(self, index, time):
        if index < len(self.keys):
            times, values = self.keys[index]
            i = max(bisect_right(times, time) - 1, 0)
            a, b, c, d = values[i]
            t = time - times[i] if times[i] > -1e30 else 0
            return ((a * t + b) * t + c) * t + d
        index -= len(self.keys)
        count = self.dense["m_CurveCount"]
        if index < count:
            at = (time - self.dense["m_BeginTime"]) * self.dense["m_SampleRate"]
            at = min(max(at, 0), self.dense["m_FrameCount"] - 1)
            i = min(int(at), self.dense["m_FrameCount"] - 2)
            a, b = (self.dense["m_SampleArray"][(i + k) * count + index] for k in (0, 1))
            return a + (b - a) * (at - i)
        return self.constant[index - count]

    def get(self, key, time):
        """Curve values at `time` seconds after the clip start, or None."""
        span = self.bindings.get(key)
        return span and tuple(self.value(i, time + self.start) for i in span)

    def rotation(self, path, time):
        q = self.get((path, TRANSFORM, 2), time)
        if q:
            n = hypot(*q)
            return tuple(v / n for v in q)
        angles = self.get((path, TRANSFORM, 4), time)
        return angles and euler(angles)


def local(t, overrides):
    r = t.m_LocalRotation
    scale = overrides.get(t.m_GameObject.path_id, xyz(t.m_LocalScale))
    return xyz(t.m_LocalPosition), (*xyz(r), r.w), scale


def columns(matrix, q, scale):
    return tuple(apply(matrix, rotate(q, mul(scale, v))) for v in BASIS)


def inverse(m):
    (a, b, c), (d, e, f), (g, h, i) = m
    det = a*(e*i-f*h) - b*(d*i-f*g) + c*(d*h-e*g)
    return tuple(tuple(v / det for v in row) for row in (
        (e*i-f*h, c*h-b*i, b*f-c*e), (f*g-d*i, a*i-c*g, c*d-a*f), (d*h-e*g, b*g-a*h, a*e-b*d)))


def quaternion(matrix):
    """Quaternion of a rotation given by its columns, and its largest error."""
    m = tuple(zip(*matrix))
    error = max(abs(sum(a*b for a, b in zip(matrix[i], matrix[j])) - (i == j)) for i, j in product(range(3), repeat=2))
    trace = m[0][0] + m[1][1] + m[2][2]
    if trace > 0:
        s = 2 * sqrt(trace + 1)
        q = [(m[2][1]-m[1][2])/s, (m[0][2]-m[2][0])/s, (m[1][0]-m[0][1])/s, s/4]
    else:
        i = max(range(3), key=lambda k: m[k][k])
        j, k = (i+1) % 3, (i+2) % 3
        s = 2 * sqrt(1 + m[i][i] - m[j][j] - m[k][k])
        q = [0, 0, 0, (m[k][j]-m[j][k])/s]
        q[i], q[j], q[k] = s/4, (m[j][i]+m[i][j])/s, (m[k][i]+m[i][k])/s
    return tuple(q), error


def rounded(values):
    result = [round(v, 5) + 0. for v in values]
    return [int(v) if v == int(v) else v for v in result]


class Rigs:
    """rigs.json, plus the (instance, bone, box) of every animated GameObject."""

    def __init__(self, dump):
        self.dump = dump
        self.rigs, self.ids = [], {}
        self.instances, self.known = [], {}
        # (context, file name, GameObject): (instance, bone or -1, box or -1).
        self.bones = {}

    def store(self, rig, frame):
        text = json.dumps(rig)
        if text not in self.ids:
            self.ids[text] = len(self.rigs)
            self.rigs.append(rig)
        self.instances.append([self.ids[text], *map(rounded, frame)])
        return len(self.instances) - 1

    def frame(self, t, overrides):
        """Root-relative position, rotation and linear columns of a transform."""
        chain = []
        while t.m_Father:
            chain.append(local(t, overrides))
            t = t.m_Father.read()
        pos, rot, matrix = (0, 0, 0), IDENTITY, columns(BASIS, IDENTITY, xyz(t.m_LocalScale))
        for p, q, s in reversed(chain):
            pos, rot, matrix = add(pos, apply(matrix, p)), compose(rot, q), columns(matrix, q, s)
        return pos, rot, matrix

    def scan(self, root, overrides):
        """Transforms below an animated root in its unscaled frame."""
        pos, rot, matrix = self.frame(root, overrides)
        back = conjugate(rot)
        nodes = {}

        def walk(t, path, parent, p, m):
            go = t.m_GameObject.path_id
            nodes[go] = dict(t=t, path=path, parent=parent, pos=p, matrix=m)
            for child in t.m_Children:
                c = child.read()
                cp, cq, cs = local(c, overrides)
                name = c.m_GameObject.read().m_Name
                walk(c, f"{path}/{name}" if path else name, go, add(p, apply(m, cp)), columns(m, cq, cs))

        walk(root, "", None, (0, 0, 0), tuple(rotate(back, v) for v in matrix))
        return (pos, rot), nodes

    def register(self, file, context, nodes, instance, used, boxes):
        """Attach every GameObject to its closest animated ancestor."""
        for go, node in nodes.items():
            at = go
            while at is not None and at not in used:
                at = nodes[at]["parent"]
            if at is not None or go in boxes:
                key = context, file.name, go
                assert key not in self.bones, (node["path"], key)
                self.bones[key] = instance, used.get(at, -1), boxes.get(go, -1)

    def probe(self, data, file, frame, nodes, used, overrides):
        """BasicDoor._stateMoveable and _stateStator in the Animator frame."""
        def point(ptr):
            t = PPtr(assetsfile=file, **ptr).deref().read()
            at = t.m_GameObject.path_id
            pos = rotate(conjugate(frame[1]), add(self.frame(t, overrides)[0], mul(frame[0], (-1,)*3)))
            while at is not None and at not in used:
                at = nodes[at]["parent"] if at in nodes else None
            return [used.get(at, -1), rounded(pos)]
        return [point(data["_stateMoveable"]), point(data["_stateStator"]),
                data["_stateMinDis"], data["_stateMaxDis"]]

    def animator(self, obj, names, data=None, context=None, overrides={}):
        """Instance of the layer of an Animator that reacts to the parameters `names`."""
        file = obj.assets_file
        key = context, file.name, obj.path_id, names
        if key in self.known:
            return self.known[key]
        animator = obj.read()
        controller = animator.m_Controller.deref()
        replaced = {}
        if controller.type.name == "AnimatorOverrideController":
            c = controller.read()
            replaced = {p.m_OriginalClip.path_id: p.m_OverrideClip.deref() for p in c.m_Clips if p.m_OverrideClip}
            controller = c.m_Controller.deref()
        tree = controller.read_typetree()
        params = {crc32(name.encode()): i for i, name in enumerate(names)}

        def transitions(state):
            result = []
            for t in state:
                t = t["data"]
                conditions = [[params[c["data"]["m_EventID"]], c["data"]["m_ConditionMode"], c["data"]["m_EventThreshold"]]
                              for c in t["m_ConditionConstantArray"]]
                result.append([t["m_DestinationState"], round(t["m_TransitionDuration"], 5),
                               bool(t["m_HasFixedDuration"]), round(t["m_TransitionOffset"], 5),
                               round(t["m_ExitTime"], 5) if t["m_HasExitTime"] else None, conditions])
                if t in anywhere:
                    assert not t["m_CanTransitionToSelf"]
            return result

        def events(machine):
            groups = [s["data"]["m_TransitionConstantArray"] for s in machine["m_StateConstantArray"]]
            return {c["data"]["m_EventID"] for group in groups + [machine["m_AnyStateTransitionConstantArray"]]
                    for t in group for c in t["data"]["m_ConditionConstantArray"]}
        machine, = (m["data"] for m in tree["m_Controller"]["m_StateMachineArray"] if events(m["data"]) & set(params))
        anywhere = [t["data"] for t in machine["m_AnyStateTransitionConstantArray"]]
        clips, index, states = [], {}, []
        for state in machine["m_StateConstantArray"]:
            s = state["data"]
            nodes = s["m_BlendTreeConstantArray"][0]["data"]["m_NodeArray"] if s["m_BlendTreeConstantArray"] else []
            clip = -1
            if nodes and nodes[0]["data"]["m_ClipID"] != 0xFFFFFFFF:
                ptr = PPtr(assetsfile=controller.assets_file, **tree["m_AnimationClips"][nodes[0]["data"]["m_ClipID"]])
                source = replaced.get(ptr.path_id) or ptr.deref()
                ident = source.assets_file.name, source.path_id
                if ident not in index:
                    index[ident] = len(clips)
                    clips.append(Clip(source))
                clip = index[ident]
            states.append([clip, round(s["m_Speed"], 5), transitions(s["m_TransitionConstantArray"])])
        transform = animator.m_GameObject.read().m_Component[0].component.read()
        frame, nodes = self.scan(transform, overrides)
        rig = self.bake(clips, nodes, data, file, frame, overrides)
        rig, used, boxes = rig
        rig.update(states=states, any=transitions(machine["m_AnyStateTransitionConstantArray"]),
                   start=machine["m_DefaultState"])
        instance = self.known[key] = self.store(rig, frame)
        self.register(file, context, nodes, instance, used, boxes)
        return instance

    def bake(self, clips, nodes, data, file, frame, overrides):
        hashes = {crc32(n["path"].encode()): go for go, n in nodes.items()}
        moving, boxes = [], []
        for go, node in nodes.items():
            path = crc32(node["path"].encode())
            if hashes[path] != go:
                continue
            if any((path, TRANSFORM, a) in c.bindings for c in clips for a in SIZES):
                moving.append(go)
            if any((path, BOX, a) in c.bindings for c in clips for a in BOX_FIELDS) and any(
                    c.component.type.name == "BoxCollider" for c in node["t"].m_GameObject.read().m_Component):
                boxes.append(go)
            if any(path == p and t == GAME_OBJECT for c in clips for p, t, _ in c.bindings) and self.solid(nodes, go):
                print("ignored m_IsActive curve of", node["path"])
        extra = [PPtr(assetsfile=file, **data[k]).deref().read().m_GameObject.path_id
                 for k in ("_stateMoveable", "_stateStator")] if data else []
        extra += [go for go in nodes if (file.name, go) in self.wanted]

        def needed(go):
            return self.solid(nodes, go) or any(self.under(nodes, e, go) for e in extra)
        steps = [max(int(c.length * RATE + .5), 1) for c in clips]
        times = [[c.length * i / n for i in range(n + 1)] for c, n in zip(clips, steps)]
        tracks = {go: [self.compact([self.motion(c, nodes, go, t, overrides) for t in span])
                       for c, span in zip(clips, times)] for go in moving if needed(go)}
        # Curves that keep the authored pose do not make a bone.
        used = [go for go, track in tracks.items() if any(t != [[0, 0, 0]] for t in track)]
        used = {go: i for i, go in enumerate(used)}
        bones = []
        for go in used:
            at = nodes[go]["parent"]
            while at is not None and at not in used:
                at = nodes[at]["parent"]
            bones.append([used.get(at, -1), rounded(nodes[go]["pos"])])
        result = []
        for i, clip in enumerate(clips):
            entry = dict(length=round(clip.length, 5), loop=clip.loop, bones=[], boxes=[])
            for go in used:
                entry["bones"].append(tracks[go][i])
            for go in boxes:
                entry["boxes"].append(self.compact([self.box(clip, nodes, go, t) for t in times[i]]))
            result.append(entry)
        rig = dict(bones=bones, clips=result)
        if data:
            rig["probe"] = self.probe(data, file, frame, nodes, used, overrides)
        return rig, used, {go: i for i, go in enumerate(boxes)}

    @staticmethod
    def compact(track):
        if all(v[3:] == [0, 0, 0, 1] for v in track):
            track = [v[:3] for v in track]
        return track[:1] if all(v == track[0] for v in track) else track

    @staticmethod
    def under(nodes, go, ancestor):
        while go is not None and go != ancestor:
            go = nodes[go]["parent"] if go in nodes else None
        return go is not None

    def solid(self, nodes, go):
        t = nodes[go]["t"]
        return any(c.component.type.name.endswith("Collider") for c in t.m_GameObject.read().m_Component
                   if c.component.type.name != "MonoBehaviour") \
            or any(self.solid(nodes, c.read().m_GameObject.path_id) for c in t.m_Children)

    def motion(self, clip, nodes, go, time, overrides):
        node = nodes[go]
        path = crc32(node["path"].encode())
        p0, q0, s0 = local(node["t"], overrides)
        p = clip.get((path, TRANSFORM, 1), time) or p0
        q = clip.rotation(path, time) or q0
        s = clip.get((path, TRANSFORM, 3), time) or s0
        if node["parent"] is None:
            # Animating the Animator's own transform moves it in its parent.
            pos, rot, matrix = self.frame(node["t"], overrides)
            back = conjugate(rot)
            parent = tuple(rotate(back, v) for v in self.parent_columns(node["t"], overrides))
        else:
            parent = nodes[node["parent"]]["matrix"]
        offset = apply(parent, add(p, mul(p0, (-1,)*3)))
        now, rest = columns(parent, q, s), columns(parent, q0, s0)
        # Columns of now * rest^-1.
        back = inverse(tuple(zip(*rest)))
        turn, error = quaternion(tuple(apply(now, column) for column in zip(*back)))
        # Rotations under a non-uniform scale shear the lock bars of heavy doors by about 2%.
        self.shear = max(self.shear, error)
        length = hypot(*turn)
        return rounded((*offset, *(v / length for v in turn)))

    def parent_columns(self, t, overrides):
        return self.frame(t.m_Father.read(), overrides)[2] if t.m_Father else BASIS

    def box(self, clip, nodes, go, time):
        """Animated BoxCollider center in the resting frame and half extents."""
        node = nodes[go]
        path = crc32(node["path"].encode())
        collider, = (c.component.read() for c in node["t"].m_GameObject.read().m_Component
                     if c.component.type.name == "BoxCollider")
        fields = dict(m_Center=list(xyz(collider.m_Center)), m_Size=list(xyz(collider.m_Size)))
        for attribute, (name, axis) in BOX_FIELDS.items():
            value = clip.get((path, BOX, attribute), time)
            if value:
                fields[name][axis] = value[0]
        scale = tuple(hypot(*v) for v in node["matrix"])
        return rounded((*add(node["pos"], apply(node["matrix"], fields["m_Center"])),
                        *mul(mul(scale, fields["m_Size"]), (.5,)*3)))

    wanted = ()
    shear = 0

    def roller(self, driver, fields, data):
        """RollerDoorDriver: poses over the door state and the state curves."""
        file = driver.assets_file
        key = None, file.name, driver.path_id, ""
        if key in self.known:
            return self.known[key]
        ref = lambda ptr: PPtr(assetsfile=file, **ptr).deref().read()
        door = PPtr(assetsfile=file, **data["m_GameObject"]).deref().read().m_Component[0].component.read()
        frame, nodes = self.scan(door, {})
        place = lambda ptr: nodes[ref(ptr).m_GameObject.path_id]["pos"]
        turn = lambda t: compose(conjugate(frame[1]), self.frame(t, {})[1])
        segments = [ref(s) for s in fields["_segments"]]
        holder = ref(fields["_holderRoot"])
        bottom, start, finish, end = (place(fields[k]) for k in (
            "_bottomRefPoint", "_startTurnRefPoint", "_finishTurnRefPoint", "_endpointRefPoint"))
        axis = rotate(turn(ref(fields["_startTurnRefPoint"])), (0, 0, 1))
        sub = lambda a, b: tuple(x - y for x, y in zip(a, b))
        flat = lambda v: hypot(v[0], v[2])
        # The door frame keeps the world's up axis.
        up = rotate(conjugate(frame[1]), (0, 1, 0))
        assert abs(up[1] - 1) < 1e-4, up
        center = add(start, (finish[0]-start[0], 0, finish[2]-start[2]))
        arc = hypot(*sub(start, center)) * 3.14159274 / 2
        rise, run = abs(bottom[1] - start[1]), flat(sub(finish, end))
        total = arc + rise + run
        first = rise / total
        second = first + arc / total
        angle = lambda a, b: acos(max(-1, min(1, sum(x*y for x, y in zip(a, b)) / hypot(*a) / hypot(*b))))

        def rest(t):
            y = nodes[t.m_GameObject.path_id]["pos"]
            if y[1] < start[1]:
                return (y[1] - bottom[1]) / (start[1] - bottom[1]) * first
            a = sub(start, center)
            return first + (second - first) * max(0, min(1, angle(a, sub(y, center)) / angle(a, sub(finish, center))))
        offsets = [rest(s) for s in segments]

        def position(state):
            if state < first:
                return add(bottom, mul(sub(start, bottom), (state / first,)*3))
            if state > second:
                return add(finish, mul(sub(end, finish), ((state - second) / (1 - second),)*3))
            if second == first:
                return center
            t = (state - first) / (second - first)
            a, b = sub(start, center), sub(finish, center)
            theta = angle(a, b)
            la, lb = hypot(*a), hypot(*b)
            k, l = sin((1-t)*theta) / sin(theta) / la, sin(t*theta) / sin(theta) / lb
            length = la + (lb - la) * t
            return add(center, mul(add(mul(a, (k,)*3), mul(b, (l,)*3)), (length,)*3))

        def look(forward, upward):
            n = hypot(*forward)
            z = tuple(v / n for v in forward)
            cross = lambda a, b: (a[1]*b[2]-a[2]*b[1], a[2]*b[0]-a[0]*b[2], a[0]*b[1]-a[1]*b[0])
            x = cross(upward, z)
            n = hypot(*x)
            x = tuple(v / n for v in x)
            return quaternion((x, cross(z, x), z))[0]

        used = {t.m_GameObject.path_id: i for i, t in enumerate(segments)}
        assert holder.m_GameObject.path_id not in used
        used[holder.m_GameObject.path_id] = len(segments)
        bones = [[-1, rounded(nodes[go]["pos"])] for go in used]
        holder_rest = turn(holder)
        holder_end = turn(ref(fields["_holderFinalRotationRefPoint"]))
        if sum(a*b for a, b in zip(holder_rest, holder_end)) < 0:
            holder_end = tuple(-v for v in holder_end)
        over = [[k[f] for f in ("time", "value", "inSlope", "outSlope")] for k in fields["_holderRotationOverState"]["m_Curve"]]
        steps = 128
        tracks = [[] for _ in used]
        for step in range(steps + 1):
            state = step / steps
            points = [position(state * (1 - offsets[-1]) + o) for o in offsets]
            for i, (t, p) in enumerate(zip(segments, points)):
                base = turn(t)
                now = look(sub(p, points[i-1]), axis) if i else base
                tracks[i].append(rounded((*sub(p, nodes[t.m_GameObject.path_id]["pos"]),
                                          *compose(now, conjugate(base)))))
            amount = max(0, min(1, hermite(over, state)))
            q = tuple(a + (b - a) * amount for a, b in zip(holder_rest, holder_end))
            q = tuple(v / hypot(*q) for v in q)
            tracks[-1].append(rounded((0, 0, 0, *compose(q, conjugate(holder_rest)))))
        clip = dict(length=1, loop=False, bones=list(map(self.compact, tracks)), boxes=[])
        curve = lambda n: [[k[f] if abs(k[f]) != float("inf") else None for f in ("time", "value", "inSlope", "outSlope")]
                           for k in fields[n]["m_Curve"]]
        rig = dict(bones=bones, clips=[clip], states=[], any=[], start=0,
                   curves=[curve(n) for n in ("_openAnimation", "_closeAnimation", "_pryAnimation", "_pryAuthorityOverTime")])
        instance = self.known[key] = self.store(rig, frame)
        self.register(file, None, nodes, instance, used, {})
        return instance

    def write(self):
        text = json.dumps(dict(rigs=self.rigs, instances=self.instances), separators=(",", ":"), allow_nan=False)
        (OUTPUT / "rigs.json").write_text(text + "\n", encoding="utf8", newline="\n")
        print(len(self.rigs), "rigs,", len(self.instances), "instances,", len(text), "bytes, largest shear", self.shear)


def hermite(keys, t):
    """AnimationCurve.Evaluate for unweighted keys."""
    if t <= keys[0][0]:
        return keys[0][1]
    for (start, a, _, outgoing), (end, b, incoming, _) in zip(keys, keys[1:]):
        if t <= end:
            span = end - start
            if abs(outgoing) == float("inf") or abs(incoming) == float("inf"):
                return a
            u = (t - start) / span
            v = 1 - u
            return a*v*v*(1+2*u) + b*u*u*(1+2*v) + span*u*v*(v*outgoing - u*incoming)
    return keys[-1][1]
