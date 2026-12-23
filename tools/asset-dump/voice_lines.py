"""Extract the SCP-127 and SCP-953 voice lines and the triggers that play them."""
import json
import sys
from pathlib import Path
from dump import Dump, OUTPUT, PPtr


def collection_names(dump):
    """Scp127VoiceLineCollection assets; events and triggers use this order."""
    resources = dump.files["resources.assets"]
    found = {}
    for obj in resources.objects.values():
        if obj.type.name == "MonoBehaviour" and dump.script(obj)[1].endswith(".Scp127VoiceLineCollection"):
            found[obj.path_id] = obj.read_typetree(nodes=dump.tree(*dump.script(obj)))
    return dict(sorted(found.items(), key=lambda p: p[1]["m_Name"]))


def extract(dump):
    resources = dump.files["resources.assets"]

    def deref(ptr):
        return PPtr(assetsfile=resources, **ptr).deref()

    def fields(obj):
        values = obj.read_typetree(nodes=dump.tree(*dump.script(obj)))
        return {k.removeprefix("<").removesuffix(">k__BackingField"): v for k, v in values.items()}

    def name(obj):
        return dump.script(obj)[1].split(".")[-1]

    def single(cls):
        obj, = (o for o in resources.objects.values() if o.type.name == "MonoBehaviour" and name(o) == cls)
        return obj

    def path(ptr):
        return ptr["m_PathID"]

    # SCP-127. Clips become the Scp127VoiceLinesTranslation that identifies them.
    manager = single("Scp127VoiceLineManagerModule")
    database = fields(deref(fields(manager)["_database"]))
    clip = {path(e["Clip"]): e["Translation"] for e in database["Entries"]}
    collections = collection_names(dump)
    order = {p: i for i, p in enumerate(collections)}

    def lines(ptrs):
        return [clip[path(p)] for p in ptrs]

    triggers = []

    def walk(transform):
        go = transform.m_GameObject.read()
        if not go.m_IsActive:
            return
        for component in go.m_Component:
            obj = component.component.deref()
            if obj.type.name == "MonoBehaviour" and name(obj).startswith("Scp127") and name(obj).endswith("VoiceTrigger"):
                triggers.append(name(obj))
        for child in transform.m_Children:
            walk(child.read())

    walk(manager.parse_monobehaviour_head().m_GameObject.read().m_Component[0].component.read())
    scp127 = dict(triggers=triggers, collections=[dict(
        roles=[[r["Roles"], bool(r["AllowTeam"]), bool(r["AllowGeneric"]), lines(r["Lines"])] for r in c["RoleLines"]],
        teams=[[t["Teams"], bool(t["AllowGeneric"]), lines(t["Lines"])] for t in c["TeamLines"]],
        generic=lines(c["GenericLines"]), unique=bool(c["AvoidRepetition"])) for c in collections.values()])

    def collection(trigger, field):
        return order[path(fields(single(trigger))[field])]

    greetings = fields(single("Scp127GreetingsVoiceTrigger"))
    idle = fields(single("Scp127IdleChatterVoiceTrigger"))
    scp127 |= dict(
        bad_aim=collection("Scp127BadAimVoiceTrigger", "_voiceLine"),
        first=order[path(greetings["_firstTimeEquipLines"])], locker=order[path(greetings["_lockerEquipLines"])],
        again=order[path(greetings["_reEquipLines"])], holster=order[path(greetings["_holsterLines"])],
        dropped=order[path(greetings["_droppedLines"])], locker_timeout=greetings["_uniquePickupLineTimeout"],
        idle=order[path(idle["_voiceLines"])], idle_minutes=[idle["_minIdleTimeMinutes"], idle["_maxIdleTimeMinutes"]],
        died=collection("Scp127OnDieVoiceTrigger", "_ownerDiedLines"),
        kill=collection("Scp127OnKillVoiceTrigger", "_onKillLines"),
        rankup=collection("Scp127OnRankupVoiceTrigger", "_rankupLines"),
        waves=[[w["WaveFaction"], order[path(w["Collection"])]]
               for w in fields(single("Scp127SpawnWaveVoiceTrigger"))["_voiceLines"]],
        termination=[[t["Role"], lines(t["Lines"])]
                     for t in fields(single("Scp127TerminationCommentaryVoiceTrigger"))["_commentary"]])

    # SCP-953. A line is its VoiceLineBase.Index in the FastResourcesDatabase.
    db, = (o for o in resources.objects.values() if o.type.name == "MonoBehaviour"
           and dump.script(o)[1] == "FastResources.FastResourcesDatabase")
    pair, = (p for p in fields(db)["_resources"]
             if p["TypeName"].startswith("PlayerRoles.Subroutines.VoiceLines.VoiceLineBase,"))
    index = {path(p): i for i, p in enumerate(pair["Resources"])}

    def takes(ptr):
        line = fields(deref(ptr))
        clips = [{k.removeprefix("<").removesuffix(">k__BackingField"): v for k, v in c.items()}
                 for c in line["Clips"]]
        # Clip duration of Scp953VoiceLinePrevalidator: EffectiveEnd - Trim.x.
        return [line["RepeatPreventionCount"], [c["Pauses"][-1] - c["Trim"]["x"] for c in clips]]

    def indexes(ptrs):
        return [index[path(p)] for p in ptrs]

    def plain(value):
        return {k.removeprefix("<").removesuffix(">k__BackingField"): v for k, v in value.items()}

    cassie = fields(single("Scp953CassieAnnouncementTrigger"))
    spawn = fields(single("Scp953RoundStartTrigger"))
    team = fields(single("Scp953TeammateInteractionTrigger"))
    pain = fields(single("DamagedAnimation"))
    test = fields(single("TestVoiceLineTrigger"))
    speed = team["AccumulationSpeedOverNormalizedDistance"]
    voice = fields(single("VoiceLineManagerSubroutine"))
    scp953 = dict(
        triggers=[name(deref(t)) for t in voice["Triggers"]],
        cooldown=fields(single("Scp953VoiceLinePrevalidator"))["_globalCooldown"],
        lines=[takes(p) for p in pair["Resources"]],
        ntf=indexes(cassie["_ntfSpawnwaveLine"]["_randomLines"]),
        termination=indexes(cassie["_scpTerminationLine"]["_randomLines"]),
        warhead=indexes(cassie["_warheadLine"]["_randomLines"]),
        grapple=indexes(fields(single("Scp953GrappleTrigger"))["_grappleLines"]),
        test=indexes(test["_voiceLines"]), test_delay=test["_delay"],
        kill=[dict(lines=indexes(k["Lines"]), prevent=k["PreventNextCandidateChance"], conditions=k["Conditions"],
                   items=k["Items"], roles=k["Roles"], teams=k["Teams"])
              for k in map(plain, fields(single("Scp953KillHumanTrigger"))["_voiceLines"])],
        spawn_delay=spawn["_delay"], spawn=indexes(spawn["_spawnLines"]),
        teammates=[[i["Role"], indexes(i["VoiceLines"])] for i in map(plain, team["Interactions"])],
        radius=team["DetectionRadius"], damage_cooldown=team["DamageCooldown"], speed=[speed["x"], speed["y"]],
        invalidation=team["FullyAccumulatedInvalidationTime"],
        health_threshold=pain["_healthPercentThld"], health=indexes(pain["_healthThldLines"]["_lines"]),
        hume=indexes(pain["_hsBreakLines"]["_lines"]), generic=indexes(pain["_genericLines"]["_lines"]))
    return dict(scp127=scp127, scp953=scp953)


if __name__ == "__main__":
    data = extract(Dump(Path(sys.argv[1]).resolve()))
    print(len(data["scp127"]["collections"]), "collections", len(data["scp953"]["lines"]), "lines")
    text = json.dumps(data, separators=(",", ":"), allow_nan=False)
    (OUTPUT / "voice_lines.json").write_text(text + "\n", encoding="utf8", newline="\n")
