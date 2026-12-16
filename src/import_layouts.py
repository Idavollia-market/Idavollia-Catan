"""从 TTS 控制面板提取基础与航海家静态地图。参数为原 Workshop JSON 的路径。"""
import json
import re
import sys
from pathlib import Path


def numeric(line, key):
    match = re.search(rf"\b{key}\s*=\s*(\d+)", line)
    return int(match[1]) if match else 0


def marker(body, name):
    result = None
    position = None
    for line in body.splitlines():
        if line.lstrip().startswith("--"):
            continue
        assignment = re.search(r"(?:vPos\s*=\s*\{\s*x\s*=\s*|vPosition\s*=\s*\{\s*x\s*=\s*)TileInfo\[(\d+)\]", line)
        if assignment:
            position = int(assignment[1])
        if name in line:
            result = position
    return result


def extract(function, text):
    scenario = int(function[14]) if function.startswith("loadSFScenario") else 0
    size = 6 if "5_6P" in function else 2 if "_2P" in function else 3 if "_3P" in function else 4
    tiles = []
    robber = None
    terrain = ["forest", "hills", "pasture", "fields", "mountain", "gold", "desert", "ocean", "border", "ocean_skull", "s6_gold"]
    harbors = ["lumber", "bricks", "wool", "grain", "ore", "generic"]
    sides = ["NE", "E", "SE", "SW", "W", "NW"]
    for line in text.split("local TileInfo = {", 1)[1].split("\n    }", 1)[0].splitlines():
        if not line.lstrip().startswith("["):
            continue
        match = re.search(r"\[(\d+)\]\s*=.*?x\s*=\s*(?:fXOff\s*\+\s*)?([-\d.]+).*?z\s*=\s*([-\d.]+).*?sHexType\s*=\s*'([^']+)'", line)
        if not match:
            raise ValueError((function, line))
        source, x, z, kind = match.groups()
        kind = {"corner": "border", "s6_desert": "s6_gold"}.get(kind, kind)
        side, harbor = -1, -1
        if "sHarborType" in line:
            facing = re.search(r"vHarborRot\s*=\s*m_HOrientation\['(\w+)'\]", line)
            port = re.search(r"sHarborType\s*=\s*'(\w+)'", line)
            side = sides.index(facing[1])
            harbor = harbors.index(port[1]) if port else int(re.search(r"HarborTypes\[(\d+)\]", line)[1]) - 1
            harbor = min(harbor, 5)
        if "bRobberPos = true" in line and robber is None:
            robber = int(source)
        tiles.append([int(source), round(float(x)/1.74), -3*round(float(z)/3.01), terrain.index(kind),
                      numeric(line, "iNumToken"), numeric(line, "iNumTokenSec"), numeric(line, "iGroup"),
                      int("bFlipped = true" in line), side, harbor, int("bRandHex = false" not in line)])
    after = text.split("Global.call('createMap'")[-1]
    if robber is None:
        robber = marker(after, "Global.call('placeRobber'") if size != 2 else 24
    pirate = marker(after, "Global.call('spawnPirate'")
    return dict(scenario=scenario, seats=size, robber=robber, pirate=pirate, tiles=tiles)


def main():
    save = json.loads(Path(sys.argv[1]).read_text("utf-8-sig"))
    control = next(o for o in save["ObjectStates"] if o["GUID"] == "21e852")
    layouts = []
    for page in [control, control["States"]["2"]]:
        script = page["LuaScript"].replace("\r", "")
        for match in re.finditer(r"^function (loadBaseGame\w*|loadSFScenario\w*)\([^\n]*\n(.*?)^end --", script, re.M | re.S):
            layouts.append(extract(match[1], match[2]))
    assert len(layouts) == 25
    out = Path(__file__).with_name("layouts.json")
    # 每格一行，便于对照原存档的地块编号。
    serialized = [json.dumps(m, separators=(",", ":")).replace("],[", "],\n[") for m in layouts]
    out.write_text("[\n" + ",\n".join(serialized) + "\n]\n", "utf8")


if __name__ == "__main__":
    main()
