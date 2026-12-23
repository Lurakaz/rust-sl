"""Extract Mirror networking metadata from a Mono dedicated server build."""

import argparse
import json
import re
from functools import cache
from pathlib import Path

import UnityPy
from UnityPy.classes.PPtr import PPtr
from UnityPy.enums import ClassIDType
from UnityPy.helpers.Tpk import get_typetree_node
from UnityPy.helpers.TypeTreeGenerator import TypeTreeGenerator
from UnityPy.helpers.TypeTreeNode import TypeTreeNode


FACILITY = "Assets/_Scenes/Facility.unity"
OUTPUT = Path(__file__).resolve().parents[2] / "data"


def reference(obj):
    return {"file": obj.assets_file.name, "pathId": obj.path_id}


def local_transform(transform):
    def vector(value, axes):
        return {axis: getattr(value, axis) for axis in axes}

    return {
        "localPosition": vector(transform.m_LocalPosition, "xyz"),
        "localRotation": vector(transform.m_LocalRotation, "xyzw"),
        "localScale": vector(transform.m_LocalScale, "xyz"),
    }


class Dump:
    def __init__(self, directory):
        files = sorted(
            str(p) for p in directory.iterdir()
            if p.suffix == ".assets" or re.fullmatch(r"globalgamemanagers|level\d+", p.name)
        )
        env = UnityPy.load(*files)
        self.files = {f.name: f for f in env.files.values()}
        global_managers = self.files["globalgamemanagers"]
        settings, = (o.read_typetree() for o in global_managers.objects.values()
                     if o.type.name == "BuildSettings")
        self.scenes = {f"level{i}": path for i, path in enumerate(settings["scenes"])}
        self.version = global_managers.unity_version
        self.header = get_typetree_node(ClassIDType.MonoBehaviour, global_managers.version)
        self.generator = TypeTreeGenerator(self.version)
        self.generator.load_local_dll_folder(str(directory / "Managed"))
        self.base = self.tree("Mirror", "Mirror.NetworkBehaviour")
        self.scripts = {}

    @cache
    def tree(self, assembly, name):
        node = self.generator.get_nodes_up(assembly, name)
        # The generated header omits padding after m_Enabled, shifting m_Script.
        header = self.header.m_Children
        if [c.m_Name for c in node.m_Children[:4]] != [c.m_Name for c in header]:
            raise ValueError(f"Unexpected MonoBehaviour layout for {name}")
        return TypeTreeNode(0, node.m_Type, node.m_Name, 0, 0, header + node.m_Children[4:])

    def script(self, obj):
        ptr = obj.parse_monobehaviour_head().m_Script
        if not ptr:
            return "", ""
        script = ptr.deref()
        key = (script.assets_file.name, script.path_id)
        if key not in self.scripts:
            data = script.read()
            name = f"{data.m_Namespace}.{data.m_ClassName}".lstrip(".")
            self.scripts[key] = data.m_AssemblyName, name
        return self.scripts[key]

    @cache
    def is_behaviour(self, assembly, name):
        # Serialized inherited fields precede the derived class's fields.
        fields = self.tree(assembly, name).m_Children
        base = self.base.m_Children
        return len(fields) >= len(base) and all(
            (a.m_Name, a.m_Type) == (b.m_Name, b.m_Type)
            for a, b in zip(fields[4:], base[4:])
        )

    def behaviours(self, transform, root):
        go = transform.m_GameObject
        for entry in go.read().m_Component:
            obj = entry.component.deref()
            if obj.type.name != "MonoBehaviour":
                continue
            assembly, name = self.script(obj)
            if not assembly:
                # Stripped components can contain just the Unity header.
                if obj.byte_size != 32:
                    raise ValueError(f"Unknown script with payload: {reference(obj)}")
                continue
            if not self.is_behaviour(assembly, name):
                continue
            fields = obj.read_typetree(nodes=self.base, check_read=False)
            yield {
                "class": name,
                "pathId": obj.path_id,
                "gameObjectPathId": go.path_id,
                **({"transform": local_transform(transform)} if go.path_id != root else {}),
                "syncDirection": fields["syncDirection"],
                "syncMode": fields["syncMode"],
                "syncInterval": fields["syncInterval"],
            }
        for child in transform.m_Children:
            yield from self.behaviours(child.read(), root)

    def identity(self, obj):
        fields = obj.read_typetree(nodes=self.tree(*self.script(obj)))
        go = obj.parse_monobehaviour_head().m_GameObject.deref()
        data = go.read()
        transform, = (c.component.read() for c in data.m_Component
                      if c.component.type.name in ("Transform", "RectTransform"))
        root = transform
        while root.m_Father:
            root = root.m_Father.read()
        return {
            "name": data.m_Name,
            **reference(go),
            "rootGameObjectPathId": root.m_GameObject.path_id,
            "identityPathId": obj.path_id,
            "assetId": fields["_assetId"],
            "sceneId": fields["sceneId"],
            "serverOnly": bool(fields["serverOnly"]),
            "visible": fields["visible"],
            "transform": local_transform(transform),
            "behaviours": list(self.behaviours(transform, go.path_id)),
        }

    def component(self, obj):
        assembly, name = self.script(obj)
        fields = obj.read_typetree(nodes=self.tree(assembly, name))
        header = obj.parse_monobehaviour_head()
        if fields["m_Script"]["m_PathID"] != header.m_Script.path_id:
            raise ValueError(f"Misaligned header for {name}")
        return {
            "class": name,
            **reference(obj),
            "gameObjectPathId": header.m_GameObject.path_id,
            "enabled": bool(header.m_Enabled),
            **{k: v for k, v in fields.items() if not k.startswith("m_")},
        }

    def manager(self, obj, prefabs):
        def resolve(ptr):
            return PPtr(assetsfile=obj.assets_file, **ptr).deref()

        def prefab(ptr):
            go = resolve(ptr)
            match, = (p for p in prefabs
                      if (p["file"], p["pathId"]) == (go.assets_file.name, go.path_id))
            return {**reference(go), "name": match["name"], "assetId": match["assetId"]}

        result = self.component(obj)
        result["playerPrefab"] = prefab(result["playerPrefab"])
        result["spawnPrefabs"] = [prefab(p) for p in result["spawnPrefabs"]]
        result["transport"] = self.component(resolve(result["transport"]))
        if result["transport"].get("authCode"):
            raise ValueError("Refusing to export a nonempty transport authCode")
        # Managed bool fields are emitted as UInt8 by TypeTreeGeneratorAPI.
        for fields in (result, result["snapshotSettings"], result["transport"]):
            for key in ("dontDestroyOnLoad", "runInBackground", "autoStartServerBuild",
                        "autoConnectClientBuild", "disconnectInactiveConnections",
                        "autoCreatePlayer", "timeInterpolationGui", "dynamicAdjustment",
                        "useUpnP", "ipv6Enabled", "useNativeSockets",
                        "simulatePacketLoss", "simulateLatency"):
                if key in fields:
                    fields[key] = bool(fields[key])
        return {"unityVersion": self.version, "scene": self.scenes[obj.assets_file.name], **result}

    def extract(self):
        prefabs, scene_objects, managers = [], [], []
        fast_resources = {}
        for file in self.files.values():
            for obj in file.objects.values():
                if obj.type.name != "MonoBehaviour":
                    continue
                _, name = self.script(obj)
                if name == "CustomNetworkManager":
                    managers.append(obj)
                if name == "FastResources.NetworkedFastResourceDatabase":
                    db = obj.read_typetree(nodes=self.tree(*self.script(obj)))
                    for index, ptr in enumerate(db["_resources"]):
                        target = PPtr(assetsfile=file, **ptr).deref()
                        fast_resources[target.assets_file.name, target.path_id] = index
                if name != "Mirror.NetworkIdentity":
                    continue
                record = self.identity(obj)
                if file.name in self.scenes:
                    scene = self.scenes[file.name]
                    if scene != FACILITY:
                        raise ValueError(f"Unexpected scene identity in {scene}")
                    scene_objects.append({"scene": scene, **record})
                else:
                    prefabs.append(record)
        manager, = managers
        for p in prefabs:
            key = p["file"], p["identityPathId"]
            if key in fast_resources:
                p["fastResourceIndex"] = fast_resources.pop(key)
        if fast_resources:
            raise ValueError("Networked fast resources without prefab identities")
        return self.manager(manager, prefabs), prefabs, scene_objects


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path, help="Path to SCPSL_Data")
    args = parser.parse_args()
    manager, prefabs, objects = Dump(args.directory.resolve()).extract()
    player, = (p for p in prefabs if p["assetId"] == manager["playerPrefab"]["assetId"])
    if not any(b["class"] == "ReferenceHub" for b in player["behaviours"]):
        raise ValueError("Player is missing ReferenceHub")
    if not objects or not all(p["sceneId"] for p in objects) or any(p["sceneId"] for p in prefabs):
        raise ValueError("Unexpected scene IDs")
    OUTPUT.mkdir(exist_ok=True)
    for name, data in (("network_manager", manager), ("prefabs", prefabs), ("scene_objects", objects)):
        content = json.dumps(data, indent=2, ensure_ascii=False, allow_nan=False)
        (OUTPUT / f"{name}.json").write_text(content + "\n", encoding="utf-8", newline="\n")
    print(f"{len(prefabs)} prefab identities, {len(objects)} scene identities")
    print(f"Player {player['assetId']}: {len(player['behaviours'])} behaviours")


if __name__ == "__main__":
    main()
