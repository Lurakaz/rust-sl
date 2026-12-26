"""Extract compact map generation tables, room anchors and spawn bounds."""
import json
import animation
import geometry
import sys
import struct
import zlib
from collections import defaultdict
from pathlib import Path
from dump import Dump, OUTPUT, PPtr, TypeTreeNode


LOCKERS = ("Locker", "PedestalScpLocker", "ExperimentalWeaponLocker", "MicroHIDPedestal", "PersonnelLocker")
ITEM_SPAWNPOINTS = ("RandomItemSpawnpoint", "PredefinedItemSpawnpoint", "RandomItemGroupSpawnpoint")
INTERACTABLE_COLLIDERS = ("InteractableCollider", "SimpleButton", "LcdButton", "KeycardButton",
                          "CheckpointKeycardButton")


def extract(dump, camera_only=False):
    scene = dump.files["level2"]
    def fields(obj):
        return obj.read_typetree(nodes=dump.tree(*dump.script(obj)))

    def ref(ptr, file=scene):
        return PPtr(assetsfile=file, **ptr).deref()

    def scripts(file):
        for obj in file.objects.values():
            if obj.type.name == "MonoBehaviour":
                yield dump.script(obj)[1].split(".")[-1], obj

    # Scp079Recontainer._activatorGlass.
    activators = set()
    for file in dump.files.values():
        if hasattr(file, "objects"):
            for name, obj in scripts(file):
                if name == "Scp079Recontainer":
                    glass = ref(fields(obj)["_activatorGlass"], file)
                    activators.add((glass.assets_file, glass.path_id))
    managers = {name: fields(obj) for name, obj in scripts(scene)
                if name in ("MapAtlasInterpreter", "SeedSynchronizer", "ElevatorManager")}
    pairs = managers["MapAtlasInterpreter"]["<PairDefinitions>k__BackingField"]
    colors = [p["GlyphColor"]["rgba"].to_bytes(4, "little")[:3] for p in pairs]

    def scan(ptr):
        # Unity reads pixels from the bottom left.
        image = ref(ptr).read().image
        result = []
        y = start = 0
        step = 1
        while y < image.height:
            x = start
            while x < image.width:
                pixel = image.getpixel((x, image.height - 1 - y))
                for i, color in enumerate(colors):
                    if all(abs(a - b) <= 5 for a, b in zip(color, pixel)):
                        if step == 1:
                            offset = pairs[i]["GlyphCenterOffset"]
                            x += offset["x"]
                            y += offset["y"]
                            start = x % 3
                            step = 3
                        result.append([x // 3, y // 3, i])
                        break
                x += step
            y += step
        return result

    def rotate(q, v):
        def cross(a, b):
            return [a[i-2]*b[i-1] - a[i-1]*b[i-2] for i in range(3)]
        xyz = [q.x, q.y, q.z]
        uv = cross(xyz, v)
        return [a + 2*(q.w*b + c) for a, b, c in zip(v, uv, cross(xyz, uv))]

    def vector(v, axes="xyz"):
        return [getattr(v, a) for a in axes]

    shared = dump.files["sharedassets2.assets"]
    resources = dump.files["resources.assets"]
    roots = {shared: {}, resources: {}}
    rigs = animation.Rigs(dump)
    walls = {}
    door_leaves = {}
    stop_scales = defaultdict(dict)
    resizers = {}
    panels = defaultdict(list)
    structures = defaultdict(list)
    # InteractableCollider and door buttons by (file, target behaviour): id and
    # root-relative verification point (transform.position + TransformDirection(offset)).
    interactables = defaultdict(list)
    # The LockerWaypoint of each chamber.
    drawers = {}
    anchors = set()
    sockets = defaultdict(list)
    # ItemSpawnpointBase components by room root GameObject, in hierarchy order.
    # ItemSpawnpointBase.Instances follows Start order: Unity starts the components
    # of an instantiated room in hierarchy order.
    item_spawnpoints = defaultdict(list)
    sinkholes = defaultdict(list)
    pit_items = defaultdict(list)
    cakes = {}
    trees = defaultdict(list)
    scenarios = {}
    rooms = {}
    prefabs = {(p["file"], p["identityPathId"]): p for p in
               json.loads((OUTPUT / "prefabs.json").read_text(encoding="utf8"))}

    def relative(obj, origin=(0., 0., 0.)):
        t = (obj.read() if obj.type.name == "Transform" else
             obj.parse_monobehaviour_head().m_GameObject.read().m_Component[0].component.read())
        pos = origin
        rot = [0., 0., 0., 1.]
        path = []
        active = True
        while t.m_Father:
            active &= bool(t.m_GameObject.read().m_IsActive)
            q = t.m_LocalRotation
            pos = rotate(q, [a*b for a,b in zip(pos, vector(t.m_LocalScale))])
            pos = [a+b for a,b in zip(pos, vector(t.m_LocalPosition))]
            x, y, z, w = rot
            rot = [q.w*x+q.x*w+q.y*z-q.z*y, q.w*y+q.y*w+q.z*x-q.x*z,
                   q.w*z+q.z*w+q.x*y-q.y*x, q.w*w-q.x*x-q.y*y-q.z*z]
            parent = t.m_Father.read()
            path.append(next(i for i, c in enumerate(parent.m_Children)
                             if c.read().m_GameObject.path_id == t.m_GameObject.path_id))
            t = parent
        # Instantiate(prefab, position, rotation) keeps the scale of the root.
        pos = [a*b for a, b in zip(pos, vector(t.m_LocalScale))]
        return t.m_GameObject.path_id, path[::-1], pos, rot, active

    def squeak(mouse):
        components = [c.component.deref() for c in mouse.read().m_Component]
        box, = (c.read() for c in components if c.type.name == "BoxCollider")
        _, _, center, rot, _ = relative(components[0], vector(box.m_Center))
        size = [v / 2 for v in vector(box.m_Size)]
        t = components[0].read()
        while t:
            size = [a * b for a, b in zip(size, vector(t.m_LocalScale))]
            t = t.m_Father.read() if t.m_Father else None
        return [center, rot, size]

    if camera_only:
        # Scp079InteractableBase.RegisterIds includes both cameras and speakers.
        by_root = defaultdict(list)
        for name, obj in scripts(shared):
            if name not in ("Scp079Camera", "Scp079Speaker", "Intercom"):
                continue
            root, _, pos, _, active = relative(obj)
            if not active:
                continue
            kind = {"Scp079Speaker": "speaker", "Intercom": "intercom"}.get(name, "camera")
            label = fields(obj)["Label"] if kind == "camera" else ""
            if label.upper() == "079 CONT CHAMBER":
                kind = "default"
            by_root[root].append([kind, pos, label])
        result = {}
        for key in json.loads((OUTPUT / "layout.json").read_text())["rooms"]:
            root = fields(shared.objects[int(key)])["m_GameObject"]["m_PathID"]
            if root in by_root:
                result[key] = by_root[root]
        return result

    def pose(ptr, file):
        if not ptr["m_PathID"]:
            return None
        _, _, pos, rot, _ = relative(PPtr(assetsfile=file, **ptr).deref())
        return [pos, rot]

    def scenario(ptr, file):
        if not ptr["m_PathID"]:
            return None
        obj = PPtr(assetsfile=file, **ptr).deref()
        key = (obj.assets_file.name, obj.path_id)
        if key not in scenarios:
            d = fields(obj)
            scenarios[key] = dict(id=len(scenarios), min=d["MinSelections"], max=d["MaxSelections"],
                                  blacklist=d["BlacklistedAttachments"])
        return scenarios[key]["id"]

    def item_spawnpoint(name, d, file):
        record = dict(kind=name.removesuffix("ItemSpawnpoint").removesuffix("Spawnpoint"),
                      empty=d["SpawnEmptyChance"], door=d["TriggerDoorName"] or None)
        if name == "PredefinedItemSpawnpoint":
            record["scenario"] = scenario(d["Scenario"], file)
            record["presets"] = [[d["TargetItem"], 1., [pose(p, file) for p in d["PossibleSpawnpoints"]]]]
        elif name == "RandomItemSpawnpoint":
            record["scenario"] = scenario(d["Scenario"], file)
            record["presets"] = [[p["TargetItem"], p["Chance"], [pose(t, file) for t in p["PossibleSpawnpoints"]]]
                                 for p in d["Presets"]]
        else:
            record["groups"] = [[g["Chance"], [[i["TargetItem"], pose(i["Position"], file)] for i in g["Items"]]]
                                for g in d["Presets"]]
        return record

    def collect(file):
        for name, obj in scripts(file):
            if name == "StructureSpawnpoint" and file is shared:
                data = fields(obj)
                root, order, pos, rot, active = relative(obj)
                if active:
                    structures[root].append((order, [pos, rot, data["CompatibleStructures"], data["TriggerDoorName"]]))
            if name == "ElevatorPanel":
                data = fields(obj)
                root, _, pos, rot, active = relative(obj)
                offset = tuple(data["VerificationOffset"].values())
                if active:
                    panels[file.name, data["_door"]["m_PathID"] or root].append(
                        (data["ColliderId"], pos, geometry.add(pos, geometry.rotate(rot, offset))))
            if name in INTERACTABLE_COLLIDERS:
                data = fields(obj)
                _, _, pos, rot, active = relative(obj)
                offset = tuple(data["VerificationOffset"].values())
                if active and data["Target"]["m_PathID"]:
                    interactables[file.name, data["Target"]["m_PathID"]].append(
                        [data["ColliderId"], list(geometry.add(pos, geometry.rotate(rot, offset)))])
            if name == "LockerWaypoint":
                data = fields(obj)
                drawers[file.name, data["_trackedChamber"]["m_PathID"]] = obj, data["_localBounds"]
            if name == "NetIdWaypoint":
                anchors.add((file.name, fields(obj)["_targetNetId"]["m_PathID"]))
            if name == "SinkholeSpawnpoint":
                root, _, pos, rot, active = relative(obj)
                if active:
                    sinkholes[root].append([pos, rot])
            if name == "Scp559Spawnpoint":
                root, _, pos, _, active = relative(obj)
                if active:
                    assert root not in cakes
                    cakes[root] = [pos, bool(fields(obj)["<HidePedestal>k__BackingField"])]
            if name == "Scp2536Spawnpoint":
                root, order, pos, rot, active = relative(obj)
                if active:
                    trees[root].append((order, [pos, rot]))
            if name == "PitItemDestroyer":
                go = obj.parse_monobehaviour_head().m_GameObject.read()
                box, = (e.component.read() for e in go.m_Component if e.component.type.name == "BoxCollider")
                scale = vector(go.m_Component[0].component.read().m_LocalScale)
                root, _, pos, rot, active = relative(obj, vector(box.m_Center))
                assert go.m_Layer in (0, 9, 27), go.m_Layer
                if active:
                    pit_items[root].append([pos, rot, [a * b / 2 for a, b in zip(vector(box.m_Size), scale)]])
            if name in ITEM_SPAWNPOINTS:
                root, order, _, _, active = relative(obj)
                # Inactive spawnpoints never run Start and stay out of Instances.
                if active:
                    item_spawnpoints[root].append((order, item_spawnpoint(name, fields(obj), file)))
            if name not in ("AdvancedRoomConnectorSpawnpoint", "SimpleRoomConnectorSpawnpoint"):
                continue
            root, order, point, rotation, active = relative(obj)
            if not active:
                continue
            data = fields(obj)
            advanced = "Connectors" in data
            groups = data["Connectors"] if advanced else [data]
            choices = [[kind, g.get("Chance", 1.)] for g in groups for kind in g["RoomConnectorTypes"]]
            sockets[root].append((order, dict(point=point, rotation=rotation, advanced=advanced,
                priority=data["ConnectorPriority"], spawn=data["SpawnPriority"],
                fallback=data["_fallbackType"], choices=choices)))

    collect(shared)
    collect(resources)

    def door_key(file, path_id):
        return path_id | (0x40000000 if file is shared else 0x80000000)

    def animator(driver):
        go = driver.parse_monobehaviour_head().m_GameObject.read()
        return next(c.component.deref() for c in go.m_Component if c.component.type.name == "Animator")

    def door_animation(file, data):
        driver = ref(data["_mainDriver"], file)
        kind = dump.script(driver)[1].split(".")[-1]
        if kind == "RollerDoorDriver":
            a = fields(driver)
            t = a["_openCloseTiming"]
            return dict(roller=[t["<ToggleOnDuration>k__BackingField"], t["<ToggleOffDuration>k__BackingField"]],
                        rig=rigs.roller(driver, a, data))
        if kind != "AnimatorDoorDriver":
            return {}
        return dict(rig=rigs.animator(animator(driver), ("isOpen", "PryGate"), data))

    def death_collider(obj):
        # DoorCrusherExtension.DeathCollider: center, rotation and half size, relative to the root.
        assert obj.type.name == "BoxCollider"
        box = obj.read()
        assert box.m_IsTrigger
        transform = box.m_GameObject.read().m_Component[0].component
        _, _, center, rot, active = relative(transform.deref(), vector(box.m_Center))
        assert active
        return [center, rot, [a * b / 2 for a, b in zip(vector(box.m_Size), vector(transform.read().m_LocalScale))]]

    def door_config(name, data, obj, file):
        root, _, pos, rot, _ = relative(obj)
        go = obj.parse_monobehaviour_head().m_GameObject.read()
        siblings = {}
        for c in go.m_Component:
            if c.component.type.name == "MonoBehaviour":
                b = c.component.deref()
                siblings.setdefault(dump.script(b)[1].split(".")[-1], b)
        perms = data["RequiredPermissions"]
        cfg = dict(perms=[perms["RequiredPermissions"], perms["RequireAll"], perms["Bypass2176"]],
                   pose=[list(pos), list(rot)], colliders=interactables[file.name, obj.path_id])
        if "DoorNametagExtension" in siblings:
            cfg["name"] = fields(siblings["DoorNametagExtension"])["_nametag"]
        parent = obj.parse_monobehaviour_head().m_GameObject.read().m_Component[0].component.read().m_Father
        if parent:
            for c in parent.read().m_GameObject.read().m_Component:
                if c.component.type.name == "MonoBehaviour" and \
                        dump.script(c.component.deref())[1].endswith("DoorNametagExtension"):
                    cfg["tagged_parent"] = True
        if "DoorRandomInitialStateExtension" in siblings:
            cfg["random"] = fields(siblings["DoorRandomInitialStateExtension"])["OpenChance"]
        if "PermanentDoorLocker" in siblings:
            a = fields(siblings["PermanentDoorLocker"])
            cfg["locker"] = [a["_lockOnOpen"], a["_lockOnClose"], a["_targetLockReason"]]
        if "DoorEventOpenerExtension" in siblings:
            cfg["opener"] = True
        if "DoorCrusherExtension" in siblings:
            a = fields(siblings["DoorCrusherExtension"])
            cfg["crusher"] = [a["MinCrushThreshold"], a["MaxCrushThreshold"], a["ScpCrushDamage"], a["IgnoreScps"],
                              death_collider(ref(a["DeathCollider"], file))]
        if data.get("MainSource", {}).get("m_PathID"):
            # BasicDoor.MainSource.maxDistance (DoorRippleTrigger range).
            cfg["audio"] = PPtr(assetsfile=file, **data["MainSource"]).deref().read().MaxDistance
        if "_cooldownDuration" in data:
            cfg.update(cooldown=data["_cooldownDuration"], open=data["_consideredOpenThreshold"],
                       passable=data["_anticheatPassableThreshold"], **door_animation(file, data))
        if name == "BreakableDoor":
            cfg.update(health=data["_maxHealth"], ignored=data["_ignoredDamageSources"],
                       breakable=bool(data["_brokenPrefab"]["m_PathID"] and data["_objectToReplace"]["m_PathID"]),
                       inert=[data["_nonInteractable"]] * 2)
        elif name == "CheckpointDoor":
            seq = data["<SequenceCtrl>k__BackingField"]
            cfg.update(subs=[door_key(file, s["m_PathID"]) for s in data["<SubDoors>k__BackingField"]],
                       sequence=[seq["<OpenLoopTime>k__BackingField"], seq["<WarningTime>k__BackingField"]])
        elif name == "PryableDoor":
            cfg.update(pry=[data["_pryAnimDuration"], data["_openOnPrying"], data["_blockPryingMask"],
                            data["_preventedRoles"]])
        elif name == "BasicNonInteractableDoor":
            cfg.update(inert=[data["_ignoreLockdowns"], data["_ignoreRemoteAdmin"]])
        elif name == "DummyDoor":
            cfg.update(inert=[data["<IgnoreLockdowns>k__BackingField"], data["<IgnoreRemoteAdmin>k__BackingField"]])
        return cfg

    # Initial SyncVars in Weaver inheritance order. DoorId is assigned at Awake.
    def locker(data, file):
        def chamber(ptr):
            obj = PPtr(assetsfile=file, **ptr).deref()
            c = fields(obj)
            multiple = c["_useMultipleSpawnpoints"] and c["_spawnpoints"]
            points = c["_spawnpoints"] if multiple else [c["Spawnpoint"]]
            overrides = c.get("_spawnpointOverrides", [])
            result = dict(accept=c["AcceptableItems"], perms=c["RequiredPermissions"],
                          first=bool(c["SpawnOnFirstChamberOpening"]), points=[pose(p, file) for p in points],
                          overrides=[[o["AcceptedItemTypes"], pose(o["Spawnpoint"], file)] for o in overrides],
                          time=c["_animationTime"], signature=c.get("<RequesterLogSignature>k__BackingField") or "")
            points = [p for p in points if p["m_PathID"]] + [o["Spawnpoint"] for o in overrides]
            points = [(file.name, ref(p, file).read().m_GameObject.path_id) for p in points]
            drawer = drawers.get((file.name, ptr["m_PathID"]))
            if drawer:
                points.append((file.name, drawer[0].parse_monobehaviour_head().m_GameObject.path_id))
                _, _, pos, rot, _ = relative(drawer[0])
                result["waypoint"] = [[pos, rot], *(list(drawer[1][k].values()) for k in ("m_Center", "m_Extent"))]
            if c["_animator"]["m_PathID"]:
                rigs.wanted = set(points)
                result["rig"] = rigs.animator(ref(c["_animator"], file), ("isOpen",))
                rigs.wanted = ()
            # Bone of the chamber's rig that carries each spawnpoint and override.
            carried = [rigs.bones.get((None, *p), (None, -1, -1)) for p in points]
            result["bones"] = [bone if rig is not None and rig == result.get("rig") else -1
                               for rig, bone, _ in carried]
            return result
        return dict(chambers=[chamber(p) for p in data["Chambers"]],
                    loot=[[l["TargetItem"], l["RemainingUses"], l["MaxPerChamber"], l["ProbabilityPoints"],
                           l["MinPerChamber"]] for l in data.get("Loot", [])],
                    personnel=[[l["Chance"], [[i["Item"], i["Count"]] for i in l["Items"]]]
                               for l in data.get("Loots", [])],
                    limits=[[l["ItemType"], l["Limit"]] for l in data.get("_globalLimits", [])],
                    min=data.get("MinChambersToFill", 0), max=data.get("MaxChambersToFill", 0))

    def component(b, file):
        name = b["class"].split(".")[-1]
        data = fields(file.objects[b["pathId"]])
        part = dict(kind=name, interval=b["syncInterval"])
        if name == "BreakableGlass":
            def panes(go):
                transform = go.m_Component[0].component
                for entry in go.m_Component:
                    if go.m_Layer == 14 and entry.component.type.name.endswith("Collider"):
                        collider = entry.component.read()
                        center = vector(collider.m_Center) if hasattr(collider, "m_Center") else (0.,)*3
                        # The collider center and the IDestructible.CenterOfMass pivot.
                        yield relative(transform.deref(), center)[2], relative(transform.deref())[2]
                for child in transform.read().m_Children:
                    yield from panes(child.read().m_GameObject.read())
            root = file.objects[data["m_GameObject"]["m_PathID"]].read()
            part["glass"] = [data["<Health>k__BackingField"], bool(data["_preventScpDamage"]),
                             list(panes(root)), (file, b["pathId"]) in activators]
            assert part["glass"][2], root.m_Name
        if name == "Scp914Controller":
            part["colliders"] = interactables[file.name, b["pathId"]]
            part["scp914"] = dict(
                intake=pose(data["<IntakeChamber>k__BackingField"], file),
                output=pose(data["<OutputChamber>k__BackingField"], file),
                size=list(data["ChamberSize"].values()),
                doors=[door_key(file, p["m_PathID"]) for p in data["Doors"]],
                cooldown=data["KnobChangeCooldown"], duration=data["TotalSequenceTime"],
                close=data["DoorCloseTime"], upgrade=data["ItemUpgradeTime"], open=data["DoorOpenTime"])
        if name in ("BarbedWireHazard", "MetalGateHazard"):
            root = file.objects[data["m_GameObject"]["m_PathID"]].read()
            box, = (e.component.read() for e in root.m_Component if e.component.type.name == "BoxCollider")
            transform = root.m_Component[0].component
            _, _, center, rot, _ = relative(transform.deref(), vector(box.m_Center))
            size = [a * b / 2 for a, b in zip(vector(box.m_Size), vector(transform.read().m_LocalScale))]
            part["trigger"] = [center, rot, size]
        if name == "SqueakSpawner":
            # The mice share the inactive children of the spawner: center, rotation and half size.
            part["mice"] = [data["spawnChancePercent"], [squeak(ref(m, file)) for m in data["mice"]]]
        if name == "AudioLog":
            part["colliders"] = interactables[file.name, b["pathId"]]
            part["log"] = [data["_clipSkipSeconds"], data["_audioDuration"]]
        if name in ("AlphaWarheadNukesitePanel", "AlphaWarheadActivationPanel"):
            part["colliders"] = interactables[file.name, b["pathId"]]
        if name in LOCKERS:
            part["colliders"] = interactables[file.name, b["pathId"]]
            part["locker"] = locker(data, file)
        assert not b["syncDirection"] and not b["syncMode"]
        if name == "PedestalScpLocker":
            part["locker"]["drawer"] = data["_drawerInteractionCooldown"]
        if name in ("Scp079Generator", "EmergencyGenerator"):
            part["generator"] = [data[f] for f in ("_requiredPermission", "_deniedCooldownTime",
                                 "_doorToggleCooldownTime", "_unlockCooldownTime", "_leverDelay")]
            if name == "EmergencyGenerator":
                part["emergency"] = [data[f] for f in ("_postWarheadActivationTimeSeconds", "_waveRespawnTime",
                                     "_cassieAnnouncement", "_cassieEngagedAnnouncement")]
        if name in ("Scp079Generator", "EmergencyGenerator", "WorkstationController", "Scp330Interobject"):
            part["colliders"] = interactables[file.name, b["pathId"]]
        if name in ("WorkstationController", "RoomLightController", "TeslaGate", "PocketDimensionTeleport"):
            _, _, pos, rot, _ = relative(file.objects[b["pathId"]])
            part["pose"] = [pos, rot]
        if name == "RoomLightController":
            part["prevent_blackouts"] = bool(data["<PreventBlackouts>k__BackingField"])
        if name == "WorkstationController":
            part["activate"] = fields(ref(data["ActivateCollider"], file))["ColliderId"]
        if name == "WallableSmallNodeRoomConnector":
            part["rays"] = [list(data[f"_{side}WallRaycastOrigin"].values()) for side in ("forward", "back")]
            for side, bit in [("forward", 1), ("back", 2)]:
                walls[data[f"_{side}Wall"]["m_PathID"]] = bit
        if name == "Snowpile":
            part["colliders"] = interactables[file.name, b["pathId"]]
            part["snow"] = [bool(data["_regenerate"]), data["_regenerationDuration"]]
        if name.endswith("ElevatorDoor") or name == "Snowpile":
            _, _, pos, rot, _ = relative(file.objects[b["pathId"]])
            part["pose"] = [pos, rot]
            if name.endswith("ElevatorDoor"):
                part["panels"] = panels[file.name, b["pathId"]]
                part.update(door_animation(file, data))
                assert abs(data["_consideredOpenThreshold"] - .7) + abs(data["_anticheatPassableThreshold"] - .2) < 1e-6
                # Keep the moving leaves separate from the frame and panel colliders.
                # TransformPoint includes every ancestor's scale, even for nested identities.
                points = [relative(file.objects[b["pathId"]], list(data[f"_{side}Position"].values()))[2]
                          for side in ("target", "top", "bottom")]
                part["stop"] = [data["_group"], *points]
                tr = file.objects[data["m_GameObject"]["m_PathID"]].read().m_Component[0].component.read()
                stop_scales[data["_group"]][b["pathId"]] = list(vector(tr.m_LocalScale))
        raw = b""
        if "DoorId" in data:
            raw = struct.pack("<BHB", data["TargetState"], data["ActiveLocks"], 0)
            part["door"] = True
            # Namespace component IDs separately from room and connector prefabs.
            key = b["pathId"] | (0x40000000 if file is shared else 0x80000000)
            part["leaves"] = key
            ignored = {p["m_PathID"] for p in data["IgnoredColliders"]}
            # IScp106PassableDoor. DoorVariant state decides IsScp106Passable at runtime.
            passable = name in ("BreakableDoor", "PryableDoor", "BasicNonInteractableDoor")
            door_leaves[file.name, data["m_GameObject"]["m_PathID"]] = (key, ignored, passable)
            if not name.endswith("ElevatorDoor"):
                part["cfg"] = door_config(name, data, file.objects[b["pathId"]], file)
            if name == "BreakableDoor":
                raw += bytes([0, data["_restrict106WhileLocked"]])
            elif name == "PryableDoor":
                raw += bytes([data["_restrict106WhileLocked"]])
            elif name == "BasicNonInteractableDoor":
                raw += bytes([data["_blockScp106"]])
            elif name == "CheckpointDoor":
                raw += bytes(1)
        elif name == "AirlockController":
            part["airlock"] = [door_key(file, data["_doorA"]["m_PathID"]), door_key(file, data["_doorB"]["m_PathID"]),
                               data["_lockdownDuration"], data["_lockdownCooldown"]]
            part["colliders"] = interactables[file.name, b["pathId"]]
        elif name == "EmergencyDoorRelease":
            part["release"] = [door_key(file, data["_controlledDoor"]["m_PathID"]), data["_initialTimer"]]
            part["colliders"] = interactables[file.name, b["pathId"]]
        elif name == "RoomLightController":
            raw = struct.pack("<B5f", 1, *data["OverrideColor"].values(), data["EnabledIntensityMultiplier"])
        elif name == "LandlinePhone":
            part["phone"] = data["<PhoneName>k__BackingField"]
            part["colliders"] = interactables[file.name, b["pathId"]]
            _, _, pos, rot, _ = relative(file.objects[b["pathId"]])
            part["pose"] = [pos, rot]
            raw = struct.pack("<i", data["<CurState>k__BackingField"])
        elif name in LOCKERS:
            raw = struct.pack("<H", data["OpenedChambers"])
            if name == "PedestalScpLocker":
                raw += bytes(1)  # _drawerOpen is a non-serialized bool.
        elif name == "Snowpile":
            raw = bytes(28) + struct.pack("<i", data["_remainingUses"])
        elif name in ("EmergencyGenerator", "Scp079Generator"):
            raw = struct.pack("<ffBh", data["_totalActivationTime"], data["_totalDeactivationTime"], 0, 0)
        elif name == "TeslaGate":
            raw = struct.pack("<f", data["InactiveTime"])
        elif name == "BlastDoor":
            raw = bytes([1])
            part["rig"] = rigs.animator(animator(file.objects[b["pathId"]]), ("IsOpen",))
        elif name in ("AlphaWarheadNukesitePanel", "EnvironmentalAlarmSync", "WorkstationController", "Scp914Controller"):
            raw = bytes([data[dict(AlphaWarheadNukesitePanel="enabled", EnvironmentalAlarmSync="IsEnabled",
                                  WorkstationController="Status", Scp914Controller="_knobSetting")[name]]])
        else:
            raw = bytes(dict(AlphaWarheadActivationPanel=1, BreakableGlass=1, EscapeBarrier=1,
                HelicopterSequenceAnimator=8, HubertMoon=4, Intercom=9, IntercomDisplay=2,
                Scp559Cake=15, Scp956Pinata=19, Scp2536Controller=2,
                WallableSmallNodeRoomConnector=1).get(name, 0))
        return dict(part, initial=list(raw))

    def identity(obj):
        key = (obj.assets_file.name, obj.path_id)
        entry = prefabs[key]
        assert not entry["serverOnly"] and not entry["visible"]
        transform = entry["transform"]
        return dict(point=relative(obj)[2] if key in anchors else None,
                    parts=[component(b, obj.assets_file) for b in entry["behaviours"]],
                    local=list(transform["localPosition"].values()),
                    rotation=list(transform["localRotation"].values()),
                    scale=list(transform["localScale"].values()))

    def structure_settings():
        distributor, = (fields(o) for name, o in scripts(scene) if name == "StructureDistributor")
        settings = ref(distributor["Settings"])
        preset = fields(settings)
        templates = []
        for ptr in preset["SpawnableStructures"]:
            obj = ref(ptr, settings.assets_file)
            data = fields(obj)
            net, = (p for (file, _), p in prefabs.items() if file == obj.assets_file.name
                    and p["pathId"] == data["m_GameObject"]["m_PathID"])
            curve = [[k[f] if abs(k[f]) != float("inf") else None for f in ("time", "value", "inSlope", "outSlope")]
                     for k in data["MinMaxProbability"]["m_Curve"]]
            transform = obj.parse_monobehaviour_head().m_GameObject.read().m_Component[0].component.read()
            roots[resources][data["m_GameObject"]["m_PathID"]] = net["assetId"]
            templates.append(dict(asset=net["assetId"], kind=data["StructureType"], curve=curve,
                                  template=identity(obj.assets_file.objects[net["identityPathId"]])))
        return dict(delay=preset["SpawnerDelay"], unfreeze=preset["UnfreezeDelay"], templates=templates)

    def room(obj):
        if obj.path_id in rooms:
            return obj.path_id
        assert obj.assets_file is shared
        go = obj.parse_monobehaviour_head().m_GameObject.read()
        data = fields(obj)
        identifier, = (fields(b) for entry in go.m_Component
                       if (b := entry.component.deref()).type.name == "MonoBehaviour"
                       and dump.script(b)[1].endswith("RoomIdentifier"))
        root = data["m_GameObject"]["m_PathID"]
        objects = [shared.objects[i] for (file,i), p in prefabs.items()
                   if file == shared.name and p["rootGameObjectPathId"] == root]
        objects.sort(key=lambda o: relative(o)[1])
        roots[shared][root] = obj.path_id
        rooms[obj.path_id] = dict(objects=list(map(identity, objects)),
            structures=[s for _, s in sorted(structures[root])],
            sockets=[s for _,s in sorted(sockets[root], key=lambda v:v[0])],
            items=[s for _,s in sorted(item_spawnpoints[root], key=lambda v:v[0])],
            **(dict(sinkholes=sinkholes[root]) if sinkholes[root] else {}),
            **(dict(pit_items=pit_items[root]) if pit_items[root] else {}),
            **(dict(cake=cakes[root]) if root in cakes else {}),
            **(dict(trees=[t for _, t in sorted(trees[root])]) if trees[root] else {}),
            scale=vector(shared.objects[root].read().m_Component[0].component.read().m_LocalScale),
            name=identifier["Name"], shape=identifier["Shape"], special=bool(data["SpecialRoom"]),
            minimum=data["MinAmount"], maximum=data["MaxAmount"], weight=data["ChanceMultiplier"],
            adjacent=data["AdjacentChanceMultiplier"])
        return obj.path_id

    def variants(ptr):
        obj = ref(ptr)
        result = {0: room(obj)}
        for v in fields(obj)["HolidayVariants"]:
            target = v["<Result>k__BackingField"]
            if target["m_PathID"]:
                result[v["<Holiday>k__BackingField"]] = room(ref(target, shared))
        return result

    def helicopter():
        def get(ptr):
            return ref(ptr, shared)
        def position(ptr):
            return relative(get(ptr))[2]
        spawner, = (fields(o) for n, o in scripts(shared) if n == "HelicopterSequenceSpawner")
        dummy = fields(get(spawner["_dummyTemplate"]))
        animator = fields(get(spawner["_sequenceAnimator"]))
        arrival = animator["_arrivalAnimation"]
        path = fields(get(arrival["<Path>k__BackingField"]))
        waypoints = [relative(get(p))[2:4] for p in path["<Waypoints>k__BackingField"]]
        hover, rotation = waypoints[-1]
        assert path["<SamplesPerSegment>k__BackingField"] == 32
        def curve(name):
            return [[k["time"], k["value"], k["inSlope"], k["outSlope"]] for k in arrival[f"<{name}>k__BackingField"]["m_Curve"]]
        flight = dict(waypoints=[[p, list(geometry.rotate(r, (0, 0, 1)))] for p, r in waypoints],
                      progress=curve("ProgressCurve"), banking=curve("BankingIntensityOverTime"),
                      response=arrival["<BankingResponse>k__BackingField"], tilt=arrival["<MaxTilt>k__BackingField"],
                      drag=arrival["<DragCoefficient>k__BackingField"])
        go = get(animator["_helicopterPrefab"]).read()
        details, = (fields(c.component.deref()) for c in go.m_Component
                    if c.component.type.name == "MonoBehaviour"
                    and dump.script(c.component.deref())[1].endswith("HelicopterDetailsAnims"))
        def rope(ptr):
            anim = get(ptr)
            deployer, = (fields(c.component.deref()) for c in anim.parse_monobehaviour_head().m_GameObject.read().m_Component
                         if c.component.type.name == "MonoBehaviour"
                         and dump.script(c.component.deref())[1].endswith("HelicopterRopeDeployer"))
            assert (deployer["_segmentCount"], deployer["_solverIterations"]) == (32, 8)
            eject = fields(anim)
            _, _, pos, rot, _ = relative(anim)
            return dict(at=pos, forward=list(geometry.rotate(rot, (0, 0, 1))), length=deployer["_length"],
                        damping=deployer["_damping"], packed=eject["_packedLength"], speed=eject["_ejectionSpeed"],
                        delay=eject["_deployDelay"])
        return dict(waiting=position(spawner["_undeployedSpawnpoint"]),
                    points=[position(p) for p in spawner["_spawnpoints"]],
                    delay=list(spawner["_minMaxDeployDelay"].values()),
                    hover=hover, rotation=rotation, flight=flight, ropes=[rope(p) for p in details["_ropes"]],
                    grab=position(dummy["_rappelingReferencePose"]),
                    arrival=arrival["<ProgressCurve>k__BackingField"]["m_Curve"][-1]["time"],
                    auto_return=animator["_serverAutoReturnTime"],
                    deploy=arrival["<RopeToggleTime>k__BackingField"],
                    retract=animator["_departAnimation"]["<RopeToggleTime>k__BackingField"],
                    stages=[dummy[k]["<ToggleOnDuration>k__BackingField"]
                            for k in ("_jumpOut", "_rappelling", "_restoring")],
                    speed=dummy["_moveSpeed"], acceleration=dummy["_moveAcceleration"],
                    move_time=dummy["_serverMoveToSpawnTime"])

    def chaos_car():
        def get(ptr):
            return ref(ptr, shared)
        def place(ptr):
            return list(relative(get(ptr))[2:4])
        def key(ptr, value):
            go = get(ptr).read().m_GameObject.path_id
            roots[shared][go] = value
            return value
        player, = (fields(o) for n, o in scripts(shared) if n == "ChaosCarAnimPlayer")
        receiver = get(player["_receiver"])
        body = receiver.parse_monobehaviour_head().m_GameObject.read()
        roots[shared][receiver.parse_monobehaviour_head().m_GameObject.path_id] = 0x32000000
        parent = body.m_Component[0].component.read().m_Father
        effects = fields(get(fields(receiver)["_effects"]))
        barrier, = (o for n, o in scripts(shared) if n == "EscapeBarrier")
        data = fields(barrier)
        bounds = data["_civilianDetectionRange"]
        frames = fields(get(player["_data"]))["<Frames>k__BackingField"]
        return dict(key=0x32000000, parent=list(relative(parent.deref())[2:4]), spawn=place(player["<Spawnpoint>k__BackingField"]),
                    kill_speed=effects["_speedKillThld"],
                    frames=[[round(v, 5) for part in (f["<Pose>k__BackingField"][k] for k in ("position", "rotation"))
                             for v in part.values()] for f in frames],
                    range=dict(pose=list(relative(barrier)[2:4]), center=list(bounds["m_Center"].values()),
                               half=list(bounds["m_Extent"].values())),
                    bars=[dict(key=key(b["_targetTransform"], 0x31000000+i), pose=place(b["_targetTransform"]),
                               axis=list(b["_rotationAxis"].values()), angles=[b["_closedRotation"], b["_openRotation"]],
                               acceleration=list(b["_accelerationMinMax"].values()), speed=list(b["_speedMinMax"].values()),
                               dampen=b["_dampen"], spring=b["_spring"], pause=b["_pauseOnStateChange"],
                               threshold=b["_applyPauseThld"],
                               frames=[b["<ChaosCarOpenFrame>k__BackingField"], b["<ChaosCarCloseFrame>k__BackingField"]])
                          for i, b in enumerate(data["_barriers"])])

    connectors = []
    settings, = (fields(o) for n,o in scripts(resources) if n == "RoomConnectorDistributorSettings")
    for ptr in settings["SpawnableConnectors"]:
        obj = ref(ptr, resources)
        data = fields(obj)["SpawnData"]
        go = obj.parse_monobehaviour_head().m_GameObject.read()
        net, = (c.component.deref() for c in go.m_Component if c.component.type.name == "MonoBehaviour"
                and dump.script(c.component.deref())[1] == "Mirror.NetworkIdentity")
        roots[resources][go.m_Component[0].component.read().m_GameObject.path_id] = fields(net)["_assetId"]
        connectors.append(dict(kind=data["ConnectorType"], asset=fields(net)["_assetId"],
            template=identity(net), minimum=data["MinInstances"], maximum=data["MaxInstances"],
            low=data["MinPercent"], high=data["MaxPercent"]))

    chambers = {}
    manager = managers["ElevatorManager"]
    for group, ptr in [(-1, manager["_defaultChamber"])] + [(p["Group"], p["Prefab"]) for p in manager["_customChambers"]]:
        obj = ref(ptr)
        a = fields(obj)
        root = a["m_GameObject"]["m_PathID"]
        prefab, = (p for p in prefabs.values() if p["file"] == resources.name and p["pathId"] == root)
        asset = prefab["assetId"]
        roots[resources][root] = asset
        if "_bounds" in a:
            center = list(a["_bounds"]["m_Center"].values())
            half = list(a["_bounds"]["m_Extent"].values())
        else:
            center = list(a["_boundsCenter"].values())
            half = [a["_boundsSize"]/2, a["_boundsHeight"]/2, a["_boundsSize"]/2]
        _, _, offset, rotation, _ = relative(ref(a["_waypoint"], resources))
        extra = {}
        if "_resizer" in a:
            resizer = ref(a["_resizer"], resources).read()
            handler = fields(ref(a["_spawnHandler"],resources))
            extra = dict(arrival_level=handler["<SpawnpointDestinationLevel>k__BackingField"],
                         reset_level=handler["<ResetDestinationLevel>k__BackingField"],
                         padding=handler["<SpawnpointPadding>k__BackingField"],
                         height_offset=handler["<SpawnpointHeightOffset>k__BackingField"],
                         length_scale=a["_boundsLengthScale"], geometry_key=0x30000000+group)
            resizers[group] = (root,resizer.m_GameObject.path_id)
        if "_doorAnimator" in a:
            extra["rig"] = rigs.animator(ref(a["_doorAnimator"], resources), ("isOpen",))
        if "_sequenceAnimator" in a:
            waypoint = resources.name, ref(a["_waypoint"], resources).parse_monobehaviour_head().m_GameObject.path_id
            rigs.wanted = {waypoint}
            extra["rig"] = rigs.animator(ref(a["_sequenceAnimator"], resources), ("CurDestination", "CurSequence"))
            rigs.wanted = ()
            keys = a["_boundsScaleOverTravel"]["m_Curve"]
            extra.update(carrier=rigs.bones[(None, *waypoint)][1], ticks=a["_animatorTicksWhileActive"],
                         shrink=[[k[f] if abs(k[f]) != float("inf") else None
                                  for f in ("time", "value", "inSlope", "outSlope")] for k in keys])
        def curve(name):
            return [[k[f] for f in ("time","value","inSlope","outSlope")]
                    for k in a.get("_"+name, {}).get("m_Curve", [])]
        chambers[group] = dict(**extra, asset=asset, panels=panels[resources.name,root], open=a["_doorOpenTime"], center=center, half=half, offset=offset, rotation=rotation,
            random=bool(a["_randomInitialDestination"]), close=a["_doorCloseTime"], travel=a["_travelTime"],
            teleport=a["_teleportRelativeTime"], lag=a["_serverLagCompensation"], turn=a.get("_rotationTime",0),
            translation=curve("translationCurve"), rotation_curve=curve("rotationCurve"),
            departure=curve("departureTranslationCurve"), arrival=curve("arrivalTranslationCurve"),
            parts=[[b["class"].split(".")[-1], b["syncInterval"]] for b in prefab["behaviours"]])

    hearing = {}
    audio = {}
    charge = {}
    controllers = {}
    motors = {}
    spawns = {}
    conditional = {}
    handlers = {"StandardSpawnpointHandler", "ConditionalSpawnpointHandler",
                "RoundConsistentSpawnpointHandler", "ScpStandardSpawnpoint", "Scp953SpawnpointHandler"}
    for name, obj in scripts(resources):
        if name == "Scp096ChargeAbility":
            a = fields(obj)
            charge = dict(offset=list(a["_detectionOffset"].values()),
                          extents=list(a["_detectionExtents"].values()))
        if name == "Scp096AudioPlayer":
            audio.update({v["State"]: v["MaxDistance"] for v in fields(obj)["_rageStatesAudioClips"]})
        if name == "Scp939VisibilityController":
            hearing = {k[1:]: v for k,v in fields(obj).items() if k.startswith("_")}
        if name.endswith("MovementModule"):
            a = fields(obj)
            if "CharacterControllerSettings" in a:
                go = obj.parse_monobehaviour_head().m_GameObject.read()
                for c in go.m_Component:
                    if c.component.type.name != "MonoBehaviour":
                        continue
                    b = c.component.deref()
                    if not dump.script(b)[1].endswith("Role"):
                        continue
                    # SCP-953 ends with managed references. Read only the role data prefix.
                    nodes = dump.tree(*dump.script(b)).m_Children
                    prefix = nodes[:next((i for i,n in enumerate(nodes) if n.m_Name == "references"), len(nodes))]
                    role = b.read_typetree(nodes=TypeTreeNode(0, "MonoBehaviour", "Base", 0, 0, prefix),
                                           check_read=False)
                    key = role.get("_roleId", role.get("_roleTypeId"))
                    if key is None:
                        continue
                    fall = fields(ref(a["FallDamageSettings"], resources))
                    extra = {}
                    if "_team" in role:
                        extra["team"] = role["_team"]
                    if name == "Scp096MovementModule":
                        extra = dict(jump_rage=a["_jumpSpeedRage"])
                    preset = fields(ref(a["CharacterControllerSettings"], resources))
                    motors[key] = dict(**extra,preset=a["CharacterControllerSettings"]["m_PathID"],
                        camera_offset=preset["CameraOffset"],
                        health=role.get("_maxHealth"), crouch=a["CrouchHeightRatio"],
                        fall={k: fall[k] for k in ("Enabled", "MinVelocity", "Power", "Multiplier", "Absolute",
                                                  "ImmunityTime", "MaxDamage")},
                        speeds=[a[x+"Speed"] for x in ("Crouch","Sneak","Walk","Sprint","Jump")])
        if name == "CharacterControllerSettingsPreset":
            a = fields(obj)
            assert all(x == 0 for x in a["Center"].values())
            controllers[obj.path_id] = [a[k] for k in ("Height","Radius","SlopeLimit","StepOffset","SkinWidth","MinMoveDistance")]
        if name not in handlers:
            continue
        data = fields(obj)
        if name == "Scp953SpawnpointHandler":
            key = 30
        else:
            role = fields(ref(data["<Role>k__BackingField"], resources))
            key = role.get("_roleId", role.get("_roleTypeId"))
        if name == "ConditionalSpawnpointHandler":
            conditional[key] = {
                entry["Condition"]: dict(
                    elevators=[v["_fGroup"] for v in entry["ElevatorSpawnpoints"]],
                    bulkheads=[v["_fDoorName"] for v in entry["BulkheadSpawnpoints"]],
                    helicopter=bool(entry["HelicopterSpawnpoints"]))
                for entry in data["_conditionalSpawnpoints"]}
        bounds = data["Spawnpoints"] if "Spawnpoints" in data else [data["_roomSpawnpoint"]]
        spawns[key] = [dict(name=b["_fName"], zone=b["_fZone"], shape=b["_fShape"],
                            point=list(b["_localPoint"].values()), yaw=b["_lookAngle"],
                            variance=b["_angleVar"], size=[b["_width"], b["_length"]],
                            grid=[b["_wNum"], b["_lNum"]], near=b["_requireDistanceFrom"],
                            distance=b["_distanceRequiredMeters"]) for b in bounds]
    zones = []
    for ptr in managers["SeedSynchronizer"]["_zoneGenerators"]:
        zone = fields(ref(ptr))
        single = "Prefab" in zone
        candidates = [zone["Prefab"]] if single else zone["CompatibleRooms"]
        height = zone["_spawnPosition"]["position"]["y"] if single else zone["_zoneHeight"]
        zones.append(dict(zone=zone["TargetZone"], height=height,
                          rooms=list(map(variants, candidates)), atlases=list(map(scan, zone.get("Atlases", [])))))
    variants = []
    for group, (root, child) in resizers.items():
        chamber = chambers[group]
        # The arrival door carries the non-unit scale, the holding stop has unit scale.
        scale, = {tuple(v) for v in stop_scales[group].values() if v != [1.,1.,1.]}
        chamber["stop_scale"] = scale
        key = chamber["geometry_key"]
        variants.append((resources,{root:key},{child:scale}))
        obj = next(o for n, o in scripts(resources) if n.endswith("ElevatorChamber")
                   and fields(o)["m_GameObject"]["m_PathID"] == root)
        chamber["rig"] = rigs.animator(ref(fields(obj)["_doorAnimator"], resources), ("isOpen",), None, key, {child: scale})
    distributor = structure_settings()
    car = chaos_car()
    geometry.export(dump, roots, walls, door_leaves,
                    INTERACTABLE_COLLIDERS, variants, rigs)
    rigs.write()
    return dict(distributor=distributor, helicopter=helicopter(), chaos_car=car, charge=charge,audio=audio,hearing=hearing,motors=motors, chambers=chambers, controllers=controllers, rooms=rooms, scenarios=sorted(scenarios.values(), key=lambda s: s["id"]), connectors=connectors, spawns=spawns, conditional=conditional, glyphs=[dict(shape=p["RoomShape"], rooms=p["SpecificRooms"],
                             angles=p["RoomRotations"]) for p in pairs], zones=zones)


if __name__ == "__main__":
    dump = Dump(Path(sys.argv[1]).resolve())
    if "--cameras" in sys.argv:
        data = extract(dump, camera_only=True)
        (OUTPUT / "cameras.json").write_text(json.dumps(data, separators=(",", ":")) + "\n",
                                             encoding="utf8", newline="\n")
        sys.exit()
    data = extract(dump)
    if "--colliders-only" in sys.argv[2:]:
        sys.exit(0)
    print([(z["zone"], len(z["rooms"]), list(map(len, z["atlases"]))) for z in data["zones"]])
    text = json.dumps(data, separators=(",", ":"), allow_nan=False)
    (OUTPUT / "layout.json").write_text(text + "\n", encoding="utf8", newline="\n")
