"""Extract item templates, body armor and firearm subcomponents in wire order."""
import json
import sys
from pathlib import Path
from dump import Dump, OUTPUT, PPtr, TypeTreeNode
from voice_lines import collection_names


# Animation events with a server side effect. AudioModule.PlayClientside, the grip
# layers and the relayed viewmodel events only reach the holder's own client.
SERVER_EVENTS = {
    "ServerCycleAction", "ServerUnloadChambered", "ServerLockBolt", "Equip", "ServerInsertMagazine",
    "ServerInsertEmptyMagazine", "ServerRemoveMagazine", "ServerLoadAmmoFromInventory",
    "StopReloadingAndUnloading", "Pump", "UnloadAllChambers", "RotateCylinder", "ServerWithholdAmmo",
    "InsertAmmoFromClip", "SetCocked", "OnCockingAnimComplete", "OnDecockingAnimComplete",
    "ServerRandomize", "EndSpin", "SkipFrames", "SetAttachmentReady", "ServerDropClutter",
    "PlayNormal", "PlayQuiet", "EndShootingAnimation", "FinishReloading",
    "ServerDropBatteryConditionally", "ForceExitAds",
    "EnableGripLayer", "DisableGripLayer",
    "ServerDestroyItem", "Play"}


def animator(dump, resources, prefab, manager, clip_index, attachment_ids, clutter_ids):
    """Firearm.ServerSideAnimator layers that raise events or hold tagged states."""
    go = PPtr(assetsfile=resources, **prefab["m_GameObject"]).deref().read()
    component, = (c.component.read() for c in go.m_Component if c.component.type.name == "Animator")
    controller, overrides = component.m_Controller.deref(), {}
    if controller.type.name == "AnimatorOverrideController":
        data = controller.read()
        overrides = {p.m_OriginalClip.path_id: p.m_OverrideClip for p in data.m_Clips if p.m_OverrideClip}
        controller = data.m_Controller.deref()
    tree, clips = controller.read_typetree(), controller.read().m_AnimationClips
    names = dict(tree["m_TOS"])
    data = tree["m_Controller"]
    values = data["m_Values"]["data"]["m_ValueArray"]
    defaults = data["m_DefaultValues"]["data"]
    params = []
    for v in values:
        key = {1: "m_FloatValues", 3: "m_IntValues", 4: "m_BoolValues", 9: "m_BoolValues"}[v["m_Type"]]
        params.append([names[v["m_ID"]], v["m_Type"], float(defaults[key][v["m_Index"]])])
    param_index = {v["m_ID"]: i for i, v in enumerate(values)}

    def clip_length(node):
        ptr = clips[node["m_ClipID"]]
        clip = overrides.get(ptr.path_id, ptr).read().m_MuscleClip
        return (clip.m_StopTime - clip.m_StartTime) * node["m_Duration"]

    def motion(state):
        """Length of the clip, or of the children of a 1D blend tree."""
        trees = state["m_BlendTreeConstantArray"]
        if not trees or not trees[0]["data"]["m_NodeArray"]:
            return [None, []]
        nodes = [n["data"] for n in trees[0]["data"]["m_NodeArray"]]

        def length(i):
            node = nodes[i]
            if node["m_ClipID"] < len(clips):
                return clip_length(node)
            children = [length(c) for c in node["m_ChildIndices"]]
            return sum(children) / max(len(children), 1)
        root = nodes[0]
        if root["m_ClipID"] < len(clips) or root["m_BlendType"] != 0:
            return [None, [[0.0, length(0)]]]
        thresholds = root["m_Blend1dData"]["data"]["m_ChildThresholdArray"]
        return [param_index[root["m_BlendEventID"]], [[t, length(c)] for t, c in zip(thresholds, root["m_ChildIndices"])]]

    def transition(t):
        t = t["data"]
        conditions = [[param_index[c["data"]["m_EventID"]], c["data"]["m_ConditionMode"], c["data"]["m_EventThreshold"]]
                      for c in t["m_ConditionConstantArray"]]
        return dict(to=t["m_DestinationState"], duration=t["m_TransitionDuration"], fixed=bool(t["m_HasFixedDuration"]),
                    offset=t["m_TransitionOffset"], exit=t["m_ExitTime"] if t["m_HasExitTime"] else None,
                    repeat=bool(t["m_CanTransitionToSelf"]), when=conditions)

    events = {}
    for event in manager["Events"]:
        calls = []
        for call in event["Action"]["m_PersistentCalls"]["m_Calls"]:
            method, args = call["m_MethodName"], call["m_Arguments"]
            if method not in SERVER_EVENTS:
                continue
            arg = {3: args["m_IntArgument"], 6: args["m_BoolArgument"]}.get(call["m_Mode"], 0)
            if method == "ServerLoadAmmoFromInventory" and call["m_Mode"] == 1:
                arg = 2**31 - 1
            elif method == "SetAttachmentReady":
                arg = attachment_ids[args["m_ObjectArgument"]["m_PathID"]]
            elif method in ("PlayNormal", "PlayQuiet"):
                arg = clip_index(args["m_ObjectArgument"])
            elif method == "Play":
                arg = list(collection_names(dump)).index(args["m_ObjectArgument"]["m_PathID"])
            elif method == "ServerDropClutter":
                arg = clutter_ids[call["m_Target"]["m_PathID"]]
            calls.append([method, int(arg)])
        if calls:
            clip = PPtr(assetsfile=resources, **event["Clip"]).deref().read()
            events.setdefault(event["NameHash"] & 0xffffffff, []).append(
                [event["Frame"], event["LengthFrames"], clip.m_SampleRate, calls])
    mask = manager["AffectedLayers"]["_maskValue"]
    return data, names, params, motion, transition, events, mask


def animator_layers(dump, resources, prefab, manager, clip_index, attachment_ids, clutter_ids, synced, inspected):
    data, names, params, motion, transition, events, mask = animator(
        dump, resources, prefab, manager, clip_index, attachment_ids, clutter_ids)
    layers = []
    for index, layer in enumerate(data["m_LayerArray"]):
        machine = data["m_StateMachineArray"][layer["data"]["m_StateMachineIndex"]]["data"]
        states = [s["data"] for s in machine["m_StateConstantArray"]]
        tags = {names.get(s["m_TagID"], "") for s in states}
        if not (mask >> index & 1 or index in synced or inspected >> index & 1 or "Reload" in tags):
            continue
        out = []
        for s in states:
            path = names[s["m_FullPathID"]]
            speed_param = [i for i, p in enumerate(params) if s["m_SpeedParamID"] and names.get(s["m_SpeedParamID"]) == p[0]]
            tag = names.get(s["m_TagID"], "")
            out.append(dict(name=path.split(".")[-1], hash=s["m_NameID"] & 0xffffffff, speed=s["m_Speed"],
                            multiplier=speed_param[0] if speed_param else None,
                            tag=tag if tag in ("Reload", "Idle") else "", loops=bool(s["m_Loop"]), motion=motion(s),
                            events=events.get(s["m_NameID"] & 0xffffffff, []) if mask >> index & 1 else [],
                            transitions=[transition(t) for t in s["m_TransitionConstantArray"]]))
        # A state whose clip has no length would never advance.
        layers.append(dict(index=index, events=bool(mask >> index & 1), inspect=bool(inspected >> index & 1),
                           default=machine["m_DefaultState"], states=out,
                           any=[transition(t) for t in machine["m_AnyStateTransitionConstantArray"]]))
    return dict(params=params, layers=layers, synced=[i for i in synced])


def firearm(dump, resources, fields, prefab):
    def field(obj, key):
        return obj[f"<{key}>k__BackingField"]

    gun = dict(weight=field(prefab, "BaseWeight"), length=field(prefab, "BaseLength"),
               category=field(prefab, "FirearmCategory"), modules=[], attachments=[])
    # AudioModule._registeredClips: modules register in Init order, AudioModule
    # appends its event clips without deduplication (the later index wins).
    registered, index_of = [], {}

    def register(ptr):
        if ptr["m_PathID"] != 0 and ptr["m_PathID"] not in index_of:
            registered.append(ptr["m_PathID"])
            index_of[ptr["m_PathID"]] = len(registered) - 1

    def clip_index(ptr):
        return index_of.get(ptr["m_PathID"], 255)

    def params(values):
        return [[p["Parameter"], p["Value"]] for p in values if not p["UIOnly"]]

    def pattern(p):
        return dict(pellets=[[v["x"], v["y"]] for v in p["PredefinedPellets"]], hits=p["MaxHits"],
                    randomness=p["Randomness"], scale=p["OverallScale"])

    def hitscan(data):
        return dict(damage=field(data, "BaseDamage"), penetration=field(data, "BasePenetration"),
                    full=field(data, "FullDamageDistance"), falloff=field(data, "DamageFalloffDistance"),
                    inaccuracy=field(data, "BaseBulletInaccuracy"))

    gunshots = []
    attachment_ids, overrides = {}, []
    unique_ids, tiers = {}, {}
    synced, inspected, impact, clutter, clutter_ids = [], 0, None, [], {}
    for ptr in field(prefab, "AllSubcomponents"):
        obj = PPtr(assetsfile=resources, **ptr).deref()
        name = dump.script(obj)[1].split(".")[-1]
        data = fields(obj)
        # SubcomponentBase.SyncId is the index in this array, attachments included.
        gun["modules"].append(name)
        if name == "AttachmentDependentHitreg":
            overrides = [o["_attachment"]["m_PathID"] for o in data["_overrideHitregs"]]
        if "_slot" in data and "_weight" in data:
            attachment_ids[ptr["m_PathID"]] = len(gun["attachments"])
            unique_ids[field(data, "UniqueComponentId")] = len(gun["attachments"])
            gun["attachments"].append(dict(
                name=data["_name"], slot=data["_slot"], weight=data["_weight"], length=data["_length"],
                params=params(data.get("_params", []))))
            if name == "BuckshotPatternAttachment":
                gun["attachments"][-1]["pattern"] = pattern(field(data, "Pattern"))
            for o in data.get("_overrides", []):
                assert not o["Condition"]["OtherConditions"] and not o["Condition"]["Any"]
                gun["attachments"][-1].setdefault("overrides", []).append(
                    [[[c["Link"]["Id"], c["DesiredStatus"]] for c in o["Condition"]["AttachmentConditions"]],
                     params(o["Params"])])
        if name in ("MagazineModule", "Scp127MagazineModule"):
            gun["magazine"] = dict(capacity=data["_defaultCapacity"], ammo=data["_ammoType"],
                                   fixed=bool(data["IsFixedMagazine"]))
            if name == "Scp127MagazineModule":
                tiers.update(regeneration=[[t["BulletsPerSecond"], t["PostFireDelay"]] for t in data["_regenerationPerTier"]],
                             kill_ammo=field(data, "KillBonus"), rank_ammo=field(data, "RankUpBonus"))
        elif name == "EventBasedEquipperModule":
            gun["randomize"] = bool(field(data, "RandomizeOnEquip"))
        elif name in ("AutomaticActionModule", "Scp127ActionModule"):
            gun["action"] = dict(rate=field(data, "BaseFireRate"), chamber=field(data, "ChamberSize"),
                                 travel=field(data, "BoltTravelTime"),
                                 locks=bool(field(data, "MagLocksBolt")), open=bool(field(data, "OpenBolt")))
            if name == "Scp127ActionModule":
                tiers["rates"] = [[t["Tier"], t["FireRate"]] for t in data["_fireRates"]]
            register(data["_dryfireSound"])
            for shot in data["_gunshotSounds"]:
                for sound in shot["RandomSounds"]:
                    register(sound)
            gunshots = [(shot, "auto") for shot in data["_gunshotSounds"]]
            gun["dry"] = data["_dryfireSound"]
        elif name == "PumpActionModule":
            for sound in data["_shotClipPerBarrelIndex"]:
                register(sound)
            register(data["_dryFireClip"])
            gun["pump"] = dict(barrels=data["_numberOfBarrels"], shots=data["_baseShotsPerTriggerPull"],
                               pumping=data["_basePumpingDuration"], cooldown=data["_baseCooldownAfterShot"])
            gunshots = [(data["_shotClipPerBarrelIndex"], "pump")]
            gun["dry"] = data["_dryFireClip"]
        elif name == "DoubleActionModule":
            for key in ("_dryFireClip", "_doubleActionClip", "_cockingClip", "_decockingClip"):
                register(data[key])
            for sound in data["_fireClips"]:
                register(sound)
            gun["double"] = dict(time=data["_baseDoubleActionTime"], cooldown=data["_basePostShotCooldown"])
            gunshots = [(data["_fireClips"], "double")]
            gun["dry"] = data["_dryFireClip"]
            gun["double_clips"] = [data[k] for k in ("_doubleActionClip", "_cockingClip", "_decockingClip")]
        elif name == "CylinderAmmoModule":
            gun["cylinder"] = dict(capacity=data["_defaultCapacity"], ammo=field(data, "AmmoType"),
                                   offset=data["_ammoInsertionOffset"])
        elif name == "AudioModule":
            gun["audio"] = dict(range=field(data, "BaseGunshotRange"),
                                pitch=data["_gunshotSoundRandomization"])
            for sound in data["_eventClips"]:
                registered.append(sound["m_PathID"])
                index_of[sound["m_PathID"]] = len(registered) - 1
        elif name == "DisruptorAudioModule":
            gun["audio"] = dict(range=field(data, "BaseGunshotRange"), pitch=data["_gunshotSoundRandomization"])
            for sound in data["_eventClips"]:
                registered.append(sound["m_PathID"])
                index_of[sound["m_PathID"]] = len(registered) - 1
            modes = [data["_singleShotAudio"], data["_rapidFireAudio"]]
            disruptor = [m[k] for m in modes
                         for k in ("ClipActionNormal", "ClipActionLast", "ClipFiringNormal", "ClipFiringLast")]
            for sound in disruptor:
                register(sound)
            gun["audio"]["disruptor"] = [clip_index(c) for c in disruptor]
        elif name == "BuckshotHitreg":
            gun["buckshot"] = dict(hit=hitscan(data), pattern=pattern(field(data, "BasePattern")), attachments=[])
        elif name == "SubsequentShotsInaccuracyModule":
            # StatModifier: only Inactive and Multiply are used.
            modifier = data["_optionalModifier"]
            assert modifier["Mode"] in (0, 2)
            gun["subsequent"] = modifier["Modifier"] if modifier["Mode"] else 1.0
        elif name in ("SingleBulletHitscan", "MultiBarrelHitscan", "Scp127Hitscan"):
            gun["hit"] = hitscan(data)
            if name == "Scp127Hitscan":
                tiers["stats"] = [[t["Tier"], t["Damage"], t["Penetration"], t["BulletAccuracy"]] for t in data["_statPairs"]]
            if name == "MultiBarrelHitscan":
                gun["hit"]["barrels"] = [[b[k] for k in ("RightPosition", "TopPosition",
                                                         "RightDirection", "TopDirection")]
                                         for b in data["_barrels"]]
        elif name == "MovementPenaltyModule":
            gun["penalty"] = [field(data, prefix + "PenaltyPercent")
                              for prefix in ("MinSprint", "MaxSprint", "MinStamina", "MaxStamina")]
        elif name == "MovementInaccuracyModule":
            gun["running"] = [field(data, "MinPenalty"), field(data, "MaxPenalty")]
        elif name in ("AnimationTriggerReloaderModule", "RevolverClipReloaderModule",
                      "AnimationToggleableReloaderModule"):
            gun["reload_random"] = bool(data["_randomize"])
        elif name == "EventManagerModule":
            manager = data
        elif name == "AnimatorSpectatorSyncModule":
            synced = data["_layers"]
        elif name == "SimpleInspectorModule":
            inspected = data["_inspectLayer"]["_maskValue"]
        elif name == "AnimatorStateSetterModule":
            # AttachmentSlot ids, AttachmentParam names and Owner.GetRoleId() exposed to the Animator.
            gun["exposed"] = dict(slots=data["_exposedSlots"], params=data["_exposedParams"],
                                  role=bool(data["_setRoleId"]))
        elif name == "ImpactEffectsModule":
            impact = data
        elif name == "ClutterDroppingModule":
            clutter_ids[ptr["m_PathID"]] = len(clutter)
            clutter.append((len(gun["modules"]) - 1, data))
        elif name == "Scp127TierManagerModule":
            tiers.update(kill=field(data, "KillBonus"), passive=field(data, "PassiveExpAmount"),
                         interval=field(data, "PassiveExpInterval"),
                         thresholds=[t["RequiredDamage"] for t in field(data, "Thresholds")])
        elif name == "Scp127HumeModule":
            tiers.update(shield=[t["MaxShield"] for t in data["_maxPerTier"]],
                         shield_regen=field(data, "ShieldRegenRate"), shield_decay=field(data, "ShieldDecayRate"),
                         damage_pause=field(data, "ShieldOnDamagePause"),
                         unequip_delay=field(data, "UnequipDecayDelay"))
        elif name == "A7BurnEffectModule":
            gun["burn"] = [data["_maxDuration"], data["_perShotDuration"], data["_forwardOffset"], data["_radius"]]
    if tiers:
        gun["scp127"] = tiers
    gun["animator"] = animator_layers(dump, resources, prefab, manager, clip_index, attachment_ids, clutter_ids, synced, inspected)
    if impact is not None:
        def settings(s):
            tracer = s["TracerPrefab"]
            if tracer["m_PathID"] != 0:
                tracer = dump.script(PPtr(assetsfile=resources, **tracer).deref())[1].split(".")[-1]
            else:
                tracer = None
            return dict(bullet=s["BulletholeDecal"], glass=s["GlassCrackDecal"], bleeds=not s["DisableBleeding"],
                        tracer=tracer)
        # AttachmentLink.Id is the UniqueComponentId of the attachment.
        gun["impact"] = dict(base=settings(field(impact, "BaseSettings")), overrides=[
            [unique_ids[field(o, "Attachment")["Id"]], settings(field(o, "Settings"))]
            for o in field(impact, "AttachmentOverrides")])
    if clutter:
        def checks(ptr):
            obj = PPtr(assetsfile=resources, **ptr).deref()
            return bool(fields(obj).get("_doubleCheckNoAmmo", False))
        gun["clutter"] = [dict(module=module, empty_only=checks(data["_template"]), overrides=[
            dict(any=bool(o["Evaluator"]["Any"]), empty_only=checks(o["Override"]),
                 attachments=[[unique_ids[c["Link"]["Id"]], c["DesiredStatus"]]
                              for c in o["Evaluator"]["AttachmentConditions"]],
                 other=o["Evaluator"]["OtherConditions"])
            for o in data["_attachmentOverrides"]]) for module, data in clutter]
    # Gunshot clip indices: [ShotClipIdOverride, min chambered, max chambered, clips].
    shots = []
    for definition, kind in gunshots:
        if kind == "auto":
            shots.append([definition["ClipId"], definition["MinChamberedRounds"],
                          definition["MaxChamberedRounds"], [clip_index(c) for c in definition["RandomSounds"]]])
        else:
            shots.append([0, 0, 255, [clip_index(c) for c in definition]])
    if "audio" in gun:
        gun["audio"]["shots"] = shots
        if "dry" in gun:
            gun["audio"]["dry"] = clip_index(gun["dry"])
        if "double_clips" in gun:
            gun["audio"]["double"] = [clip_index(c) for c in gun["double_clips"]]
    gun.pop("dry", None)
    gun.pop("double_clips", None)
    if overrides:
        # AttachmentDependentHitreg: the first enabled override attachment wins.
        gun["buckshot"]["attachments"] = [attachment_ids[o] for o in overrides]
    for a in gun["attachments"]:
        for o in a.get("overrides", []):
            o[0] = [[unique_ids[link], status] for link, status in o[0]]
    if "PickupBarrel" in prefab:
        gun["barrel"] = prefab["PickupBarrel"]
    assert len(gun["attachments"]) <= 32 and len(gun["modules"]) < 255
    return gun


def barrel_tip(dump, resources, fields, item):
    """BarrelTipExtension of a world model: position and direction in its root space."""
    model = fields(PPtr(assetsfile=resources, **item["<WorldModel>k__BackingField"]).deref())
    root = PPtr(assetsfile=resources, **model["m_GameObject"]).deref().read()

    def rotate(q, v):
        cross = [q.y * v[2] - q.z * v[1] + q.w * v[0], q.z * v[0] - q.x * v[2] + q.w * v[1],
                 q.x * v[1] - q.y * v[0] + q.w * v[2]]
        return [v[0] + 2 * (q.y * cross[2] - q.z * cross[1]), v[1] + 2 * (q.z * cross[0] - q.x * cross[2]),
                v[2] + 2 * (q.x * cross[1] - q.y * cross[0])]
    transforms = [root.m_Transform.read()]
    while transforms:
        node = transforms.pop()
        transforms += [c.read() for c in node.m_Children]
        for c in node.m_GameObject.read().m_Component:
            obj = c.component.deref()
            if obj.type.name != "MonoBehaviour" or dump.script(obj)[1].split(".")[-1] != "BarrelTipExtension":
                continue
            data = fields(obj)
            point = [data["_baselineOffset"][k] * 0.001 for k in "xyz"]
            direction = [data["_localDirection"][k] for k in "xyz"]
            while node.object_reader.path_id != root.m_Transform.path_id:
                s, p = node.m_LocalScale, node.m_LocalPosition
                point = rotate(node.m_LocalRotation, [point[0] * s.x, point[1] * s.y, point[2] * s.z])
                point = [point[0] + p.x, point[1] + p.y, point[2] + p.z]
                direction = rotate(node.m_LocalRotation, direction)
                node = node.m_Father.read()
            return [point, direction]


def curve(c):
    def finite(v):
        return v if abs(v) != float("inf") else None
    return [[finite(k[f]) for f in ("time", "value", "inSlope", "outSlope")] for k in c["m_Curve"]]


def throwable(dump, resources, fields, by_behaviour, a):
    """ThrowableItem settings plus the ThrownProjectile prefab fields."""
    def settings(s):
        return dict(velocity=s["StartVelocity"], upwards=s["UpwardsFactor"], trigger=s["TriggerTime"],
                    torque=[s["StartTorque"][k] for k in "xyz"])
    record = dict(weak=settings(a["WeakThrowSettings"]), full=settings(a["FullThrowSettings"]),
                  anim=a["ThrowingAnimTime"], cancel=a["CancelAnimTime"], pin=a["_pinPullTime"],
                  post=a["_postThrownAnimationTime"], repickupable=bool(a["_repickupable"]),
                  inspect=bool(a["_inspectOnEquip"]))
    if "_cookedSettings" in a:
        record["cooked"] = settings(a["_cookedSettings"])
    ptr = a["Projectile"]
    if ptr["m_PathID"] == 0 or ptr["m_PathID"] not in by_behaviour:
        return record
    obj = PPtr(assetsfile=resources, **ptr).deref()
    p = fields(obj)
    cls = dump.script(obj)[1].split(".")[-1]
    proj = dict(cls=cls, asset=by_behaviour[ptr["m_PathID"]]["assetId"])
    # Collider radius of the projectile root for the server rigid body.
    go = PPtr(assetsfile=resources, **p["m_GameObject"]).deref().read_typetree()
    for c in go["m_Component"]:
        comp = PPtr(assetsfile=resources, **c["component"]).deref()
        if comp.type.name in ("SphereCollider", "CapsuleCollider"):
            proj["collider"] = comp.read_typetree()["m_Radius"]
    if "_fuseTime" in p:
        proj["fuse"] = p["_fuseTime"]
    if cls == "ExplosionGrenade":
        proj["explosion"] = dict(
            radius=p["MaxRadius"], scp=p["ScpDamageMultiplier"], damage=curve(p["_playerDamageOverDistance"]),
            effect=curve(p["_effectDurationOverDistance"]), door=curve(p["_doorDamageOverDistance"]),
            burned=p["_burnedDuration"], deafened=p["_deafenedDuration"], concussed=p["_concussedDuration"],
            minimal=p["_minimalDuration"], force=p["_rigidbodyBaseForce"], lift=p["_rigidbodyLiftForce"],
            hume=p["_humeShieldMultipler"])
    elif cls == "FlashbangGrenade":
        proj["flash"] = dict(
            blind=p["BlindTime"], blinding=curve(p["_blindingOverDistance"]),
            away=curve(p["_turnedAwayBlindingDistance"]), deafen=curve(p["_deafenDurationOverDistance"]),
            away_deafen=curve(p["_turnedAwayDeafenDurationOverDistance"]),
            surface=p["_surfaceZoneDistanceIntensifier"], blur=p["_additionalBlurDuration"],
            minimal=p["_minimalEffectDuration"])
    elif cls == "Scp018Projectile":
        proj["scp018"] = dict(
            radius=p["_radius"], max=p["_maximumVelocity"], bounce=p["_onBounceVelocityAddition"],
            activation=p["_activationVelocitySqr"], damage=curve(p["_damageOverVelocity"]),
            door=p["_doorDamageMultiplier"], scp=p["_scpDamageMultiplier"], ff=p["_friendlyFireTime"],
            hitreg=p["_bounceHitregRadius"], flyby=p["_flybyHitregRadius"])
    elif cls == "Scp2176Projectile":
        proj["lockdown"] = p["LockdownDuration"]
    if "_selfDamageDelay" in p:
        # FlybyDetectorProjectile and its SingleTrajectoryProjectile base.
        assert p["_stopProjectileOnImpact"] and not p["_allowMultipleTriggering"]
        assert p["_friendlyFireInteraction"] in (0, 1)  # UseFriendlyFireConfig, CollideWithEveryone
        proj["flyby"] = dict(radius=p["<ProjectileRadius>k__BackingField"], destroy=p["_destroyTime"],
                             delay=p["_selfDamageDelay"], everyone=bool(p["_friendlyFireInteraction"]))
    record["projectile"] = proj
    return record


# ItemBase.Weight overrides that are constants in code.
FIXED_WEIGHTS = {"Coin": 0.0025, "RagdollMover": 1.0, "TapeItem": 0.35, "JailbirdItem": 1.7,
                 "MarshmallowItem": 0.0, "MicroHIDItem": 25.1, "RadioItem": 1.7, "Scp1509Item": 1.7,
                 "FlashlightItem": 0.7, "LanternItem": 0.7}


def extract(dump, world_models=None):
    resources = dump.files["resources.assets"]
    prefabs = json.loads((OUTPUT / "prefabs.json").read_text(encoding="utf8"))
    by_behaviour = {b["pathId"]: p for p in prefabs for b in p["behaviours"]}

    def fields(obj):
        nodes = dump.tree(*dump.script(obj)).m_Children
        end = next((i for i, n in enumerate(nodes) if n.m_Name == "references"), len(nodes))
        return obj.read_typetree(nodes=TypeTreeNode(0, "MonoBehaviour", "Base", 0, 0, nodes[:end]),
                                 check_read=False)

    db, = (o for o in resources.objects.values() if o.type.name == "MonoBehaviour"
           and dump.script(o)[1] == "FastResources.FastResourcesDatabase")
    items = {}
    for pair in fields(db)["_resources"]:
        if not pair["TypeName"].startswith("InventorySystem.Items.ItemBase,"):
            continue
        for order, ptr in enumerate(pair["Resources"]):
            obj = PPtr(assetsfile=resources, **ptr).deref()
            a = fields(obj)
            cls = dump.script(obj)[1].split(".")[-1]
            record = dict(cls=cls, category=a["Category"], order=order)
            # ItemBase.Rarity and ItemFlags (Scp106PocketItemManager.GetRarity).
            record["rarity"] = a["Rarity"]
            record["flags"] = a["_itemFlags"]["NumericalValue"]
            torque = a["ThrowSettings"]
            record["torque"] = [[torque[k][axis] for axis in "xyz"] for k in ("RandomTorqueA", "RandomTorqueB")]
            drop = a["PickupDropModel"]["m_PathID"]
            if drop in by_behaviour:
                record["pickup"] = by_behaviour[drop]["assetId"]
                model = fields(PPtr(assetsfile=resources, **a["PickupDropModel"]).deref())
                if "SavedAmmo" in model:
                    record["ammo"] = dict(saved=model["SavedAmmo"], max=model["_maxDisplayedValue"])
            if "<FirearmCategory>k__BackingField" in a:
                if world_models is not None:
                    ptr = a["<WorldModel>k__BackingField"]
                    model = PPtr(assetsfile=resources, **ptr).deref()
                    world_models[a["ItemTypeId"]] = PPtr(assetsfile=resources, **fields(model)["m_GameObject"]).deref().read()
                if cls == "ParticleDisruptor":
                    a["PickupBarrel"] = barrel_tip(dump, resources, fields, a)
                record["firearm"] = firearm(dump, resources, fields, a)
                gun = record["firearm"]
                record["weight"] = gun["weight"]
            elif "_weight" in a:
                record["weight"] = a["_weight"]
            if "WeakThrowSettings" in a:
                record["throwable"] = throwable(dump, resources, fields, by_behaviour, a)
            if "UseTime" in a and "MaxCancellableTime" in a:
                # UsableItem and Consumable timings; Painkillers add the regeneration curve.
                def finite(v):
                    return v if abs(v) != float("inf") else None
                record["usable"] = dict(use=a["UseTime"], cancel=a["MaxCancellableTime"],
                    activation=a.get("_activationTime"),
                    curve=[[finite(k[f]) for f in ("time", "value", "inSlope", "outSlope")]
                           for k in a["_healProgress"]["m_Curve"]] if "_healProgress" in a else None)
            elif cls in FIXED_WEIGHTS:
                record["weight"] = FIXED_WEIGHTS[cls]
            elif cls == "AmmoItem":
                record["weight"] = 0.25 + record.get("ammo", {}).get("saved", 0) * 0.01
            elif "_weight" in a:
                pass
            elif cls in ("KeycardItem", "ChaosKeycardItem", "SingleUseKeycardItem"):
                gfx = PPtr(assetsfile=resources, **a["<KeycardGfx>k__BackingField"]).deref()
                record["weight"] = round(0.01 + fields(gfx)["<ExtraWeight>k__BackingField"], 6)
                record["open_doors"] = bool(a["<OpenDoorsOnThrow>k__BackingField"])
            else:
                record["weight"] = 1.0
            if "_staminaUseMultiplier" in a:
                record["armor"] = dict(
                    helmet=a["HelmetEfficacy"], vest=a["VestEfficacy"],
                    civilian=a["CivilianClassDownsidesMultiplier"],
                    stamina=a["_staminaUseMultiplier"], movement=a["_movementSpeedMultiplier"],
                    ammo=[[x["AmmoType"], x["Limit"]] for x in a["AmmoLimits"]],
                    categories=[[x["Category"], x["Limit"]] for x in a["CategoryLimits"]])
            if "<Details>k__BackingField" in a:
                # KeycardItem.GetPermissions: the first IDoorPermissionProvider detail.
                # CustomPermsDetail is per-serial and SingleUseKeycardItem overrides it.
                for ptr in a["<Details>k__BackingField"]:
                    detail = PPtr(assetsfile=resources, **ptr).deref()
                    kind = dump.script(detail)[1].split(".")[-1]
                    if kind == "PredefinedPermsDetail":
                        d = fields(detail)
                        record["keycard"] = [d["_containmentLevel"], d["_armoryLevel"], d["_adminLevel"]]
                        break
                    if kind == "CustomPermsDetail":
                        record["keycard"] = None
                        break
                if "_singleUsePermissions" in a:
                    record["single_use"] = [a["_singleUsePermissions"], a["_allowClosingDoors"]]
            key = a["ItemTypeId"]
            assert key not in items, key
            items[key] = record
    return dict(sorted(items.items()))


if __name__ == "__main__":
    data = extract(Dump(Path(sys.argv[1]).resolve()))
    text = json.dumps(data, separators=(",", ":"), allow_nan=False)
    (OUTPUT / "items.json").write_text(text + "\n", encoding="utf8", newline="\n")
    print(len(data), "items")
