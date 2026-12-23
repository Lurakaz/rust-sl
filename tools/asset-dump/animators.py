"""Export the AnimatorControllers that pose hitboxes, with their clips and rigs.

animators.json holds the state machines, the avatars, the bones between the
model and its hitboxes and the third-person item settings. animators.bin holds
the clip curves the bones need, as i16 frames.
"""
import json
import struct
import sys
from math import atan2, cos, hypot, sin
from pathlib import Path
from zlib import crc32

from animation import Clip, TRANSFORM, euler
from dump import Dump, OUTPUT, PPtr
from geometry import BASIS, IDENTITY, add, apply, compose, mul, rotate, xyz
from hitboxes import MUSCLES, quat, transform, vec

ANIMATOR = 95
ROOT, MUSCLE = 7, 42
BODY_MUSCLES = 55
RATE = 30
NONE = 0xFFFFFFFF
curves_bin = bytearray()


def r5(v):
    if isinstance(v, (list, tuple)):
        return [r5(x) for x in v]
    if isinstance(v, float):
        v = round(v, 5) + 0.
        return int(v) if v == int(v) else v
    return v


def curve(c):
    """AnimationCurve keys as [time, value, inSlope, outSlope]."""
    slope = lambda v: None if abs(v) == float("inf") else round(v, 5)
    return [[round(k["time"], 5), round(k["value"], 5), slope(k["inSlope"]), slope(k["outSlope"])] for k in c["m_Curve"]]


class Clips:
    def __init__(self, keep):
        self.keep = keep
        self.index, self.list = {}, []

    def add(self, obj):
        if obj is None:
            return -1
        key = obj.assets_file.name, obj.path_id
        if key not in self.index:
            self.index[key] = len(self.list)
            self.list.append(self.export(obj))
        return self.index[key]

    def export(self, obj):
        clip = Clip(obj)
        muscle = obj.read_typetree()["m_MuscleClip"]
        human = any(t == ANIMATOR and ROOT <= a < MUSCLE + BODY_MUSCLES for _, t, a in clip.bindings)
        frames = max(int(clip.length * RATE + .5), 1)
        times = [clip.length * i / frames for i in range(frames + 1)]
        loop = clip.loop and muscle["m_LoopBlend"]
        tracks, references = [], []

        reference = muscle["m_ValueArrayReferencePose"]

        def store(channel, values, span=None):
            if reference and span is not None and abs(reference[span] - values[0]) > 1e-4:
                references.append([channel, round(reference[span], 5)])
            if loop:
                # Loop pose: the drift between both ends spreads over the clip.
                drift = values[-1] - values[0]
                values = [v - drift * i / frames for i, v in enumerate(values)]
            low, high = min(values), max(values)
            if high - low < 1e-4:
                tracks.append([channel, round(values[0], 5) + 0.])
                return
            tracks.append([channel, round(low, 6), high - low, len(curves_bin) // 2])
            for v in values:
                curves_bin.extend(struct.pack("<H", round((v - low) / (high - low) * 65535)))

        if human:
            root = [[clip.get((0, ANIMATOR, ROOT + i), t) or ((1.,) if i == 6 else (0.,)) for t in times] for i in range(7)]
            root = [[v[0] for v in values] for values in root]
            for i, values in enumerate(self.root(muscle, root)):
                store(i, values)
            for i in range(BODY_MUSCLES):
                if (0, ANIMATOR, MUSCLE + i) in clip.bindings:
                    store(ROOT + i, [clip.get((0, ANIMATOR, MUSCLE + i), t)[0] for t in times],
                          clip.bindings[0, ANIMATOR, MUSCLE + i][0])
        for path, kind, attribute in clip.bindings:
            if kind != TRANSFORM or path not in self.keep:
                continue
            if attribute == 3:
                assert all(hypot(*(a - b for a, b in zip(clip.get((path, kind, 3), t), clip.get((path, kind, 3), 0)))) < .05
                           for t in times), clip.name
                continue
            if attribute == 1:
                values = [clip.get((path, kind, 1), t) for t in times]
                base = "p"
            else:
                values = [clip.rotation(path, t) for t in times]
                for i in range(1, len(values)):
                    if sum(a * b for a, b in zip(values[i-1], values[i])) < 0:
                        values[i] = tuple(-v for v in values[i])
                base = "q"
            span = clip.bindings[path, kind, attribute]
            for axis, v in enumerate(zip(*values)):
                store(f"{base}{axis}{path}", list(v), span[axis] if len(span) == len(values[0]) else None)
        return dict(name=clip.name, length=round(clip.length, 5), loop=clip.loop, human=human, frames=frames,
                    mirror=bool(muscle["m_Mirror"]), cycle=round(muscle["m_CycleOffset"], 5), tracks=tracks, reference=references)

    @staticmethod
    def root(m, root):
        """Body transform left in the pose after Unity extracts the root motion.

        Components not baked into the pose move the Animator, whose
        applyRootMotion is off, so they keep their first value.
        """
        yaw = [2 * atan2(q[1], q[3]) for q in zip(*root[3:])]
        x0, y0, z0 = (root[i][0] for i in range(3))
        out = [[] for _ in range(7)]
        for i in range(len(yaw)):
            x, y, z, *q = (root[k][i] for k in range(7))
            turn = 0 if m["m_KeepOriginalOrientation"] else -yaw[0]
            if not m["m_LoopBlendOrientation"]:
                turn -= yaw[i] - yaw[0]
            if not m["m_LoopBlendPositionXZ"]:
                x, z = x0, z0
            if not m["m_KeepOriginalPositionXZ"]:
                x, z = x - x0, z - z0
            if not m["m_LoopBlendPositionY"]:
                y = y0
            s = 0, sin(turn / 2), 0, cos(turn / 2)
            x, _, z = rotate(s, (x, 0, z))
            q = compose(s, q)
            if out[3] and sum(a * out[3+k][-1] for k, a in enumerate(q)) < 0:
                q = tuple(-v for v in q)
            for k, v in enumerate((x, y, z, *q)):
                out[k].append(v)
        return out


def controller(dump, obj, clips):
    tree = obj.read_typetree()
    names = dict(tree["m_TOS"])
    data = tree["m_Controller"]
    values = data["m_DefaultValues"]["data"]
    source = {1: "m_FloatValues", 3: "m_IntValues", 4: "m_BoolValues", 9: "m_BoolValues"}
    params, index = [], {}
    for v in data["m_Values"]["data"]["m_ValueArray"]:
        index[v["m_ID"]] = len(params)
        params.append([names[v["m_ID"]], v["m_Type"] == 9, float(values[source[v["m_Type"]]][v["m_Index"]])])
    param = lambda i: index.get(i, -1)
    used = [clips.add(PPtr(assetsfile=obj.assets_file, **c).deref()) for c in tree["m_AnimationClips"]]

    def transitions(array):
        result = []
        for t in array:
            t = t["data"]
            result.append(dict(
                to=t["m_DestinationState"], duration=r5(t["m_TransitionDuration"]), fixed=bool(t["m_HasFixedDuration"]),
                offset=r5(t["m_TransitionOffset"]), exit=r5(t["m_ExitTime"]) if t["m_HasExitTime"] else None,
                own=bool(t["m_CanTransitionToSelf"]),
                when=[[param(c["data"]["m_EventID"]), c["data"]["m_ConditionMode"], c["data"]["m_EventThreshold"]]
                      for c in t["m_ConditionConstantArray"]]))
        return result

    def node(n):
        n = n["data"]
        kind = n["m_BlendType"]
        result = dict(kids=n["m_ChildIndices"])
        if n["m_ClipID"] != NONE:
            return dict(clip=used[n["m_ClipID"]], duration=r5(n["m_Duration"]), cycle=r5(n["m_CycleOffset"]), mirror=bool(n["m_Mirror"]))
        if kind == 0:
            result.update(kind=0, x=param(n["m_BlendEventID"]), at=[[r5(v), 0] for v in n["m_Blend1dData"]["data"]["m_ChildThresholdArray"]])
        else:
            assert kind in (1, 2), kind
            result.update(kind=kind, x=param(n["m_BlendEventID"]), y=param(n["m_BlendEventYID"]),
                          at=[[r5(v["x"]), r5(v["y"])] for v in n["m_Blend2dData"]["data"]["m_ChildPositionArray"]])
        return result

    # ModelCurveProviderStateMachine curves by layer and state.
    vector = tree["m_StateMachineBehaviourVectorDescription"]
    providers = {}
    for key, span in vector["m_StateMachineBehaviourRanges"]:
        for i in range(span["m_StartIndex"], span["m_StartIndex"] + span["m_Count"]):
            behaviour = PPtr(assetsfile=obj.assets_file, **tree["m_StateMachineBehaviours"][vector["m_StateMachineBehaviourIndices"][i]]).deref()
            if dump.script(behaviour)[1].endswith("ModelCurveProviderStateMachine"):
                fields = behaviour.read_typetree(nodes=dump.tree(*dump.script(behaviour)), check_read=False)
                providers[key["m_LayerIndex"], key["m_StateID"]] = [curve(c) for c in fields["<Curves>k__BackingField"]]
    machines = []
    for m, machine in enumerate(data["m_StateMachineArray"]):
        machine = machine["data"]
        layer = next(i for i, l in enumerate(data["m_LayerArray"]) if l["data"]["m_StateMachineIndex"] == m)
        states = []
        for s in machine["m_StateConstantArray"]:
            s = s["data"]
            trees = [[node(n) for n in b["data"]["m_NodeArray"]] for b in s["m_BlendTreeConstantArray"]]
            assert not s["m_CycleOffset"] and not s["m_IKOnFeet"]
            extra = {"cycle": param(s["m_CycleOffsetParamID"])} if s["m_CycleOffsetParamID"] else {}
            states.append(dict(**extra,
                name=names[s["m_NameID"]], speed=r5(s["m_Speed"]), rate=param(s["m_SpeedParamID"]),
                time=param(s["m_TimeParamID"]), flip=param(s["m_MirrorParamID"]), mirror=bool(s["m_Mirror"]),
                trees=[trees[i] if 0 <= i < len(trees) else [] for i in s["m_BlendTreeConstantIndexArray"]],
                exits=transitions(s["m_TransitionConstantArray"]),
                curves=next((providers[layer, s[k]] for k in ("m_FullPathID", "m_PathID", "m_NameID") if (layer, s[k]) in providers), [])))
        machines.append(dict(start=machine["m_DefaultState"], any=transitions(machine["m_AnyStateTransitionConstantArray"]), states=states))
    layers = []
    for l in data["m_LayerArray"]:
        l = l["data"]
        name = names[l["m_Binding"]]
        mask = {str(e["m_PathHash"]): r5(e["m_Weight"]) for e in l["m_SkeletonMask"]["data"]["m_Data"]
                if e["m_PathHash"] in clips.keep}
        words = [l["m_BodyMask"][f"word{i}"] for i in range(3)]
        # HumanPoseMask: the root, then the muscles in HumanTrait order.
        bits = words[0] | words[1] << 32
        layers.append(dict(name=name.split(" - ")[0], id=int(name.split("RefId=")[1][:-1]) if "RefId=" in name else 0,
                           machine=l["m_StateMachineIndex"], sync=l["m_StateMachineSynchronizedLayerIndex"],
                           additive=l["(int&)m_LayerBlendingMode"] == 1, weight=l["m_DefaultWeight"],
                           timing=bool(l["m_SyncedLayerAffectsTiming"]),
                           body=bits & ((1 << BODY_MUSCLES + 1) - 1) and [bits & 0xFFFFFFFF, bits >> 32 & 0xFFFFFF],
                           bones=mask or None))
    return dict(params=params, layers=layers, machines=machines)


def avatar(obj):
    data = obj.read_typetree()["m_Avatar"]
    human = data["m_Human"]["data"]
    skeleton = human["m_Skeleton"]["data"]
    rest = human["m_SkeletonPose"]["data"]["m_X"]
    ids = data["m_AvatarSkeleton"]["data"]["m_ID"]
    bones = []
    axes = {b: a for b, *a in MUSCLES}
    for i, node in enumerate(human["m_HumanBoneIndex"]):
        if node < 0:
            bones.append(None)
            continue
        a = skeleton["m_AxesArray"][skeleton["m_Node"][node]["m_AxesId"]]
        limit = a["m_Limit"]
        bones.append(dict(node=node, mass=human["m_HumanBoneMass"][i], pre=r5(quat(a["m_PreQ"])), post=r5(quat(a["m_PostQ"])),
                          sign=vec(a["m_Sgn"]), low=vec(limit["m_Min"]), high=vec(limit["m_Max"]), length=a["m_Length"],
                          muscles=[-1 if m is None else m for m in axes.get(i, (None,)*3)]))
    return dict(nodes=[[n["m_ParentId"], r5(vec(x["t"])), r5(quat(x["q"])), r5(vec(x["s"]))] for n, x in zip(skeleton["m_Node"], rest)],
                paths=[ids[i] if n else 0 for n, i in enumerate(data["m_HumanSkeletonIndexArray"])], bones=bones,
                scale=human["m_Scale"], center=vec(human["m_RootX"]["t"]))


def rig(dump, script):
    """Bones from the model to its hitboxes, and the Animator above them.

    The simulator of an SCP-953 grapple has no hitboxes: every human bone its
    HumanoidRigRemapper copies is kept, and `bodies` names those that move a
    Rigidbody of AutoHumanRagdoll.
    """
    template = script.parse_monobehaviour_head().m_GameObject.read()
    fields = script.read_typetree(nodes=dump.tree(*dump.script(script)))
    hardpoints = {h["m_PathID"]: i for i, h in enumerate(fields.get("Hardpoints", ()))}
    nodes, order, boxes, originals = {}, [], {}, {}
    animator = None
    settings = dict(damp=r5(fields["_thirdpersonDampTime"]), walk=curve(fields["_walkVelocityScale"])) if hardpoints else dict(damp=0, walk=[])
    attach = fields.get("<HandIKPose>k__BackingField", {}).get("m_PathID")
    for name in ("_focusOverrideAnim", "_focusParamsCorrectionCurve", "_tiltOverTime"):
        if name in fields:
            settings[name[1:]] = curve(fields[name])
    if "_tiltLerp" in fields:
        settings["tilt"] = r5(fields["_tiltLerp"])
    head = fields.get("<Head>k__BackingField")

    def walk(t, parent, path, matrix):
        nonlocal animator, attach
        go = t.m_GameObject.read()
        here = t.object_reader.path_id
        components = [c.component.deref() for c in go.m_Component]
        rot = *xyz(t.m_LocalRotation), t.m_LocalRotation.w
        matrix = tuple(apply(matrix, rotate(rot, mul(axis, xyz(t.m_LocalScale)))) for axis in BASIS)
        for x in components:
            if x.type.name == "Animator" and animator is None:
                animator = here, x
                path = ""
            elif x.type.name == "MonoBehaviour":
                name = dump.script(x)[1]
                if name.endswith("SecondaryRigsSubcontroller"):
                    originals.update({b["Target"]["m_PathID"]: b["Original"]["m_PathID"]
                                      for b in x.read_typetree(nodes=dump.tree(*dump.script(x)))["_secondaryBones"]})
                elif name.endswith("Scp953.Animations.PounceAnimation"):
                    f = x.read_typetree(nodes=dump.tree(*dump.script(x)), check_read=False)
                    attach = f["<RootAttachmentPoint>k__BackingField"]["m_PathID"]
                elif name.endswith("FoxHuntTransitionAnimation"):
                    f = x.read_typetree(nodes=dump.tree(*dump.script(x)), check_read=False)
                    settings["hunt"] = [[curve(f[a][c]) for c in ("_movementOverrideStationary", "_movementOverrideWalking", "_offsetScale")]
                                        for a in ("_exitAnimation", "_enterAnimation")]
                    settings["tracking"] = r5(f["_minAnimTrackingTime"])
                elif name == "HitboxIdentity" and x.path_id in hardpoints:
                    boxes[hardpoints[x.path_id]] = x.read_typetree(nodes=dump.tree(*dump.script(x)))["_dmgMultiplier"], here, \
                        [c.read() for c in components if c.type.name.endswith("Collider")]
        nodes[here] = parent, crc32(path.encode()) if path else 0, xyz(t.m_LocalPosition), rot, tuple(hypot(*v) for v in matrix)
        for child in t.m_Children:
            c = child.read()
            g = c.m_GameObject.read()
            if g.m_IsActive:
                walk(c, here, f"{path}/{g.m_Name}" if path else g.m_Name, matrix)

    walk(transform(template), None, "", BASIS)
    if animator is None:
        return None
    index = {}

    def need(i):
        if i not in index:
            parent = nodes[i][0]
            up = need(parent) if parent is not None else -1
            index[i] = len(order)
            order.append([up, nodes[i][1], r5(nodes[i][2]), r5(nodes[i][3]), r5(nodes[i][4])])
        return index[i]

    top = need(animator[0])
    result = []
    for _, (kind, node, colliders) in sorted(boxes.items()):
        node = originals.get(node, node)
        scale = nodes[node][4]
        shapes = []
        for a in colliders:
            if not a.m_Enabled:
                continue
            center = mul(scale, xyz(a.m_Center))
            if a.object_reader.type.name == "BoxCollider":
                shape = {"Box": [v / 2 for v in mul(scale, xyz(a.m_Size))]}
            else:
                axis = a.m_Direction
                radius = max(v for i, v in enumerate(scale) if i != axis) * a.m_Radius
                shape = {"Capsule": [axis, max(0, scale[axis] * a.m_Height / 2 - radius), radius]}
            shapes.append([r5(center), {k: r5(v) for k, v in shape.items()}])
        box = [kind, need(node), shapes]
        if box not in result:
            result.append(box)
    if attach:
        settings["attach"] = need(attach)
    if not hardpoints:
        human = animator[1].read().m_Avatar.deref().read_typetree()
        data = human["m_Avatar"]["m_Human"]["data"]
        ids = human["m_Avatar"]["m_AvatarSkeleton"]["data"]["m_ID"]
        skeleton = {n: ids[i] for n, i in enumerate(human["m_Avatar"]["m_HumanSkeletonIndexArray"])}
        used = {skeleton[n] for n in data["m_HumanBoneIndex"] if n >= 0}
        names = {k: v.rsplit("/", 1)[-1] for k, v in human["m_TOS"]}
        settings["bodies"] = {}
        for i, n in list(nodes.items()):
            if n[1] in used:
                settings["bodies"]["auto humanoid ragdoll" if names[n[1]] == RAGDOLL_ROOT else names[n[1]].lower()] = need(i)
    return dict(name=template.m_Name, animator=top, nodes=order, boxes=result, settings=settings, head=need(head["m_PathID"]) if head else -1), animator[1].read()


# AutoHumanRagdoll._finderTempBoneName
RAGDOLL_ROOT = "Hip"
# ThirdpersonItemBase fields that hold clips, by AnimState3p (Override0..2) or
# by the name the item swaps in later.
CLIP_FIELDS = {
    "_idleOverride": "0", "_idleClip": "0", "_idleAnim": "0", "_adsAnim": "0", "_animIdle": "0",
    "_hipAnim": "1", "_useAnim": "1", "_useClip": "1", "_chargingAnim": "1", "_animWindup": "1",
    "_reloadAnim": "2", "_animShoot": "2", "_beginClip": "begin", "_throwClip": "throw", "_throwAnim": "throw",
    "_swingAnim": "swing", "_swing1Anim": "swing", "_swing2Anim": "swing2", "_chargeHitAnim": "hit",
    "_animWinddown": "down",
}
STATES = {6: "run", 7: "sprint"}


def point(t):
    """Pose of an anchor in the frame of its root, which holds the item."""
    at, rot, matrix = (0., 0., 0.), IDENTITY, BASIS
    chain = []
    while t.m_Father:
        chain.append(t)
        t = t.m_Father.read()
    for t in reversed(chain):
        q = *xyz(t.m_LocalRotation), t.m_LocalRotation.w
        at = add(at, apply(matrix, xyz(t.m_LocalPosition)))
        matrix = tuple(apply(matrix, rotate(q, mul(axis, xyz(t.m_LocalScale)))) for axis in BASIS)
        rot = compose(rot, q)
    return r5(at), r5(rot)


def attachments(dump, obj, item):
    """The attachment indices of a firearm by UniqueComponentId, and its DisplayBaseEquipTime."""
    result, equip = {}, None
    for ptr in item.get("<AllSubcomponents>k__BackingField", item.get("AllSubcomponents", ())):
        part = PPtr(assetsfile=obj.assets_file, **ptr).deref()
        data = part.read_typetree(nodes=dump.tree(*dump.script(part)), check_read=False)
        if "_slot" in data and "_weight" in data:
            result[data.get("<UniqueComponentId>k__BackingField", data.get("UniqueComponentId"))] = len(result)
        equip = data.get("<DisplayBaseEquipTime>k__BackingField", equip)
    return result, equip


def third_person(dump, clips, obj, slots, equip):
    """The animation settings of an ItemBase.ThirdpersonModel."""
    fields = obj.read_typetree(nodes=dump.tree(*dump.script(obj)), check_read=False)
    deref = lambda p: PPtr(assetsfile=obj.assets_file, **p).deref() if p and p["m_PathID"] else None

    def processor(p):
        """[rightHandOnly, hand stationary, hand walk, chest stationary, chest walk, blocked layers]"""
        x = deref(p)
        kind = dump.script(x)[1].split(".")[-1]
        if kind == "HybridLayerProcessor":
            return "Hybrid"
        if kind == "RightHandedLayerProcessor":
            return [True, 1, .75, 1, 0, [0, 1, 2, 3, 4]]
        if kind == "DualHandedLayerProcessor":
            return [False, 1, 1, 1, .3, [0, 1, 2, 3, 4]]
        f = x.read_typetree(nodes=dump.tree(*dump.script(x)), check_read=False)
        return [bool(f["_rightHandOnly"]), *(r5(f[k]) for k in ("_handStationaryIntensity", "_handWalkIntensity",
                "_chestStationaryIntensity", "_chestWalkIntensity")), f["_overlayBlockMask"]]

    result = dict(kind=dump.script(obj)[1].split(".")[-1], clips={n: clips.add(deref(fields[f])) for f, n in CLIP_FIELDS.items() if f in fields})
    result["clips"].update({STATES[c["State"]]: clips.add(deref(c["Override"])) for c in fields.get("_additionalOverrideClips", ())})
    result["layers"] = [processor(fields[f]) for f in ("_layerProcessor", "_regularLayerProcessor", "_reloadLayerProcessor",
                                                      "_idleLayerProcessor", "_aimLayerProcessor") if f in fields]
    for name, field in (("body", ("_bodyIkMultiplier", "_bodyIkAbsolute")), ("reload", ("_maxReloadTimeSeconds",)),
                        ("wind", ("_minWindupTime", "_blendDecayLerpSpeed")), ("end", ("_animEndTime",))):
        if field[0] in fields:
            result[name] = [r5(fields[f]) for f in field]
    for field in ("_ikWeightOverTime", "_ikMultiplierAnimation"):
        if field in fields:
            result["look"] = curve(fields[field])
    if "_leftHandIkTarget" in fields:
        result["left"] = [[*point(deref(fields["_leftHandIkTarget"]).read()), []]]
    if equip is not None:
        result["equip"] = [r5(equip)]
    if "_leftHandIK" in fields:
        # Anchors in order of preference, with the attachment slots that enable them.
        result["left"] = [[*point(deref(a["Point"]).read()),
                           [[slots[c["Link"]["Id"]], c["DesiredStatus"]] for c in a["Condition"]["AttachmentConditions"]]]
                          for a in fields["_leftHandIK"]["_anchors"]]
        right = fields["_rightHandIK"]
        result["right"] = r5(euler([right["_handRotation"][a] for a in "xyz"]))
        for name in ("_hipSettings", "_adsSettings"):
            result[name[1:4]] = [[r5(a["IKPositionWeight"]), r5(vec(a["IKPosition"])),
                                  [[slots[c["Link"]["Id"]], c["DesiredStatus"]] for c in a["Condition"]["AttachmentConditions"]]] for a in right[name]]
    return result


if __name__ == "__main__":
    dump = Dump(Path(sys.argv[1]).resolve())
    resources = dump.files["resources.assets"]
    names = json.loads((OUTPUT / "hitboxes.json").read_text())["models"]
    rigs, animators = {}, {}
    for obj in resources.objects.values():
        if obj.type.name != "MonoBehaviour" or not dump.script(obj)[1].endswith("Model"):
            continue
        name = obj.parse_monobehaviour_head().m_GameObject.read().m_Name
        if name not in names or name in rigs or name.startswith(("SCP-049", "SCP-1507", "SCP-173")):
            continue
        found = rig(dump, obj)
        if found:
            rigs[name], animators[name] = found
    simulator, = (o for o in resources.objects.values() if o.type.name == "MonoBehaviour"
                  and dump.script(o)[1].endswith("Scp953GrapplePhysicsSimulator"))
    rigs["GrapplePhysicsSimulator"], animators["GrapplePhysicsSimulator"] = rig(dump, simulator)
    keep = {n[1] for r in rigs.values() for n in r["nodes"] if n[1]}
    clips = Clips(keep)
    controllers, avatars = {}, {}
    for name, a in animators.items():
        c, v = a.m_Controller.deref(), a.m_Avatar.deref()
        for table, o, make in ((controllers, c, lambda o: controller(dump, o, clips)), (avatars, v, avatar)):
            if o.path_id not in table:
                table[o.path_id] = len(table), make(o)
        rigs[name].update(controller=controllers[c.path_id][0], avatar=avatars[v.path_id][0])
        rigs[name].pop("name")
    items, overrides = {}, {}
    for obj in resources.objects.values():
        if obj.type.name != "MonoBehaviour":
            continue
        try:
            fields = dump.tree(*dump.script(obj))
        except Exception:  # A script outside the game assemblies.
            continue
        names = {n.m_Name for n in fields.m_Children}
        if "ThirdpersonModel" in names and "ItemTypeId" in names:
            item = obj.read_typetree(nodes=fields, check_read=False)
            model = item["ThirdpersonModel"]
            if model["m_PathID"] and item["ItemTypeId"] not in items:
                items[item["ItemTypeId"]] = third_person(
                    dump, clips, PPtr(assetsfile=obj.assets_file, **model).deref(), *attachments(dump, obj, item))
        elif "_defaultAnimatorOverrides" in names and not overrides:
            item = obj.read_typetree(nodes=fields, check_read=False)
            for o in item["_defaultAnimatorOverrides"]:
                a, b = (PPtr(assetsfile=obj.assets_file, **o[k]).deref() for k in ("Original", "Override"))
                overrides[a.read().m_Name] = clips.add(b)
        elif "FlashedLoopClip" in names and "flashed" not in overrides:
            item = obj.read_typetree(nodes=fields, check_read=False)
            for k, n in (("FlashedLoopClip", "flashed"), ("SearchCompleteClip", "search")):
                overrides[n] = clips.add(PPtr(assetsfile=obj.assets_file, **item[k]).deref())
    result = dict(items=items, overrides=overrides, controllers=[c for _, c in controllers.values()], avatars=[a for _, a in avatars.values()], models=rigs, clips=clips.list)
    text = json.dumps(result, separators=(",", ":"), allow_nan=False)
    (OUTPUT / "animators.json").write_text(text + "\n", encoding="utf8", newline="\n")
    (OUTPUT / "animators.bin").write_bytes(curves_bin)
    print(len(clips.list), "clips", len(text), "+", len(curves_bin), "bytes")
