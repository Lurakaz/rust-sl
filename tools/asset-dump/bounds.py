"""RoomIdentifier.WorldspaceBounds of every room prefab, relative to its unrotated root.

Usage: python bounds.py <SCPSL_Data>
"""
import json, sys
from pathlib import Path
from dump import Dump, OUTPUT


def vec(v):
    return (v.x, v.y, v.z)


def rotate(q, v):
    x, y, z, w = q
    ux, uy, uz = y*v[2]-z*v[1], z*v[0]-x*v[2], x*v[1]-y*v[0]
    cx, cy, cz = y*uz-z*uy, z*ux-x*uz, x*uy-y*ux
    return (v[0]+2*(w*ux+cx), v[1]+2*(w*uy+cy), v[2]+2*(w*uz+cz))


def main():
    dump = Dump(Path(sys.argv[1]).resolve())
    shared = dump.files["sharedassets2.assets"]
    rooms = json.loads((OUTPUT / "layout.json").read_text(encoding="utf8"))["rooms"]
    result = {}
    for key in rooms:
        head = shared.objects[int(key)].parse_monobehaviour_head()
        root = head.m_GameObject.read().m_Component[0].component.read()
        lo, hi = [0.]*3, [0.]*3

        def visit(t, chain):
            go = t.m_GameObject.read()
            if not go.m_IsActive:
                return
            comps = [c.component for c in go.m_Component]
            filters = [c for c in comps if c.type.name == "MeshFilter"]
            if filters and any(c.type.name == "MeshRenderer" for c in comps):
                mesh = filters[0].read().m_Mesh
                if mesh.path_id:
                    box = mesh.read().m_LocalAABB
                    c, e = vec(box.m_Center), vec(box.m_Extent)
                    for i in range(8):
                        p = tuple(c[a] + (e[a] if i >> a & 1 else -e[a]) for a in range(3))
                        for pos, rot, scale in reversed(chain):
                            p = rotate(rot, tuple(a*b for a, b in zip(p, scale)))
                            p = tuple(a+b for a, b in zip(p, pos))
                        for a in range(3):
                            lo[a], hi[a] = min(lo[a], p[a]), max(hi[a], p[a])
            for c in t.m_Children:
                child = c.read()
                q = child.m_LocalRotation
                visit(child, chain + [(vec(child.m_LocalPosition), (q.x, q.y, q.z, q.w), vec(child.m_LocalScale))])

        visit(root, [])
        result[key] = [[round(v, 3) for v in lo], [round(v, 3) for v in hi]]
    (OUTPUT / "room_bounds.json").write_text(json.dumps(result, separators=(",", ":")) + "\n", encoding="utf8", newline="\n")


if __name__ == "__main__":
    main()
