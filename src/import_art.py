"""从用户的 TTS 存档及其引用的图片还原插件素材。参数为 Workshop JSON 路径。"""
import json
import re
import sys
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from io import BytesIO
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont, ImageOps


def main():
    save_path = Path(sys.argv[1])
    source = json.loads(save_path.read_text("utf-8-sig"))
    images = list((save_path.parents[1] / "Images").iterdir())
    target = Path(__file__).resolve().parents[1]
    assets = target / "assets"
    tiles = target / "ui_bundle" / "tiles"
    assets.mkdir(exist_ok=True)
    tiles.mkdir(parents=True, exist_ok=True)

    def original(url):
        key = url.rstrip("/").split("/")[-1].upper()
        cache = next((p for p in images if key in p.name.upper()), None)
        if cache:
            return Image.open(cache).convert("RGB")
        # 存档部分地形只有 Steam CDN 地址。构建时取回，成包后无需联网。
        url = re.sub(r"^https?://[^/]+/ugc/", "https://steamusercontent-a.akamaihd.net/ugc/", url)
        with urllib.request.urlopen(url, timeout=20) as connection:
            return Image.open(BytesIO(connection.read())).convert("RGB")

    def objects(value):
        if isinstance(value, dict):
            yield value
            for child in value.values():
                yield from objects(child)
        elif isinstance(value, list):
            for child in value:
                yield from objects(child)

    cards = {}
    for obj in objects(source["ObjectStates"]):
        if "CardID" in obj and obj.get("CustomDeck"):
            name = obj.get("Nickname")
            if name:
                cards.setdefault(name, obj)

    def card_face(obj):
        index = obj["CardID"] % 100
        deck = obj["CustomDeck"][str(obj["CardID"] // 100)]
        texture = original(deck["FaceURL"])
        cols, rows = deck["NumWidth"], deck["NumHeight"]
        x, y = index % cols, index // cols
        return texture.crop(tuple(round(n) for n in (texture.width*x/cols,texture.height*y/rows,texture.width*(x+1)/cols,texture.height*(y+1)/rows)))

    for i,name in enumerate(["Lumber","Bricks","Wool","Grain","Ore"]):
        card_face(cards[name]).save(assets / f"r{i}.webp", quality=88)
    # 取基础版三四人牌堆。存档中其他扩展也有 Knight 与 Road Building 的同名牌。
    base_deck = next(obj for obj in objects(source["ObjectStates"]) if obj.get("GUID") == "138ade")
    development = {obj["Description"].splitlines()[0]: obj for obj in base_deck["ContainedObjects"]}
    for i, name in enumerate(["Knight", "Road Building", "Year of Plenty", "Monopoly", "Chapel"]):
        face = card_face(development[name])
        face.thumbnail((408, 600))
        face.save(assets / f"d{i}.webp", quality=88)
    knight = development["Knight"]
    deck = knight["CustomDeck"][str(knight["CardID"] // 100)]
    back=original(deck["BackURL"])
    back.thumbnail((250,360))
    back.save(assets/"back.webp",quality=85)

    def terrain(item):
        i,name=item
        section=re.search(r"\['"+name+r"'\]\s*=\s*\{[^}]+",source["LuaScript"]).group()
        img=original(re.search(r"https?://[^']+",section).group())
        img=img.transpose(Image.Transpose.ROTATE_90)
        img.thumbnail((210,240))
        img.save(tiles/f"{i}.webp",quality=83)
    with ThreadPoolExecutor(max_workers=4) as pool:
        list(pool.map(terrain,enumerate(["forest","hills","pasture","fields","mountain","gold","desert","ocean","ocean_skull"])))

    costs=next(o for o in source["ObjectStates"] if o.get("Nickname")=="Building Costs")
    ref=original(costs["CustomImage"]["ImageURL"]);ref.thumbnail((820,820));ref.save(assets/"reference.webp",quality=90)

    box=next(o for o in source["ObjectStates"] if o.get("Nickname")=="Traders & Barbarians Expansion")
    art=original(box["CustomMesh"]["DiffuseURL"])
    w,h=art.size
    art=art.crop((int(w*.451),int(h*.55),int(w*.977),int(h*.937)))
    cover=ImageOps.fit(art,(1040,560),centering=(.5,.53)).convert("RGBA")
    overlay=Image.new("RGBA",cover.size)
    pen=ImageDraw.Draw(overlay)
    for x in range(cover.width):
        pen.line((x,0,x,cover.height),fill=(20,31,33,int(210*max(0,1-x/840)**1.15)))
    cover.alpha_composite(overlay)
    pen=ImageDraw.Draw(cover)
    font=next(p for p in ("C:/Windows/Fonts/simsun.ttc","/usr/share/fonts/opentype/noto/NotoSerifCJK-Regular.ttc") if Path(p).is_file())
    pen.text((62,191),"卡坦岛",font=ImageFont.truetype(font,104),fill="#fff4d3",stroke_width=1,stroke_fill="#70512d")
    pen.line((68,333,378,333),fill="#e8c27e",width=2)
    pen.text((67,353),"基础版  ·  航海家",font=ImageFont.truetype(font,30),fill="#fff2cf")
    cover.convert("RGB").save(assets/"cover.webp",quality=88)
    sea=Image.open(tiles/"7.webp")
    felt=ImageOps.fit(sea.crop((sea.width*.24,sea.height*.25,sea.width*.73,sea.height*.73)),(960,540))
    Image.blend(felt.convert("RGB"),Image.new("RGB",felt.size,"#102e35"),.82).save(assets/"table.webp",quality=75)


if __name__=="__main__":
    main()
