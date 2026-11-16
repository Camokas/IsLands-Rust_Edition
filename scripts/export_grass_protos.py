"""Exports the GPU grass prototypes (sprites and weights) to data/grass_protos.json.

Reads the Unity project only at export time; the port itself never touches it.
  python scripts/export_grass_protos.py --project "<Unity>/Assets/Project"

Sources:
  Code/Gameplay/Entities/Structures/StructuresDatabase.asset  (prototypes, sprite references, weights)
  **/*.meta of the sprite sheets                                 (sprite fileID -> name)
  export/textures.json                                           (sprite name -> rect in the exported PNG)
"""
import argparse
import json
import os
import re

REPO = os.path.abspath(os.path.join(os.path.dirname(__file__), ".."))


def read_lines(path):
    with open(path, encoding="utf-8") as f:
        return [l.rstrip("\r\n") for l in f]


def sprite_sheets(project):
    """guid -> {"path": asset path, "names": {internalID: name}} for every sprite sheet meta."""
    sheets = {}
    for root, _, files in os.walk(os.path.join(project, "Art")):
        for name in files:
            if not name.endswith(".meta"):
                continue
            meta = os.path.join(root, name)
            lines = read_lines(meta)
            guid = None
            for l in lines:
                m = re.match(r"^guid: ([0-9a-f]{32})$", l)
                if m:
                    guid = m.group(1)
                    break
            if guid is None or not any(l.strip() == "spriteMode: 2" for l in lines):
                continue
            names, cur = {}, {}
            for l in lines:
                if re.match(r"^\s*- serializedVersion:", l):
                    cur = {}
                m = re.match(r"^\s*name: (.+)$", l)
                if m and "name" not in cur:
                    cur["name"] = m.group(1)
                m = re.match(r"^\s*internalID: (-?\d+)$", l)
                if m and "name" in cur:
                    names[int(m.group(1))] = cur["name"]
            rel = os.path.relpath(meta[:-5], project).replace("\\", "/")
            sheets[guid] = {"path": "Assets/Project/" + rel, "names": names}
    return sheets


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--project", required=True, help="Unity Assets/Project folder")
    ap.add_argument("--export", default=os.path.join(REPO, "export"))
    ap.add_argument("--out", default=os.path.join(REPO, "data", "grass_protos.json"))
    a = ap.parse_args()

    textures = json.load(open(os.path.join(a.export, "textures.json"), encoding="utf-8"))
    rect_of = {}
    for t in textures:
        for s in t.get("sprites", []):
            rect_of[(t["path"], s["name"])] = (t, s)
    sheets = sprite_sheets(a.project)

    db = read_lines(os.path.join(a.project, "Code", "Gameplay", "Entities", "Structures", "StructuresDatabase.asset"))
    protos, cur, in_sprites, pending = [], None, False, None
    for l in db:
        m = re.match(r"^  - id: (.*)$", l)
        if m:
            pid = m.group(1)
            if len(pid) >= 2 and pid[0] == "'" and pid[-1] == "'":
                pid = pid[1:-1]  # YAML-quoted id, e.g. 'Resourse_GPU_Stick '
            cur = {"id": pid, "render_via_gpu": False, "sprites": []}
            protos.append(cur)
            in_sprites = False
            continue
        if cur is None:
            continue
        if re.match(r"^    renderViaGPU: 1$", l):
            cur["render_via_gpu"] = True
        elif re.match(r"^    sprites:", l):
            in_sprites = True
        elif in_sprites:
            m = re.match(r"^    - sprite: \{fileID: (-?\d+), guid: ([0-9a-f]{32})", l)
            if m:
                pending = (int(m.group(1)), m.group(2))
            m = re.match(r"^      weight: ([0-9.eE+-]+)$", l)
            if m and pending:
                cur["sprites"].append({"file_id": pending[0], "guid": pending[1], "weight": float(m.group(1))})
                pending = None
            elif re.match(r"^    [^\s-]", l):
                in_sprites = False

    out = []
    for p in protos:
        if not p["render_via_gpu"] or not p["sprites"]:
            continue
        entry = {"id": p["id"], "sprites": []}
        for s in p["sprites"]:
            sheet = sheets[s["guid"]]
            name = sheet["names"][s["file_id"]]
            tex, rect = rect_of[(sheet["path"], name)]
            entry["sprites"].append({"png": tex["png"], "png_w": tex["w"], "png_h": tex["h"], "name": name,
                                     "x": rect["x"], "y": rect["y"], "w": rect["w"], "h": rect["h"], "weight": s["weight"]})
        out.append(entry)

    with open(a.out, "w", encoding="utf-8") as f:
        json.dump({"protos": out}, f, indent=1)
    print(f"wrote {len(out)} grass prototypes to {a.out}")


if __name__ == "__main__":
    main()
