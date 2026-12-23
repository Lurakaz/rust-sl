"""Export the C# types StripdownCommand can reach by reflection.

reflection.json lists every type of Northwood.SCPSL, the members of those that
derive from UnityEngine.Object, their SyncVars and enums, and the component
classes of each networked prefab or scene object.
"""

import json
import sys
from pathlib import Path

import dnfile

from dump import OUTPUT, Dump

PRIMITIVES = {2: "bool", 3: "char", 4: "sbyte", 5: "byte", 6: "short", 7: "ushort", 8: "int", 9: "uint", 10: "long", 11: "ulong",
              12: "float", 13: "double", 14: "string", 0x18: "nint", 0x19: "nuint", 0x1C: "object"}
PRIVATE, STATIC = 1, 0x10
ROOT = "UnityEngine.Object"


def compressed(data, at):
    a = data[at]
    if a < 0x80:
        return a, at + 1
    if a < 0xC0:
        return (a & 0x3F) << 8 | data[at+1], at + 2
    return (a & 0x1F) << 24 | data[at+1] << 16 | data[at+2] << 8 | data[at+3], at + 4


class Assembly:
    def __init__(self, path):
        self.tables = dnfile.dnPE(str(path)).net.mdtables
        rows = self.tables.TypeDef.rows
        outer = {id(n.NestedClass.row): n.EnclosingClass.row for n in self.tables.NestedClass.rows} if self.tables.NestedClass else {}

        def name(row):
            if id(row) in outer:
                return f"{name(outer[id(row)])}+{row.TypeName}"
            return f"{row.TypeNamespace}.{row.TypeName}" if str(row.TypeNamespace) else str(row.TypeName)

        self.names = {id(row): name(row) for row in rows}
        self.types = {self.names[id(row)]: row for row in rows}
        self.properties = {id(m.Parent.row): m.PropertyList for m in self.tables.PropertyMap.rows}
        self.constants = {id(c.Parent.row): c for c in self.tables.Constant.rows}
        self.accessors = {}
        for s in self.tables.MethodSemantics.rows:
            self.accessors.setdefault(id(s.Association.row), []).append(s.Method.row)
        self.synced = set()
        for c in self.tables.CustomAttribute.rows:
            owner = getattr(c.Type.row, "Class", None)
            if owner is not None and str(getattr(owner.row, "TypeName", "")) == "SyncVarAttribute":
                self.synced.add(id(c.Parent.row))
        self.flags = {id(c.Parent.row) for c in self.tables.CustomAttribute.rows
                      if getattr(c.Type.row, "Class", None) is not None
                      and str(getattr(c.Type.row.Class.row, "TypeName", "")) == "FlagsAttribute"}

    def reference(self, row):
        if row is None:
            return None
        if id(row) in self.names:
            return self.names[id(row)]
        if not hasattr(row, "TypeName"):
            return self.signature(row.Signature.value, 0)[0]
        scope = getattr(row.ResolutionScope, "row", None) if hasattr(row, "ResolutionScope") else None
        if scope is not None and hasattr(scope, "TypeName"):
            return f"{self.reference(scope)}+{row.TypeName}"
        return f"{row.TypeNamespace}.{row.TypeName}" if str(row.TypeNamespace) else str(row.TypeName)

    def token(self, data, at):
        value, at = compressed(data, at)
        table = (self.tables.TypeDef, self.tables.TypeRef, self.tables.TypeSpec)[value & 3]
        return self.reference(table.rows[(value >> 2) - 1]), at

    def signature(self, data, at):
        kind = data[at]
        at += 1
        if kind in PRIMITIVES:
            return PRIMITIVES[kind], at
        if kind in (0x11, 0x12):
            return self.token(data, at)
        if kind in (0x1F, 0x20):
            return self.signature(data, self.token(data, at)[1])
        if kind in (0x0F, 0x10, 0x1D):
            inner, at = self.signature(data, at)
            return inner + {0x0F: "*", 0x10: "&", 0x1D: "[]"}[kind], at
        if kind in (0x13, 0x1E):
            number, at = compressed(data, at)
            return f"!{number}", at
        if kind == 0x15:
            name, at = self.signature(data, at)
            count, at = compressed(data, at)
            arguments = []
            for _ in range(count):
                argument, at = self.signature(data, at)
                arguments.append(argument)
            return f"{name}[{','.join(arguments)}]", at
        return "?", len(data)

    def members(self, row):
        """Instance fields as [name, type, private, synced] and properties without the last."""
        fields, properties = [], []
        for f in row.FieldList:
            f = f.row
            bits = f.struct.Flags
            if not bits & STATIC:
                fields.append([str(f.Name), self.signature(f.Signature.value, 1)[0], int(bits & 7 == PRIVATE), int(id(f) in self.synced)])
        for p in self.properties.get(id(row), ()):
            p = p.row
            data = p.Type.value
            if not data[0] & 0x20 or data[1]:
                continue
            private = all(m.struct.Flags & 7 == PRIVATE for m in self.accessors.get(id(p), ()))
            properties.append([str(p.Name), self.signature(data, 2)[0], int(private)])
        return fields, properties

    def enum(self, name):
        row = self.types.get(name)
        if row is None or self.reference(row.Extends.row) != "System.Enum":
            return None
        values = {}
        for f in row.FieldList:
            f = f.row
            if id(f) in self.constants:
                data = self.constants[id(f)].Value.value
                signed = self.constants[id(f)].struct.Type in (4, 6, 8, 10)
                values.setdefault(str(int.from_bytes(data, "little", signed=signed)), str(f.Name))
        base = next(self.signature(f.row.Signature.value, 1)[0] for f in row.FieldList if not f.row.struct.Flags & STATIC)
        return dict(base=base, flags=id(row) in self.flags, values=values)


def main():
    directory = Path(sys.argv[1]).resolve()
    managed = directory / "Managed"
    game = Assembly(managed / "Northwood.SCPSL.dll")
    others = [Assembly(managed / f) for f in ("Mirror.dll", "UnityEngine.CoreModule.dll")]
    found = {}
    for assembly in reversed([game, *others]):
        found.update({name: (assembly, row) for name, row in assembly.types.items()})

    def bases(name):
        while name in found:
            yield name
            assembly, row = found[name]
            name = assembly.reference(row.Extends.row) if row.Extends else None

    types, enums, structs = {}, {}, {}

    def add_enum(kind):
        for a in (game, *others):
            if e := a.enum(kind):
                enums[kind] = e

    def add_struct(kind):
        """A synced struct: its fields and whether it overrides ToString."""
        if kind not in found or kind in types or kind in enums or kind in structs:
            return
        assembly, row = found[kind]
        fields, properties = assembly.members(row)
        text = any(str(m.row.Name) == "ToString" for m in row.MethodList)
        structs[kind] = dict(text=text, fields=fields, properties=properties)
        for f in fields:
            add_enum(f[1])

    wanted = [n for n in game.types if ROOT in bases(n)]
    for name in [*wanted, "UnityEngine.GameObject", "UnityEngine.Transform", "Mirror.NetworkIdentity"]:
        for n in bases(name):
            if n in types or n == "System.Object":
                continue
            assembly, row = found[n]
            fields, properties = assembly.members(row)
            parent = assembly.reference(row.Extends.row)
            types[n] = dict(base=parent if parent in found else None, game=assembly is game, fields=fields, properties=properties)
    for kind in {f[1] for t in types.values() for f in t["fields"] if f[3]} | {"Mirror.SyncMode", "Mirror.SyncDirection"}:
        add_enum(kind)
        add_struct(kind)
    names = [n for n in game.types if n not in types and "<" not in n]

    # Every GameObject with a NetworkBehaviour: its name and component classes,
    # each with its index in NetworkIdentity.NetworkBehaviours or -1.
    dump = Dump(directory)
    objects, classes = {}, {}
    for file in ("prefabs.json", "scene_objects.json"):
        for entry in json.loads((OUTPUT / file).read_text(encoding="utf8")):
            content = dump.files[entry["file"]].objects
            index = {b["pathId"]: i for i, b in enumerate(entry["behaviours"])}
            holders = dict.fromkeys([content[entry["identityPathId"]].parse_monobehaviour_head().m_GameObject.path_id,
                                     *(b["gameObjectPathId"] for b in entry["behaviours"])])
            nodes = []
            for holder in holders:
                node = content[holder].read()
                components = []
                for c in node.m_Component:
                    c = c.component.deref()
                    kind = dump.script(c)[1] if c.type.name == "MonoBehaviour" else f"UnityEngine.{c.type.name}"
                    components.append([classes.setdefault(kind, len(classes)), index.get(c.path_id, -1)])
                nodes.append([node.m_Name, components])
            objects[str(entry["sceneId"] or entry["assetId"])] = nodes
    result = dict(types=types, names=names, enums=enums, structs=structs, classes=list(classes), objects=objects)
    text = json.dumps(result, separators=(",", ":"))
    (OUTPUT / "reflection.json").write_text(text + "\n", encoding="utf8", newline="\n")
    print(len(types), "types", len(names), "names", len(enums), "enums", list(structs), len(objects), "objects", len(text), "bytes")


if __name__ == "__main__":
    main()
