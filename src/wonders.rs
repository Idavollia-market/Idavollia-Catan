//! 卡坦奇观。保存认领人与建造进度，按两张存档地图的交点标记裁决开局与奇观资格。

use crate::map::Layout;
use crate::state::{Act, Board};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Clone, Copy)]
struct WonderCard {
    name: &'static str,
    requirement: &'static str,
    cost: [u16; 5],
}

// 资源顺序与银行一致：木材、砖块、羊毛、小麦、矿石。每一阶的价格相同。
const CARDS: [WonderCard; 5] = [
    WonderCard {
        name: "纪念碑",
        requirement: "在港口有城市，且有至少五段连续的商路",
        cost: [0, 0, 0, 3, 2],
    },
    WonderCard {
        name: "剧院",
        requirement: "至少有两座城市",
        cost: [1, 1, 3, 0, 0],
    },
    WonderCard {
        name: "大教堂",
        requirement: "至少有一座城市和六个胜利点",
        cost: [0, 1, 0, 1, 3],
    },
    WonderCard {
        name: "大桥",
        requirement: "在标有大桥的海峡交点拥有村庄或城市",
        cost: [3, 0, 1, 1, 0],
    },
    WonderCard {
        name: "长城",
        requirement: "在标有长城的荒野交点拥有村庄或城市",
        cost: [1, 3, 0, 1, 0],
    },
];

#[derive(Default, Clone, Serialize, Deserialize)]
struct Construction {
    kind: usize,
    owner: Option<usize>,
    stage: u8,
}

/// 奇观牌实例、主岛编号和原存档标注的特殊交点。五六人局的大桥与剧院各有两张。
#[derive(Default, Clone, Serialize, Deserialize)]
pub struct Wonders {
    cards: Vec<Construction>,
    main_island: u16,
    bridge: Vec<usize>,
    wall: Vec<usize>,
    blocked: Vec<usize>,
}

struct Markers {
    bridge: &'static [(u16, usize)],
    wall: &'static [(u16, usize)],
    blocked: &'static [(u16, usize)],
}

// (存档地块编号, 顶点)：正北为零，顺时针编号。
const SMALL: Markers = Markers {
    bridge: &[(61, 5), (51, 2)],
    wall: &[(24, 0), (24, 1), (24, 2), (24, 3), (34, 2)],
    blocked: &[(51, 1), (51, 3), (61, 0), (61, 4)],
};
const LARGE: Markers = Markers {
    bridge: &[(3, 2), (13, 5), (52, 2), (62, 5)],
    wall: &[(16, 4), (16, 3), (26, 4), (26, 3), (37, 4)],
    blocked: &[
        (3, 3),
        (3, 1),
        (13, 0),
        (13, 4),
        (52, 1),
        (52, 3),
        (62, 0),
        (62, 4),
    ],
};

fn intersections(map: &Layout, sites: &[(u16, usize)]) -> Vec<usize> {
    sites
        .iter()
        .map(|&(source, corner)| {
            map.cells
                .iter()
                .find(|tile| tile.source == source)
                .expect("奇观标记缺少对应地块")
                .nodes[corner]
        })
        .collect()
}

impl Board {
    /// 部署奇观牌与预留交点，并移除本剧本不用的海盗船。
    pub fn wonders_init(&mut self) {
        if self.scenario != 8 {
            return;
        }
        let large = self.players.len() >= 5;
        let markers = if large { &LARGE } else { &SMALL };
        let kinds: &[usize] = if large {
            &[0, 1, 2, 3, 4, 3, 1]
        } else {
            &[0, 1, 2, 3, 4]
        };
        let map = self.map();
        let home = map
            .cells
            .iter()
            .position(|c| c.group == 1 && c.kind < 5)
            .expect("奇观地图缺少主岛");
        self.scenario_state.wonders = Wonders {
            cards: kinds
                .iter()
                .map(|&kind| Construction {
                    kind,
                    ..Default::default()
                })
                .collect(),
            main_island: self.tiles[home].region,
            bridge: intersections(map, markers.bridge),
            wall: intersections(map, markers.wall),
            blocked: intersections(map, markers.blocked),
        };
        self.pirate = None;
    }

    /// 限制初始村庄在主岛，且避开海峡、荒野和开局预留交点。
    pub fn wonders_site(&self, v: usize, setup: bool) -> bool {
        if !setup || self.scenario != 8 {
            return true;
        }
        let w = &self.scenario_state.wonders;
        self.map().nodes[v]
            .tiles
            .iter()
            .any(|&t| self.tiles[t].region == w.main_island)
            && !w.bridge.contains(&v)
            && !w.wall.contains(&v)
            && !w.blocked.contains(&v)
    }

    /// 该席位是否已把一艘备用船放在奇观牌上。
    pub fn wonder_claimed(&self, p: usize) -> bool {
        self.scenario_state
            .wonders
            .cards
            .iter()
            .any(|c| c.owner == Some(p))
    }

    fn meets_wonder_requirement(&self, p: usize, kind: usize) -> bool {
        let w = &self.scenario_state.wonders;
        let occupied = |v: usize| self.buildings[v].is_some_and(|b| b.owner == p);
        let cities = || {
            self.buildings
                .iter()
                .flatten()
                .filter(|b| b.owner == p && b.city)
                .count()
        };
        match kind {
            0 => {
                self.lengths[p] >= 5
                    && self.ports.iter().enumerate().any(|(e, port)| {
                        port.is_some()
                            && self.map().edges[e]
                                .ends
                                .iter()
                                .any(|&v| self.buildings[v].is_some_and(|b| b.owner == p && b.city))
                    })
            }
            1 => cities() >= 2,
            2 => cities() >= 1 && self.points(p) >= 6,
            3 => w.bridge.iter().copied().any(occupied),
            4 => w.wall.iter().copied().any(occupied),
            _ => false,
        }
    }

    /// 枚举当前建造席可认领的实物牌或可支付的一阶。
    pub fn wonders_actions(&self, out: &mut Vec<Act>) {
        if self.scenario != 8 || self.stage != "build" {
            return;
        }
        let p = self.actor;
        let cards = &self.scenario_state.wonders.cards;
        if let Some((slot, card)) = cards.iter().enumerate().find(|(_, c)| c.owner == Some(p)) {
            if card.stage < 4 && self.can_pay(p, CARDS[card.kind].cost) {
                out.push(Act::single("wonder_stage", slot));
            }
            return;
        }
        if self
            .routes
            .iter()
            .flatten()
            .filter(|r| r.owner == p && r.ship)
            .count()
            >= 15
        {
            return;
        }
        for (slot, card) in cards.iter().enumerate() {
            if card.owner.is_none() && self.meets_wonder_requirement(p, card.kind) {
                out.push(Act::single("wonder_claim", slot));
            }
        }
    }

    /// 认领后保留一艘备用船；前置条件只在认领时检查，此后每次支付一阶造价。
    pub fn wonders_apply(&mut self, a: Act) -> bool {
        let Act(action, slot, _) = a;
        if self.scenario != 8 || !matches!(action, "wonder_claim" | "wonder_stage") {
            return false;
        }
        let mut legal = Vec::new();
        self.wonders_actions(&mut legal);
        if !legal.contains(&a) {
            return false;
        }
        let p = self.actor;
        let kind = self.scenario_state.wonders.cards[slot].kind;
        if action == "wonder_claim" {
            self.scenario_state.wonders.cards[slot].owner = Some(p);
            self.summary = format!("{}认领了{}。", self.seats[p].display_name, CARDS[kind].name);
        } else {
            self.pay(p, CARDS[kind].cost);
            let card = &mut self.scenario_state.wonders.cards[slot];
            card.stage += 1;
            self.summary = format!(
                "{}完成了{}的第 {} 阶。",
                self.seats[p].display_name, CARDS[kind].name, card.stage
            );
        }
        true
    }

    /// 用于动作标签显示该牌的中文名称。
    pub fn wonder_name(&self, slot: usize) -> &'static str {
        self.scenario_state
            .wonders
            .cards
            .get(slot)
            .map_or("奇观", |card| CARDS[card.kind].name)
    }

    /// 本席已认领奇观的下一阶造价，供确定性策略选择兑换与奖励。
    pub fn wonder_cost(&self, p: usize) -> Option<[u16; 5]> {
        self.scenario_state
            .wonders
            .cards
            .iter()
            .find(|card| card.owner == Some(p) && card.stage < 4)
            .map(|card| CARDS[card.kind].cost)
    }

    /// 第四阶立即达成目标；另一条胜利路径要求十分且奇观阶数严格领先全桌。
    pub fn wonder_win(&self, p: usize) -> bool {
        if self.scenario != 8 {
            return false;
        }
        let cards = &self.scenario_state.wonders.cards;
        let Some(card) = cards.iter().find(|c| c.owner == Some(p)) else {
            return false;
        };
        card.stage >= 4
            || (card.stage > 0
                && self.points(p) >= u16::from(self.target)
                && cards
                    .iter()
                    .all(|other| other.owner == Some(p) || other.stage < card.stage))
    }

    /// 投影各奇观公开条件、每阶造价、占用情况与棋盘标记，开局结束后隐藏黄色禁建标记。
    pub fn wonders_public(&self) -> Value {
        let w = &self.scenario_state.wonders;
        let mut marks = Vec::new();
        for (label, sites) in [("大桥", &w.bridge), ("长城", &w.wall)] {
            for &v in sites {
                marks.push(json!({"at":"node","id":v,"label":label}));
            }
        }
        if self.stage.starts_with("setup_") {
            for &v in &w.blocked {
                marks.push(json!({"at":"node","id":v,"label":"开局禁建"}));
            }
        }
        let cards: Vec<_> = w.cards.iter().enumerate().map(|(i, card)| {
            let spec = CARDS[card.kind];
            json!({"id":i,"name":spec.name,"requirement":spec.requirement,"cost":spec.cost,"owner":card.owner,"stage":card.stage})
        }).collect();
        let mut public = json!({"summary":"每席只能认领一座奇观。完成四阶，或达十分且阶数严格领先，即可在自己的回合获胜。"});
        public["marks"] = Value::Array(marks);
        public["wonders"] = Value::Array(cards);
        public
    }
}

#[cfg(test)]
#[path = "wonders_tests.rs"]
mod tests;
