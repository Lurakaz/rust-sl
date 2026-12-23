"""Dump the serialized fields of every role's subroutines and FPC module.

Usage: python subroutine_fields.py <SCPSL_Data> <out.json>
A reference for the constants quoted in the SCP role modules.
"""
import json, sys
from pathlib import Path
from dump import Dump, PPtr, TypeTreeNode
dump = Dump(Path(sys.argv[1]).resolve())
resources = dump.files["resources.assets"]
def fields(obj):
    nodes = dump.tree(*dump.script(obj)).m_Children
    end = next((i for i, n in enumerate(nodes) if n.m_Name == "references"), len(nodes))
    return obj.read_typetree(nodes=TypeTreeNode(0, "MonoBehaviour", "Base", 0, 0, nodes[:end]), check_read=False)
def deref(ptr):
    if not ptr or ptr["m_PathID"] == 0: return None
    return PPtr(assetsfile=resources, **ptr).deref()
def scal(v, depth=0):
    if isinstance(v,(int,float,bool,str)): return v
    if isinstance(v,dict):
        if set(v)=={"m_FileID","m_PathID"}: return ("ptr:%d" % v["m_PathID"]) if v["m_PathID"] else None
        if depth>3: return "..."
        return {k:scal(x,depth+1) for k,x in v.items() if k not in ("m_GameObject","m_Script","m_Enabled","m_EditorHideFlags","m_EditorClassIdentifier","m_ObjectHideFlags","m_CorrespondingSourceObject","m_PrefabInstance","m_PrefabAsset","m_Name")}
    if isinstance(v,list):
        return [scal(x,depth+1) for x in v[:12]]
    return str(v)
db, = (o for o in resources.objects.values() if o.type.name == "MonoBehaviour" and dump.script(o)[1] == "FastResources.FastResourcesDatabase")
out = {}
for pair in fields(db)["_resources"]:
    if not pair["TypeName"].startswith("PlayerRoles.PlayerRoleBase,"): continue
    for ptr in pair["Resources"]:
        obj = deref(ptr); a = fields(obj); name = dump.script(obj)[1]
        go = obj.parse_monobehaviour_head().m_GameObject.read().m_Name
        rec = {"role": scal(a)}
        sm = deref(a.get("<SubroutineModule>k__BackingField"))
        if sm:
            for p in fields(sm)["AllSubroutines"]:
                sub = deref(p)
                try: rec[dump.script(sub)[1].split(".")[-1]] = scal(fields(sub))
                except Exception as e: rec[dump.script(sub)[1]] = str(e)
        for k in ("<FpcModule>k__BackingField",):
            m = deref(a.get(k))
            if m:
                try: rec["fpc:"+dump.script(m)[1]] = scal(fields(m))
                except Exception as e: rec["fpc"]=str(e)
        out.setdefault(go, rec) if go not in out else out.__setitem__(go+"#"+str(obj.path_id), rec)
json.dump(out, open(sys.argv[2], "w"), indent=1)
print(list(out))
