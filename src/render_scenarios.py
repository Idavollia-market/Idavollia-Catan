"""在插件目录运行 python src/render_scenarios.py，以公开布局和原存档地块生成十张选图牌。"""
import json
from math import sqrt
from pathlib import Path

from PIL import Image, ImageDraw, ImageFont, ImageOps

ROOT = Path(__file__).resolve().parents[1]
WIDTH, HEIGHT = 384, 544
MAP_BOX = (9, 112, WIDTH - 9, 408)
CORNERS = ((0, -2), (1, -1), (1, 1), (0, 2), (-1, 1), (-1, -1))
CARDS = [
    ("基础版", "10 分", "发展城市与商路"),
    ("驶向新海岸", "14 分", "在外岛建立村庄"),
    ("四岛群", "13 分", "连接不同的岛屿"),
    ("迷雾群岛", "12 分", "探索雾中地块"),
    ("穿越沙漠", "14 分", "越过沙漠或渡海"),
    ("被遗忘的部落", "13 分", "驶向赠礼海岸"),
    ("卡坦的布匹", "14 分", "或触发布匹结算"),
    ("海盗群岛", "10 分", "并解放本色堡垒"),
    ("卡坦奇观", "建成四阶", "或达 10 分且奇观领先"),
    ("新世界", "12 分", "随机海图示意"),
]
# 新世界只取公共轮廓。示意岛群使用固定绘图坐标，独立于任何一局的地图与随机流。
SAMPLE_ISLANDS = {
    (-5, -9), (-3, -9), (-6, -6), (-4, -6), (-5, -3),
    (3, -3), (5, -3), (2, 0), (4, 0), (3, 3),
    (-6, 6), (-4, 6), (-2, 6), (-5, 9), (-3, 9),
}


def font(size, serif=False):
    choices = (
        ("C:/Windows/Fonts/NotoSerifSC-VF.ttf", "/usr/share/fonts/opentype/noto/NotoSerifCJK-Bold.ttc", "C:/Windows/Fonts/simsun.ttc")
        if serif else
        ("C:/Windows/Fonts/msyhbd.ttc", "/usr/share/fonts/opentype/noto/NotoSansCJK-Bold.ttc", "C:/Windows/Fonts/simhei.ttf")
    )
    path = next((Path(p) for p in choices if Path(p).is_file()), None)
    if not path:
        raise RuntimeError("生成选图牌需要思源宋体或 Noto Serif CJK，以及微软雅黑或 Noto Sans CJK。")
    face = ImageFont.truetype(str(path), size)
    if path.name == "NotoSerifSC-VF.ttf":
        face.set_variation_by_axes([700])
    return face


def compass(pen, x, y, r, ink):
    pen.ellipse((x-r, y-r, x+r, y+r), outline=ink, width=1)
    for dx, dy in ((0, -1), (1, 0), (0, 1), (-1, 0)):
        bx, by = x+dx*r, y+dy*r
        px, py = -dy*r*.24, dx*r*.24
        pen.polygon([(bx, by), (x+px, y+py), (x, y)], fill=ink)
        pen.line([(bx, by), (x-px, y-py), (x, y)], fill=ink, width=1)


def terrain_kind(row, scenario):
    _, x, y, kind = row[:4]
    if scenario == 9:
        return 12 if (x, y) in SAMPLE_ISLANDS else 7
    return 11 if row[7] else kind


def chart(card, scenario, layout, textures):
    # 地图在双倍分辨率上描边，最后缩回卡面，缩略时海岸和窄水道仍可区分。
    left, top, right, bottom = MAP_BOX
    w, h = (right-left)*2, (bottom-top)*2
    panel = Image.new("RGB", (w, h), "#174d5a")
    base = textures[7].crop((29, 43, 173, 189))
    sea = ImageOps.fit(base, (w,h), method=Image.Resampling.BICUBIC)
    panel = Image.blend(panel, sea, .15)
    pen = ImageDraw.Draw(panel)
    for x in range(20, w, 32):
        pen.line((x, 0, x, 6), fill="#76908a")
        pen.line((x, h-7, x, h), fill="#76908a")
    for y in range(29, h, 32):
        pen.line((0, y, 6, y), fill="#76908a")
        pen.line((w-7, y, w, y), fill="#76908a")

    # 外框只决定海域边界，不把它当陆地。迷雾一律使用同一暗面，数字牌完全不参与绘图。
    tiles = [t for t in layout["tiles"] if t[3] != 8]
    xs, ys = [t[1]*sqrt(3) for t in tiles], [t[2] for t in tiles]
    scale = min((w-55)/(max(xs)-min(xs)+2*sqrt(3)), (h-47)/(max(ys)-min(ys)+4))
    cx, cy = (min(xs)+max(xs))/2, (min(ys)+max(ys))/2
    cells = {}
    for row in tiles:
        source, x, y = row[:3]
        u = w/2 + (x*sqrt(3)-cx)*scale
        v = h/2 + (y-cy)*scale
        vertices = [(round(u+dx*sqrt(3)*scale), round(v+dy*scale)) for dx,dy in CORNERS]
        cells[source] = vertices
        kind = terrain_kind(row, scenario)
        x0, x1 = min(a for a,_ in vertices), max(a for a,_ in vertices)
        y0, y1 = min(b for _,b in vertices), max(b for _,b in vertices)
        size = x1-x0+1, y1-y0+1
        mask = Image.new("L", size, 0)
        ImageDraw.Draw(mask).polygon([(a-x0,b-y0) for a,b in vertices], fill=255)
        if kind == 11:
            surface = Image.new("RGB", size, "#a9c4c1")
            fog = ImageDraw.Draw(surface)
            for i in range(-size[1], size[0], 12):
                fog.line((i,size[1],i+size[1],0), fill="#c5d7cc", width=3)
        elif kind == 12:
            surface = ImageOps.colorize(textures[6].resize(size).convert("L"), "#917b55", "#f0ddaa")
        else:
            asset = {9: 8, 10: 6}.get(kind, kind)
            surface = textures[asset].resize(size, Image.Resampling.LANCZOS)
            if kind == 7:
                surface = Image.blend(surface, Image.new("RGB", size, "#1c5060"), .65)
        panel.paste(surface, (x0,y0), mask)
        border = "#5f9090" if kind == 7 else "#d7c58f"
        pen.line(vertices + vertices[:1], fill=border, width=2)
        if kind == 10:
            # 两折布匹只标识布匹岛，不标相邻村落的点数。
            for off in (-4, 4):
                pen.rounded_rectangle((u-11,v+off-4,u+11,v+off+4), radius=3,
                                      fill="#f1e8c6", outline="#325750", width=2)

    if scenario == 5:
        # 四人存档公开标出的胜利点礼物；暗置礼物的发展牌内容从不读取。
        for source, side in [(2,0),(5,0),(7,0),(64,2),(62,3),(59,2),(26,1),(47,1)]:
            a,b = cells[source][side],cells[source][(side+1)%6]
            x,y = (a[0]+b[0])/2,(a[1]+b[1])/2
            pen.ellipse((x-5,y-5,x+5,y+5), fill="#ffd35e", outline="#573b22", width=2)
    if scenario == 7:
        for source, vertex in [(2,0),(10,3),(50,0),(59,3)]:
            x,y = cells[source][vertex]
            pen.polygon([(x-9,y+8),(x-9,y-7),(x-4,y-7),(x-4,y-2),(x,y-2),
                         (x,y-7),(x+4,y-7),(x+4,y-2),(x+8,y-2),(x+8,y+8)],
                        fill="#c74d38", outline="#ffe3a2", width=2)
    if scenario == 9:
        # 指北针和虚线表示尚待生成的海图，不提供任何实际局海岸、数字或港口信息。
        compass(pen, w//2-17, h//2-42, 24, "#e6d4a1")
    card.paste(panel.resize((right-left,bottom-top),Image.Resampling.LANCZOS),(left,top))


def render(scenario, layout, textures):
    name, target, detail = CARDS[scenario]
    paper, ink, bronze = "#f1e5c9", "#172e30", "#926d3e"
    card = Image.new("RGB", (WIDTH, HEIGHT), paper)
    pen = ImageDraw.Draw(card)
    pen.rectangle((2,2,WIDTH-3,HEIGHT-3), outline=ink, width=4)
    pen.rectangle((8,8,WIDTH-9,HEIGHT-9), outline=bronze, width=1)
    pen.line((23,30,46,30), fill=bronze, width=3)
    series = "卡坦岛  /  2–6 人" if scenario==0 else f"航海家  /  剧本 {scenario}"
    pen.text((55,30),series,font=font(15),fill=bronze,anchor="lm")
    pen.text((24,72),name,font=font(43,serif=True),fill=ink,anchor="lm")
    compass(pen, WIDTH-40, 35, 15, bronze)
    chart(card, scenario, layout, textures)
    pen.line((9,MAP_BOX[1],WIDTH-10,MAP_BOX[1]),fill=bronze,width=2)
    pen.line((9,MAP_BOX[3],WIDTH-10,MAP_BOX[3]),fill=bronze,width=2)
    pen.text((26,444),target,font=font(32),fill=ink,anchor="lm")
    pen.text((26,489),detail,font=font(22),fill="#4e5c52",anchor="lm")
    pen.line((26,518,WIDTH-27,518),fill="#c1a471")
    return card


def main():
    atlas = json.loads((ROOT / "src/layouts.json").read_text(encoding="utf-8"))
    layouts = {m["scenario"]:m for m in atlas if m["seats"] == 4}
    textures = [Image.open(ROOT / f"ui_bundle/tiles/{i}.webp").convert("RGB") for i in range(9)]
    for scenario in range(len(CARDS)):
        card = render(scenario, layouts[scenario], textures)
        card.save(ROOT / f"assets/scenario{scenario}.webp", quality=82, method=6)


if __name__ == "__main__":
    main()
