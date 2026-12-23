"""Extract CharacterModel.AllSubcontrollers of each model: the sync index order."""
import json
import sys
from pathlib import Path
from dump import Dump, OUTPUT

# IModelSubcontroller implementations.
CLASSES = {
    "AntiWallclipSubcontroller", "CullingSubcontroller", "DamagedAnimation", "DamagedEffectSubcontroller",
    "DestructibleModelPart", "EmotionSubcontroller", "FeetStabilizerSubcontroller", "GlowInTheDarkSubcontroller",
    "HandPoseSubcontroller", "HumeDestroyedAnimation", "IdlePoseRetainerSubcontroller", "InventorySubcontroller",
    "JigglePhysicsSubcontroller", "LookatSubcontroller", "OverlayAnimationsSubcontroller", "PounceAnimation",
    "Scp953GrappleReceiverSubcontroller", "SecondaryRigsSubcontroller", "SlashAnimation", "TailEyesVisuals",
    "TeammateOutlineSubcontroller", "VulpineTraitsManagerSubcontroller", "WearableSubcontroller"}


def extract(dump):
    models = {}

    def walk(transform, found):
        go = transform.m_GameObject.read()
        if not go.m_IsActive:
            return
        for component in go.m_Component:
            obj = component.component.deref()
            if obj.type.name == "MonoBehaviour":
                name = dump.script(obj)[1].split(".")[-1]
                if name in CLASSES:
                    found.append(name)
        for child in transform.m_Children:
            walk(child.read(), found)

    for obj in dump.files["resources.assets"].objects.values():
        if obj.type.name != "MonoBehaviour" or not dump.script(obj)[1].startswith("PlayerRoles."):
            continue
        name = dump.script(obj)[1].split(".")[-1]
        if not name.endswith("Model"):
            continue
        go = obj.parse_monobehaviour_head().m_GameObject.read()
        found = []
        walk(go.m_Component[0].component.read(), found)
        if found:
            models[go.m_Name] = found
    return dict(sorted(models.items()))


if __name__ == "__main__":
    models = extract(Dump(Path(sys.argv[1]).resolve()))
    print(len(models), "models")
    text = json.dumps(models, separators=(",", ":"), allow_nan=False)
    (OUTPUT / "subcontrollers.json").write_text(text + "\n", encoding="utf8", newline="\n")
