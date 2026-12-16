//! 六角棋盘的固定几何、地图编号和地形约定，与局内持有状态分开保存。

#[cfg(test)]
pub const WOOD: u8 = 0;
#[cfg(test)]
pub const WOOL: u8 = 2;
/// 金田产出可自选的资源。
pub const GOLD: u8 = 5;
/// 沙漠可通路但不生产资源。
pub const DESERT: u8 = 6;
/// 可航行的海格。
pub const SEA: u8 = 7;
/// 地图外框，只有朝向地图内侧的水道可航行。
pub const FRAME: u8 = 8;
/// 海盗舰队沿骷髅海格巡航。
pub const SKULL: u8 = 9;
#[cfg(test)]
pub const CLOTH_ISLE: u8 = 10;
/// 资源数组的固定顺序，亦用于交易与费用显示。
pub const RES: [&str; 5] = ["木材", "砖块", "羊毛", "小麦", "矿石"];
/// 与存档控制器编号一致的剧本中文名。
pub const TITLES: [&str; 10] = [
    "基础版",
    "驶向新海岸",
    "四岛群",
    "迷雾群岛",
    "穿越沙漠",
    "被遗忘的部落",
    "卡坦的布匹",
    "海盗群岛",
    "卡坦奇观",
    "新世界",
];

/// 保留存档地块编号、朝向和相邻的六个交点与边。
pub struct Cell {
    pub source: u16,
    pub x: i16,
    pub y: i16,
    pub nodes: [usize; 6],
    pub edges: [usize; 6],
    pub kind: u8,
    pub number: u8,
    pub second: u8,
    pub group: u8,
    pub random: bool,
    pub fog: bool,
    pub harbor: Option<(usize, u8)>,
}
/// 共享交点的邻接表，沿地块顺时针遍历首次遇见时编号。
pub struct Site {
    #[cfg(test)]
    pub x: i16,
    #[cfg(test)]
    pub y: i16,
    pub tiles: &'static [usize],
    pub edges: &'static [usize],
}
/// 记录边的两个端点及一至两块相邻地形。
pub struct Edge {
    pub ends: [usize; 2],
    pub tiles: &'static [usize],
}
/// 同一剧本与人数共用的静态地图，开局副本负责洗牌和占用信息。
pub struct Layout {
    pub cells: &'static [Cell],
    pub nodes: &'static [Site],
    pub edges: &'static [Edge],
    pub robber: Option<usize>,
    pub pirate: Option<usize>,
}
impl Layout {
    /// 返回同一条边上与给定交点相对的端点。
    pub fn other(&self, e: usize, v: usize) -> usize {
        let [a, b] = self.edges[e].ends;
        if a == v { b } else { a }
    }
}
include!(concat!(env!("OUT_DIR"), "/atlas.rs"));
