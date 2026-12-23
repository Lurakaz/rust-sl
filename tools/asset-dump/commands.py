"""Command trees of the built-in handlers, read from the decompiled sources.

usage: commands.py <Northwood.SCPSL decomp> > data/commands.json
"""
import json
import re
import sys
from pathlib import Path

ROOT = Path(sys.argv[1])
TEXT = r'"((?:[^"\\]|\\.)*)"'
HANDLERS = {
    "ra": "RemoteAdminCommandHandler",
    "client": "ClientCommandHandler",
    "console": "GameConsoleCommandHandler",
}
sources = {}
for path in ROOT.rglob("*.cs"):
    text = path.read_text(encoding="utf-8-sig")
    if not re.search(r"\bI?Command\b|ParentCommand|CommandHandler", text):
        continue
    space = re.search(r"^namespace ([\w.]+)", text, re.M)
    for match in re.finditer(r"^\s*public (?:sealed |abstract )?class (\w+)\s*(?::\s*(.*))?$", text, re.M):
        name = f"{space[1]}.{match[1]}" if space else match[1]
        using = re.findall(r"^using ([\w.]+);", text, re.M)
        sources[name] = (text[match.start():], match[2] or "", (space[1] if space else ""), using)


def resolve(name, space, using):
    options = [name] + [f"{u}.{name}" for u in using]
    while space:
        options.append(f"{space}.{name}")
        space = space.rpartition(".")[0]
    return next(o for o in options if o in sources)


def unescape(text):
    return json.loads(f'"{text}"'.replace("\\'", "'"))


def member(text, name):
    found = re.search(rf"(?:string|string\[\]) {name}\b(?:\s*{{[^}}]*}}\s*=|\s*=>)\s*(.*?);", text, re.S)
    return found[1] if found else None


def strings(value):
    if value is None or value.strip() == "null":
        return None
    return [unescape(s) for s in re.findall(TEXT, value)]


def inherited(name, field):
    """An auto property of the class or of the nearest base that has one."""
    text, bases, space, using = sources[name]
    value = member(text, field)
    if value is None:
        for base in re.findall(r"[\w.]+", bases):
            try:
                return inherited(resolve(base, space, using), field)
            except StopIteration:
                continue
    return value


def constant(value, text):
    if value is None:
        return None
    if literal := re.match(TEXT, value):
        return unescape(literal[1])
    found = re.search(rf"const string {re.escape(value)} = {TEXT}", text)
    return unescape(found[1]) if found else None


def command(name):
    text, bases, space, using = sources[name]
    out = {
        "command": constant(member(text, "Command"), text),
        "aliases": strings(member(text, "Aliases")) or [],
        "usage": strings(inherited(name, "Usage")),
        "description": constant(member(text, "Description"), text),
        "hidden": "IHiddenCommand" in bases,
        "type": name,
    }
    if children := registered(name):
        out["commands"] = children
    return out


def registered(name):
    text, _, space, using = sources[name]
    body = re.search(r"void LoadGeneratedCommands\(\)(.*?)\n\t}", text, re.S)
    if not body:
        return []
    found = re.findall(r"RegisterCommand\((?:new ([\w.]+)\(|([\w.]+)\.Create\()", body[1])
    return [command(resolve(a or b, space, using)) for a, b in found]


trees = {key: registered(f"CommandSystem.{name}") for key, name in HANDLERS.items()}
print("{")
for i, (key, tree) in enumerate(trees.items()):
    rows = ",\n".join("  " + json.dumps(c, ensure_ascii=False) for c in tree)
    print(f' "{key}": [\n{rows}\n ]' + ("," if i < 2 else ""))
print("}")
