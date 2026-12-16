//! 海盗群岛。按存档地图部署航线及舰队，裁决劫掠、军舰改装与海盗堡垒攻防。

use crate::map::{Cell, DESERT, FRAME, Layout, SEA, SKULL};
use crate::state::{Act, Board, Building, Route};
use plugin_sdk::PluginRng;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::collections::VecDeque;

// 交点以地块中心正北为零、顺时针编号；边从同号顶点连至下一顶点。
type Location = (u16, usize);

// 存档为每种颜色单独摆放七枚军舰。改装用军舰替换原船，航线长度保持不变。
const WARSHIPS_PER_SEAT: usize = 7;

struct Station {
    origin: Location,
    ship: Location,
    landing: Location,
    fort: Location,
}

const SMALL: [Station; 4] = [
    Station {
        origin: (6, 3),
        ship: (6, 3),
        landing: (3, 1),
        fort: (2, 0),
    },
    Station {
        origin: (34, 0),
        ship: (34, 5),
        landing: (31, 0),
        fort: (10, 3),
    },
    Station {
        origin: (34, 3),
        ship: (34, 3),
        landing: (31, 3),
        fort: (50, 0),
    },
    Station {
        origin: (63, 0),
        ship: (63, 5),
        landing: (60, 2),
        fort: (59, 3),
    },
];

const LARGE: [Station; 6] = [
    Station {
        origin: (6, 5),
        ship: (5, 0),
        landing: (3, 1),
        fort: (1, 5),
    },
    Station {
        origin: (15, 5),
        ship: (14, 0),
        landing: (3, 3),
        fort: (1, 3),
    },
    Station {
        origin: (34, 0),
        ship: (34, 5),
        landing: (20, 2),
        fort: (18, 2),
    },
    Station {
        origin: (34, 3),
        ship: (34, 3),
        landing: (41, 1),
        fort: (39, 1),
    },
    Station {
        origin: (63, 0),
        ship: (63, 5),
        landing: (60, 0),
        fort: (58, 0),
    },
    Station {
        origin: (63, 4),
        ship: (62, 2),
        landing: (60, 2),
        fort: (58, 4),
    },
];

#[derive(Clone, Serialize, Deserialize)]
struct Voyage {
    landing: usize,
    fort: usize,
    shields: u8,
    // 三四人地图部分航段有几条等长航路。保留全部，以免限定合法的绕侧选择。
    paths: Vec<Vec<usize>>,
    sailed: Vec<usize>,
}

impl Voyage {
    fn arrived(&self) -> bool {
        self.paths.iter().any(|path| path == &self.sailed)
    }

    fn continuations(&self) -> impl Iterator<Item = &[usize]> {
        self.paths
            .iter()
            .filter_map(|path| path.strip_prefix(self.sailed.as_slice()))
    }
}

#[derive(Clone, Serialize, Deserialize)]
struct Raid {
    owner: usize,
    warships: usize,
    lost: u16,
    reward: bool,
}

/// 航线、堡垒剩余护盾、舰队顺时针轨迹及最近一次公开战报。
#[derive(Default, Clone, Serialize, Deserialize)]
pub struct Fortress {
    main_island: u16,
    ring: Vec<usize>,
    safe: Option<usize>,
    voyages: Vec<Voyage>,
    raids: Vec<Raid>,
    strength: u8,
    last_battle: Option<String>,
}

fn tile_index(map: &Layout, source: u16) -> usize {
    map.cells
        .iter()
        .position(|t| t.source == source)
        .expect("海盗图缺少编号地块")
}

fn source_cell(map: &Layout, source: u16) -> &Cell {
    &map.cells[tile_index(map, source)]
}

fn sailing_edge(map: &Layout, e: usize) -> bool {
    let tiles = map.edges[e].tiles;
    tiles.len() == 2
        && tiles
            .iter()
            .any(|&t| matches!(map.cells[t].kind, SEA | FRAME | SKULL))
        && tiles.iter().any(|&t| map.cells[t].kind != FRAME)
}

fn shortest_legs(map: &Layout, start: usize, end: usize) -> Vec<Vec<usize>> {
    let mut distance = vec![usize::MAX; map.nodes.len()];
    distance[end] = 0;
    let mut queue = VecDeque::from([end]);
    while let Some(here) = queue.pop_front() {
        if here == start {
            break;
        }
        for &edge in map.nodes[here].edges {
            let other = map.other(edge, here);
            if distance[other] == usize::MAX && sailing_edge(map, edge) {
                distance[other] = distance[here] + 1;
                queue.push_back(other);
            }
        }
    }
    assert_ne!(distance[start], usize::MAX, "海盗图航程不通");
    let mut legs = Vec::new();
    fn follow(
        map: &Layout,
        distance: &[usize],
        here: usize,
        path: &mut Vec<usize>,
        out: &mut Vec<Vec<usize>>,
    ) {
        if distance[here] == 0 {
            out.push(path.clone());
            return;
        }
        for &edge in map.nodes[here].edges {
            let next = map.other(edge, here);
            if distance[next] == distance[here] - 1 && sailing_edge(map, edge) {
                path.push(edge);
                follow(map, distance, next, path, out);
                path.pop();
            }
        }
    }
    follow(map, &distance, start, &mut Vec::new(), &mut legs);
    legs
}

fn voyage(map: &Layout, station: &Station) -> (usize, Voyage) {
    let node = |(s, corner): Location| source_cell(map, s).nodes[corner];
    let origin = node(station.origin);
    let ship = source_cell(map, station.ship.0).edges[station.ship.1];
    let landing = node(station.landing);
    let fort = node(station.fort);
    let tip = map.other(ship, origin);
    let first = shortest_legs(map, tip, landing);
    let second = shortest_legs(map, landing, fort);
    let mut paths = Vec::new();
    for leg in first {
        for finish in &second {
            let mut path = vec![ship];
            path.extend(&leg);
            path.extend(finish);
            paths.push(path);
        }
    }
    (
        origin,
        Voyage {
            landing,
            fort,
            shields: 3,
            paths,
            sailed: vec![ship],
        },
    )
}

impl Board {
    /// 布置东岛固定村船、私色中继点与三层堡垒。三人撤白，五人撤第六色。
    pub fn fortress_init(&mut self) {
        if self.scenario != 7 {
            return;
        }
        let map = self.map();
        let n = self.players.len();
        let large = n >= 5;
        let stations: &[Station] = if large { &LARGE } else { &SMALL };
        let positions: &[usize] = match n {
            3 => &[0, 2, 3],
            4 => &[0, 1, 2, 3],
            5 => &[0, 1, 2, 3, 4],
            6 => &[0, 1, 2, 3, 4, 5],
            _ => unreachable!("海盗群岛需要三至六席"),
        };
        let mut voyages = Vec::new();
        for (p, &slot) in positions.iter().enumerate() {
            let (origin, line) = voyage(map, &stations[slot]);
            self.buildings[origin] = Some(Building {
                owner: p,
                city: false,
            });
            self.routes[line.sailed[0]] = Some(Route {
                owner: p,
                ship: true,
                warship: false,
            });
            self.lengths[p] = 1;
            voyages.push(line);
        }
        // 两张地图中段的骷髅海不相同，不能按相邻骷髅格盲走。
        let circuit = [
            4,
            5,
            14,
            23,
            33,
            44,
            54,
            62,
            61,
            52,
            42,
            if large { 31 } else { 32 },
            21,
            12,
        ];
        self.scenario_state.fortress = Fortress {
            main_island: self.tiles[tile_index(map, 6)].region,
            ring: circuit.into_iter().map(|s| tile_index(map, s)).collect(),
            safe: large.then(|| tile_index(map, 31)),
            voyages,
            ..Default::default()
        };
        self.robber = None;
        self.pirate = Some(tile_index(map, if large { 61 } else { 62 }));
        self.award_road = None;
        self.award_army = None;
    }

    /// 固定村庄出发，只能沿经过自色中继点的最短路线继续造船。
    pub fn fortress_edge(&self, p: usize, e: usize, ship: bool) -> bool {
        if self.scenario != 7 {
            return true;
        }
        let map = self.map();
        let side = &map.edges[e];
        if ship {
            let Some(line) = self.scenario_state.fortress.voyages.get(p) else {
                return false;
            };
            // 航线只能向最前一艘船延长。枚举大图时，多数候选边与它根本不相邻。
            return line.shields != 0
                && line.sailed.last().is_some_and(|&front| {
                    side.ends.iter().any(|v| map.edges[front].ends.contains(v))
                })
                && line
                    .continuations()
                    .any(|tail| tail.first() == Some(&e) && self.passage_open(p, tail));
        }
        if !side.tiles.iter().any(|&t| map.cells[t].kind <= DESERT) {
            return false;
        }
        // 只有海岸的道路会占用船位，内陆道路无需检查六位玩家的剩余航程。
        if !sailing_edge(map, e) {
            return true;
        }
        self.preserves_voyages(None, |tail| tail.contains(&e))
    }

    fn passage_open(&self, p: usize, tail: &[usize]) -> bool {
        let map = self.map();
        tail.iter().all(|&e| {
            self.routes[e].is_none()
                && map.edges[e]
                    .ends
                    .iter()
                    .all(|&v| self.buildings[v].is_none_or(|b| b.owner == p))
        })
    }

    fn preserves_voyages(
        &self,
        friendly_site: Option<usize>,
        occupied: impl Fn(&[usize]) -> bool,
    ) -> bool {
        self.scenario_state
            .fortress
            .voyages
            .iter()
            .enumerate()
            .all(|(owner, line)| {
                line.shields == 0
                    || friendly_site == Some(owner)
                    || !line.continuations().any(&occupied)
                    || line
                        .continuations()
                        .any(|tail| !occupied(tail) && self.passage_open(owner, tail))
            })
    }

    /// 东岛可正常建村，西岛仅在自色船队抵达预留交点后开放。
    pub fn fortress_site(&self, p: usize, v: usize, setup: bool) -> bool {
        if self.scenario != 7 {
            return true;
        }
        let f = &self.scenario_state.fortress;
        let map = self.map();
        let tiles = map.nodes[v].tiles;
        if tiles.iter().any(|&t| self.tiles[t].region == f.main_island) {
            if tiles.iter().all(|&t| self.tiles[t].kind <= DESERT) {
                return true;
            }
            return self.preserves_voyages(Some(p), |tail| {
                tail.iter().any(|&e| map.edges[e].ends.contains(&v))
            });
        }
        !setup
            && f.voyages.get(p).is_some_and(|line| {
                v == line.landing && line.sailed.iter().any(|&e| map.edges[e].ends.contains(&v))
            })
    }

    /// 记录从起点向堡垒延伸的顺序，改装与战败退船分别从两端处理。
    pub fn fortress_ship(&mut self, p: usize, e: usize) {
        if self.scenario == 7 {
            self.scenario_state.fortress.voyages[p].sailed.push(e);
        }
    }

    /// 实际在航线上的军舰数决定劫掠防守与进攻堡垒的实力。
    pub fn warship_strength(&self, p: usize) -> usize {
        self.scenario_state
            .fortress
            .voyages
            .get(p)
            .map_or(0, |line| {
                line.sailed
                    .iter()
                    .filter(|&&e| self.routes[e].is_some_and(|r| r.warship))
                    .count()
            })
    }

    fn next_warship_site(&self, p: usize) -> Option<usize> {
        if self.scenario != 7 || self.warship_strength(p) >= WARSHIPS_PER_SEAT {
            return None;
        }
        self.scenario_state
            .fortress
            .voyages
            .get(p)?
            .sailed
            .iter()
            .copied()
            .find(|&edge| self.routes[edge].is_some_and(|ship| !ship.warship))
    }

    /// 仅当有备用军舰棋子且航线上有普通船时允许打出骑士。
    pub fn can_upgrade_warship(&self, p: usize) -> bool {
        self.next_warship_site(p).is_some()
    }

    /// 用本席一枚备用军舰替换最靠近母港的普通船。
    pub fn upgrade_warship(&mut self, p: usize) -> bool {
        let Some(edge) = self.next_warship_site(p) else {
            return false;
        };
        self.routes[edge]
            .as_mut()
            .expect("改装位置必须有普通船")
            .warship = true;
        true
    }

    fn raid_discard(&mut self, p: usize, count: u16, rng: &mut impl PluginRng) -> u16 {
        let mut remaining = self.total_hand(p);
        let count = count.min(remaining);
        for _ in 0..count {
            let mut index = rng.gen_range_usize(0..remaining as usize);
            for kind in 0..self.bank.len() {
                let held = self.players[p].hand[kind] as usize;
                if index < held {
                    self.players[p].hand[kind] -= 1;
                    self.bank[kind] += 1;
                    break;
                }
                index -= held;
            }
            remaining -= 1;
        }
        count
    }

    /// 每次掷双骰，先让海盗舰队按较小骰巡航，再对靠岸席位分别结算一次。
    pub fn fortress_roll(&mut self, dice: [u8; 2], rng: &mut impl PluginRng) {
        if self.scenario != 7 {
            return;
        }
        let Some(old) = self.pirate else { return };
        let strength = dice[0].min(dice[1]);
        let fleet = &mut self.scenario_state.fortress;
        let pos = fleet
            .ring
            .iter()
            .position(|&tile| tile == old)
            .expect("舰队不在巡航路线上");
        let tile = fleet.ring[(pos + usize::from(strength)) % fleet.ring.len()];
        self.pirate = Some(tile);
        fleet.raids.clear();
        fleet.strength = strength;
        if fleet.safe == Some(tile) {
            return;
        }
        for p in 0..self.players.len() {
            let attacked = self.map().cells[tile]
                .nodes
                .iter()
                .any(|&v| self.buildings[v].is_some_and(|b| b.owner == p));
            if !attacked {
                continue;
            }
            let warships = self.warship_strength(p);
            let reward = warships > strength as usize;
            let mut lost = 0;
            if reward {
                self.pending_gold[p] += 1;
            } else if warships < strength as usize {
                let cities = self
                    .buildings
                    .iter()
                    .flatten()
                    .filter(|b| b.owner == p && b.city)
                    .count();
                lost = self.raid_discard(p, 1 + cities as u16, rng);
            }
            self.scenario_state.fortress.raids.push(Raid {
                owner: p,
                warships,
                lost,
                reward,
            });
        }
    }

    /// 堡垒失去最后一面护盾后永久成为己方普通村庄。
    pub fn fortress_captured(&self, p: usize) -> bool {
        self.scenario_state
            .fortress
            .voyages
            .get(p)
            .is_some_and(|line| line.shields == 0)
    }

    fn can_assault(&self) -> bool {
        self.scenario == 7
            && self.stage == "build"
            && self.actor == self.turn
            && !self.special_build
            && self
                .scenario_state
                .fortress
                .voyages
                .get(self.actor)
                .is_some_and(|line| line.shields > 0 && line.arrived())
    }

    /// 只有自己的正常行动回合可以主动攻堡。
    pub fn fortress_actions(&self, out: &mut Vec<Act>) {
        if self.can_assault() {
            out.push(Act::plain("fortress_assault"));
        }
    }

    /// 以一枚骰子攻堡，胜移除一层护盾，平局或战败退船，并立即结束回合。
    pub fn fortress_apply(&mut self, a: Act, rng: &mut impl PluginRng) -> bool {
        if a != Act::plain("fortress_assault") || !self.can_assault() {
            return false;
        }
        let p = self.actor;
        let power = self.warship_strength(p);
        let die = rng.gen_range_usize(1..7);
        let line = &mut self.scenario_state.fortress.voyages[p];
        let result = if power > die {
            line.shields -= 1;
            if line.shields == 0 {
                self.buildings[line.fort] = Some(Building {
                    owner: p,
                    city: false,
                });
                "解放堡垒并建立村庄".to_owned()
            } else {
                format!("击退海盗，堡垒还剩 {} 层护盾", line.shields)
            }
        } else {
            let losses = if power == die { 1 } else { 2 };
            for _ in 0..losses {
                let edge = line.sailed.pop().expect("完整航线至少有两艘船");
                self.routes[edge] = None;
            }
            format!("失去最前方的 {} 艘船", losses)
        };
        let report = format!(
            "{}以 {} 艘军舰攻堡，海盗掷出 {}，{}。",
            self.seats[p].display_name, power, die, result
        );
        self.scenario_state.fortress.last_battle = Some(report.clone());
        if self
            .scenario_state
            .fortress
            .voyages
            .iter()
            .all(|line| line.shields == 0)
        {
            self.pirate = None;
            self.scenario_state.fortress.raids.clear();
            self.scenario_state.fortress.strength = 0;
        }
        self.refresh_lengths();
        self.check_end();
        if self.outcome.is_none() {
            self.end_turn();
            if self.outcome.is_none() {
                self.summary = report;
            }
        }
        true
    }

    /// 公布中继点、护盾、海盗安全区与战报。只公布损失张数，不记录被劫资源的种类。
    pub fn fortress_public(&self) -> Value {
        let f = &self.scenario_state.fortress;
        let mut marks = Vec::new();
        let mut fleets = Vec::new();
        for (p, line) in f.voyages.iter().enumerate() {
            if self.buildings[line.landing].is_none() {
                marks.push(json!({"at":"node","id":line.landing,"owner":p,"label":"登岸点"}));
            }
            if line.shields > 0 {
                marks.push(json!({"at":"node","id":line.fort,"owner":p,"label": format!("堡垒 {}",line.shields)}));
            }
            fleets.push(
                json!({"owner":p,"landing":line.landing,"fort":line.fort,"shields":line.shields,
                "ships":line.sailed.len(),"warships":self.warship_strength(p)}),
            );
        }
        if let Some(safe) = f.safe {
            marks.push(json!({"at":"tile","id":safe,"label":"海盗停战区"}));
        }
        let mut public = json!({"patrol":f.ring,"raids":f.raids,"strength":f.strength,"last_battle":f.last_battle,
            "summary":"沿自色登岸点驶向堡垒。骑士可将普通船改装成军舰，每席最多七艘。三次攻堡得胜后解放村庄，十分获胜。"});
        public["marks"] = Value::Array(marks);
        public["fleets"] = Value::Array(fleets);
        public
    }
}

#[cfg(test)]
#[path = "fortress_tests.rs"]
mod tests;
