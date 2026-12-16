//! 遗忘部落的海岸礼物、布匹村落、封闭航线与提前终局。

use crate::map::{Cell, Layout, RES};
use crate::state::{Act, Board};
use plugin_sdk::PluginRng;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

// 坐标使用存档里的 TileInfo 编号；边从右上顺时针排列，节点 0、3 分别是上、下顶点。
const SMALL_CHITS: &[(u16, usize)] = &[
    (2, 0),
    (5, 0),
    (7, 0),
    (64, 2),
    (62, 3),
    (59, 2),
    (26, 1),
    (47, 1),
];
const LARGE_CHITS: &[(u16, usize)] = &[
    (1, 5),
    (2, 5),
    (4, 0),
    (5, 5),
    (7, 5),
    (65, 2),
    (64, 2),
    (62, 3),
    (61, 2),
    (59, 3),
];
const SMALL_CARDS: &[(u16, usize)] = &[(1, 1), (8, 4), (58, 1), (65, 4)];
const LARGE_CARDS: &[(u16, usize)] = &[(97, 1), (71, 3), (75, 4), (81, 4), (87, 0), (91, 1)];
const SMALL_VILLAGES: &[(u16, u8, u8)] = &[(22, 11, 8), (31, 10, 9), (34, 4, 5), (43, 6, 3)];
const LARGE_VILLAGES: &[(u16, u8, u8)] = &[
    (21, 2, 5),
    (23, 10, 8),
    (42, 6, 12),
    (44, 9, 10),
    (30, 4, 9),
    (35, 4, 5),
];

#[derive(Clone, Copy, Serialize, Deserialize)]
enum Reward {
    Point,
    Development(u8),
    Port(u8),
}

#[derive(Clone, Copy, Serialize, Deserialize)]
struct Gift {
    edge: usize,
    reward: Reward,
}

#[derive(Clone, Serialize, Deserialize)]
struct PortPlacement {
    kind: u8,
    resume_stage: String,
    resume_actor: usize,
    optional: bool,
}

#[derive(Clone, Serialize, Deserialize)]
struct Village {
    node: usize,
    number: u8,
    stock: u8,
    // 开通航线后即使村落耗尽布匹，双方关系与封闭航路仍有效。
    traders: u8,
}

impl Village {
    fn trades_with(&self, player: usize) -> bool {
        self.traders & (1 << player) != 0
    }
}

/// 保存两种部落剧本的专属状态。海岸暗牌在开局时就从总牌堆取出。
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Tribes {
    gifts: Vec<Gift>,
    stored_ports: Vec<[u8; 6]>,
    placement: Option<PortPlacement>,
    villages: Vec<Village>,
    cloth: Vec<u16>,
    reserve: u8,
}

fn source_cell(layout: &Layout, source: u16) -> &Cell {
    layout
        .cells
        .iter()
        .find(|cell| cell.source == source)
        .expect("部落标记所引用的格子须存在于对应人数的地图")
}

fn port_name(kind: u8) -> String {
    match RES.get(usize::from(kind)) {
        Some(resource) => format!("{resource}港（2∶1）"),
        None => "通用港（3∶1）".into(),
    }
}

impl Board {
    /// 根据原存档的边、顶点及人数放置海岸礼物或布匹村落。
    pub fn tribes_init(&mut self, rng: &mut impl PluginRng) {
        let mut tribes = Tribes::default();
        let layout = self.map();
        let large = self.players.len() >= 5;
        match self.scenario {
            5 => {
                let (chits, cards) = if large {
                    (LARGE_CHITS, LARGE_CARDS)
                } else {
                    (SMALL_CHITS, SMALL_CARDS)
                };
                tribes
                    .gifts
                    .extend(chits.iter().map(|&(source, side)| Gift {
                        edge: source_cell(layout, source).edges[side],
                        reward: Reward::Point,
                    }));
                for &(source, side) in cards {
                    let kind = self.deck.pop().expect("开局发展牌堆足以摆放部落礼物");
                    tribes.gifts.push(Gift {
                        edge: source_cell(layout, source).edges[side],
                        reward: Reward::Development(kind),
                    });
                }

                // 板框上的港口是未领取的礼物。在搬到玩家海岸前不提供兑换。
                let mut ports: Vec<_> = self
                    .ports
                    .iter_mut()
                    .enumerate()
                    .filter_map(|(edge, port)| port.take().map(|kind| (edge, kind)))
                    .collect();
                if !large {
                    // 三、四人图无论是否随机地形都会洗港口，五、六人的固定图保留指定种类。
                    let mut kinds: Vec<_> = ports.iter().map(|&(_, kind)| kind).collect();
                    rng.shuffle(&mut kinds);
                    for ((_, kind), shuffled) in ports.iter_mut().zip(kinds) {
                        *kind = shuffled;
                    }
                }
                tribes
                    .gifts
                    .extend(ports.into_iter().map(|(edge, kind)| Gift {
                        edge,
                        reward: Reward::Port(kind),
                    }));
                tribes.stored_ports.resize(self.players.len(), [0; 6]);
            }
            6 => {
                let islands = if large {
                    LARGE_VILLAGES
                } else {
                    SMALL_VILLAGES
                };
                for &(source, top, bottom) in islands {
                    let cell = source_cell(layout, source);
                    for (node, number) in [(cell.nodes[0], top), (cell.nodes[3], bottom)] {
                        tribes.villages.push(Village {
                            node,
                            number,
                            stock: 5,
                            traders: 0,
                        });
                    }
                }
                tribes.cloth.resize(self.players.len(), 0);
                tribes.reserve = 10;
            }
            _ => {}
        }
        self.scenario_state.tribes = tribes;
    }

    /// 记录造船或移船后的首次抵达；同一份礼物和同一玩家的首次通商只结算一次。
    pub fn tribes_ship(&mut self, player: usize, edge: usize, _rng: &mut impl PluginRng) {
        match self.scenario {
            5 => {
                let gifts = &mut self.scenario_state.tribes.gifts;
                let Some(index) = gifts.iter().position(|gift| gift.edge == edge) else {
                    return;
                };
                let reward = gifts.remove(index).reward;
                let text = match reward {
                    Reward::Point => {
                        self.players[player].bonus += 1;
                        "取得了部落的 1 胜利点礼物".into()
                    }
                    Reward::Development(kind) => {
                        self.players[player].fresh[usize::from(kind)] += 1;
                        "取得了部落暗置的发展牌".into()
                    }
                    Reward::Port(kind) => {
                        self.scenario_state.tribes.stored_ports[player][usize::from(kind)] += 1;
                        if self.can_relocate_port(player) {
                            self.choose_port_site(player, kind, false);
                            format!("获赠{}，须选择己方海岸安置", port_name(kind))
                        } else {
                            format!("获赠{}，暂存至有合适海岸时安置", port_name(kind))
                        }
                    }
                };
                self.summary = format!("{}{}。", self.seats[player].display_name, text);
            }
            6 => {
                let ends = self.map().edges[edge].ends;
                let tribes = &mut self.scenario_state.tribes;
                for village in &mut tribes.villages {
                    if ends.contains(&village.node) && !village.trades_with(player) {
                        village.traders |= 1 << player;
                        if village.stock != 0 {
                            village.stock -= 1;
                            tribes.cloth[player] += 1;
                        }
                    }
                }
            }
            _ => {}
        }
    }

    /// 先用村落库存，再从公共库存补足同次掷骰应发给其他通商席位的布匹。
    pub fn tribes_roll(&mut self, total: u8) {
        if self.scenario != 6 {
            return;
        }
        let tribes = &mut self.scenario_state.tribes;
        let seats = self.players.len();
        for village in &mut tribes.villages {
            if village.number != total || village.stock == 0 {
                continue;
            }
            // 如果实体布匹全部用尽，从掷骰者开始按顺时针兑现剩余实物。
            for offset in 0..seats {
                let player = (self.turn + offset) % seats;
                if !village.trades_with(player) {
                    continue;
                }
                if village.stock > 0 {
                    village.stock -= 1;
                } else if tribes.reserve > 0 {
                    tribes.reserve -= 1;
                } else {
                    break;
                }
                tribes.cloth[player] += 1;
            }
        }
    }

    fn eligible_gift_coast(&self, player: usize, edge: usize) -> bool {
        let map = self.map();
        let Some(coast) = map.edges.get(edge) else {
            return false;
        };
        if !coast
            .ends
            .iter()
            .any(|&node| self.buildings[node].is_some_and(|b| b.owner == player))
            || !self.port_open(edge)
        {
            return false;
        }
        // 未领走的港口仍占据实体海格与两个顶点。
        self.scenario_state.tribes.gifts.iter().all(|gift| {
            if !matches!(gift.reward, Reward::Port(_)) {
                return true;
            }
            let other = &map.edges[gift.edge];
            !coast.ends.iter().any(|node| other.ends.contains(node))
                && !coast.tiles.iter().any(|tile| {
                    matches!(self.tiles[*tile].kind, crate::map::SEA | crate::map::FRAME)
                        && other.tiles.contains(tile)
                })
        })
    }

    fn can_relocate_port(&self, player: usize) -> bool {
        (0..self.ports.len()).any(|edge| self.eligible_gift_coast(player, edge))
    }

    fn choose_port_site(&mut self, player: usize, kind: u8, optional: bool) {
        let resume_stage = std::mem::replace(&mut self.stage, "gift_port".into());
        let resume_actor = std::mem::replace(&mut self.actor, player);
        self.scenario_state.tribes.placement = Some(PortPlacement {
            kind,
            resume_stage,
            resume_actor,
            optional,
        });
    }

    /// 枚举当前行动者可安置的港口及海岸，强制安置期间只提供海岸选择。
    pub fn tribes_actions(&self, out: &mut Vec<Act>) {
        if self.scenario != 5 {
            return;
        }
        let tribes = &self.scenario_state.tribes;
        if self.stage == "gift_port" {
            if let Some(placement) = &tribes.placement {
                out.extend(
                    (0..self.ports.len())
                        .filter(|&edge| self.eligible_gift_coast(self.actor, edge))
                        .map(|edge| Act::single("gift_port", edge)),
                );
                if placement.optional {
                    out.push(Act::plain("cancel_gift_port"));
                }
            }
        } else if self.stage == "build"
            && !self.special_build
            && tribes.stored_ports[self.actor]
                .iter()
                .any(|&count| count > 0)
            && self.can_relocate_port(self.actor)
        {
            for (kind, &count) in tribes.stored_ports[self.actor].iter().enumerate() {
                if count > 0 {
                    out.push(Act::single("use_gift_port", kind));
                }
            }
        }
    }

    /// 安置后立即向通用港口兑换规则开放新港，并返回被打断的布置、建造或筑路阶段。
    pub fn tribes_apply(&mut self, action: Act) -> bool {
        if self.scenario != 5 {
            return false;
        }
        let player = self.actor;
        let Act(kind, value, 0) = action else {
            return false;
        };
        if kind == "use_gift_port" {
            if self.stage != "build"
                || self.special_build
                || value >= 6
                || self.scenario_state.tribes.stored_ports[player][value] == 0
                || !self.can_relocate_port(player)
            {
                return false;
            }
            self.choose_port_site(player, value as u8, true);
            return true;
        }
        if self.stage != "gift_port" {
            return false;
        }
        let Some(placement) = &self.scenario_state.tribes.placement else {
            return false;
        };
        match kind {
            "gift_port" if self.eligible_gift_coast(player, value) => {
                let port = placement.kind;
                self.scenario_state.tribes.stored_ports[player][usize::from(port)] -= 1;
                self.ports[value] = Some(port);
                self.summary = format!(
                    "{}安置了{}。",
                    self.seats[player].display_name,
                    port_name(port)
                );
            }
            "cancel_gift_port" if placement.optional && value == 0 => {}
            _ => return false,
        }
        let placement = self.scenario_state.tribes.placement.take().unwrap();
        self.actor = placement.resume_actor;
        self.stage = placement.resume_stage;
        true
    }

    /// 返回公开棋盘标记与布匹、储备港口数量。暗置发展牌仅显示其公开牌背类别。
    pub fn tribes_public(&self) -> Value {
        let tribes = &self.scenario_state.tribes;
        match self.scenario {
            5 => {
                let marks: Vec<_> = tribes
                    .gifts
                    .iter()
                    .map(|gift| {
                        let (kind, label) = match gift.reward {
                            Reward::Point => ("gift_point", "胜利点礼物".into()),
                            Reward::Development(_) => ("gift_dev", "暗置发展牌".into()),
                            Reward::Port(kind) => ("gift_port", port_name(kind)),
                        };
                        json!({"at":"edge","id":gift.edge,"kind":kind,"label":label})
                    })
                    .collect();
                json!({"marks":marks,"stored_ports":tribes.stored_ports})
            }
            6 => {
                let marks: Vec<_> = tribes
                    .villages
                    .iter()
                    .map(|village| {
                        let traders: Vec<_> = (0..self.players.len())
                            .filter(|&p| village.trades_with(p))
                            .collect();
                        json!({
                            "at":"node","id":village.node,"kind":"village",
                            "label":format!("{} 点村 · {} 布", village.number, village.stock),
                            "number":village.number,"stock":village.stock,"traders":traders,
                        })
                    })
                    .collect();
                // 原存档以金矿、沙漠两种插画区分部落小岛，两者沿用同一布匹规则。
                let sand: &[u16] = if self.players.len() >= 5 {
                    &[21, 23, 42, 44]
                } else {
                    &[31, 34]
                };
                let sand_isles: Vec<_> = self
                    .map()
                    .cells
                    .iter()
                    .enumerate()
                    .filter_map(|(id, tile)| sand.contains(&tile.source).then_some(id))
                    .collect();
                json!({"marks":marks,"cloth":tribes.cloth,"reserve":tribes.reserve,"sand_isles":sand_isles})
            }
            _ => json!({}),
        }
    }

    /// 已建立贸易关系的村落是该席位船路的固定端点。
    pub fn village_end(&self, player: usize, node: usize) -> bool {
        self.scenario == 6
            && self
                .scenario_state
                .tribes
                .villages
                .iter()
                .any(|v| v.node == node && v.trades_with(player))
    }

    /// 返回玩家公开持有的整匹布；每两匹计一胜利点。
    pub fn cloth(&self, player: usize) -> u16 {
        self.scenario_state
            .tribes
            .cloth
            .get(player)
            .copied()
            .unwrap_or(0)
    }

    /// 海盗抢夺一匹现有布匹，交易关系不随布匹转移。
    pub fn transfer_cloth(&mut self, from: usize, to: usize) {
        if self.scenario == 6 && self.cloth(from) > 0 && to < self.players.len() && from != to {
            self.scenario_state.tribes.cloth[from] -= 1;
            self.scenario_state.tribes.cloth[to] += 1;
        }
    }

    /// 首次接通村落之后即取得移动海盗资格，与布匹库存无关。
    pub fn cloth_trader(&self, player: usize) -> bool {
        self.scenario == 6
            && self
                .scenario_state
                .tribes
                .villages
                .iter()
                .any(|v| v.trades_with(player))
    }

    /// 按存档手册在仅剩三座供货村落时比较全体真实总分，再比较布匹，保留仍同分的胜者。
    pub fn cloth_winners(&self) -> Option<Vec<usize>> {
        let villages = &self.scenario_state.tribes.villages;
        if self.scenario != 6
            || villages.is_empty()
            || villages.iter().filter(|v| v.stock > 0).count() > 3
        {
            return None;
        }
        let scores: Vec<_> = (0..self.players.len())
            .map(|p| (self.points(p), self.cloth(p)))
            .collect();
        let best = scores.iter().max()?;
        Some(
            scores
                .iter()
                .enumerate()
                .filter_map(|(p, score)| (score == best).then_some(p))
                .collect(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::state::{Building, Route};
    use crate::tests::started;

    #[test]
    fn both_source_layouts_reserve_the_face_down_cards_and_use_real_coasts() {
        for (seats, points, cards, ports, total_deck) in [
            (3, 8, 4, 6, 25),
            (4, 8, 4, 6, 25),
            (5, 10, 6, 8, 34),
            (6, 10, 6, 8, 34),
        ] {
            let (mut board, mut rng) = started(5, seats, 81);
            let mut edge_ids: Vec<_> = board
                .scenario_state
                .tribes
                .gifts
                .iter()
                .map(|g| g.edge)
                .collect();
            let markers = board.tribes_public()["marks"].as_array().unwrap().clone();
            assert_eq!(edge_ids.len(), points + cards + ports);
            edge_ids.sort_unstable();
            edge_ids.dedup();
            assert_eq!(edge_ids.len(), markers.len());
            assert!(edge_ids.iter().all(|&e| {
                let tile_types: Vec<_> = board.map().edges[e]
                    .tiles
                    .iter()
                    .map(|&t| board.tiles[t].kind)
                    .collect();
                tile_types.iter().any(|&k| k <= crate::map::DESERT)
                    && tile_types.contains(&crate::map::FRAME)
            }));
            assert_eq!(board.deck.len() + cards, total_deck);
            assert!(board.ports.iter().all(Option::is_none));
            assert_eq!(
                markers.iter().filter(|m| m["kind"] == "gift_dev").count(),
                cards
            );
            assert_eq!(
                markers.iter().filter(|m| m["kind"] == "gift_port").count(),
                ports
            );
            let gifts = board.scenario_state.tribes.gifts.clone();
            for g in &mut board.scenario_state.tribes.gifts {
                if matches!(g.reward, Reward::Development(_)) {
                    g.reward = Reward::Development(4);
                }
            }
            assert_eq!(
                board.tribes_public()["marks"],
                json!(markers),
                "改变暗牌不改变公开投影"
            );
            board.scenario_state.tribes.gifts = gifts.clone();
            for gift in gifts {
                if let Reward::Development(kind) = gift.reward {
                    let before = board.players[0].fresh[usize::from(kind)];
                    board.tribes_ship(0, gift.edge, &mut rng);
                    board.tribes_ship(0, gift.edge, &mut rng);
                    assert_eq!(board.players[0].fresh[usize::from(kind)], before + 1);
                    assert_eq!(board.players[0].dev[usize::from(kind)], 0);
                } else if matches!(gift.reward, Reward::Point) {
                    board.tribes_ship(0, gift.edge, &mut rng);
                    board.tribes_ship(1, gift.edge, &mut rng);
                }
            }
            assert_eq!(usize::from(board.players[0].bonus), points);
            assert_eq!(board.players[1].bonus, 0);
        }
    }

    #[test]
    fn gift_port_interrupts_the_correct_actor_and_restores_the_underlying_stage() {
        let (mut board, mut rng) = started(5, 4, 11);
        let gift = board
            .scenario_state
            .tribes
            .gifts
            .iter()
            .find(|g| matches!(g.reward, Reward::Port(_)))
            .copied()
            .unwrap();
        let Reward::Port(port) = gift.reward else {
            unreachable!()
        };
        // 玩家在主岛海岸有城市，可立即安置；存档保存时延续待选择的过渡阶段。
        let land_edge = (0..board.ports.len())
            .find(|&e| {
                board.port_open(e)
                    && board.map().edges[e]
                        .tiles
                        .iter()
                        .any(|&t| board.tiles[t].number != 0)
            })
            .unwrap();
        let node = board.map().edges[land_edge].ends[0];
        board.buildings[node] = Some(Building {
            owner: 2,
            city: true,
        });
        board.stage = "free_route".into();
        board.actor = 1;
        board.tribes_ship(2, gift.edge, &mut rng);
        assert_eq!(board.actor, 2);
        assert_eq!(board.stage, "gift_port");
        let mut options = vec![];
        board.tribes_actions(&mut options);
        assert!(options.contains(&Act::single("gift_port", land_edge)));
        assert!(options.iter().all(|a| a.0 == "gift_port"));
        assert!(!board.tribes_apply(Act::plain("cancel_gift_port")));
        let data = serde_json::to_vec(&board).unwrap();
        let mut board: Board = serde_json::from_slice(&data).unwrap();
        assert!(board.tribes_apply(Act::single("gift_port", land_edge)));
        assert_eq!(board.ports[land_edge], Some(port));
        assert_eq!(
            board.scenario_state.tribes.stored_ports[2][usize::from(port)],
            0
        );
        assert_eq!((board.actor, board.stage.as_str()), (1, "free_route"));
        for &adj in board.map().nodes[node].edges {
            assert!(
                !board.eligible_gift_coast(2, adj),
                "已安置港口不能与另一港重叠"
            );
        }
    }

    #[test]
    fn stored_port_is_inactive_until_a_later_friendly_settlement_is_available() {
        let (mut board, mut rng) = started(5, 5, 73);
        let gift = board
            .scenario_state
            .tribes
            .gifts
            .iter()
            .find(|g| matches!(g.reward, Reward::Port(_)))
            .copied()
            .unwrap();
        let Reward::Port(port) = gift.reward else {
            unreachable!()
        };
        board.actor = 0;
        board.stage = "build".into();
        board.tribes_ship(0, gift.edge, &mut rng);
        assert_eq!(board.stage, "build");
        let mut options = vec![];
        board.tribes_actions(&mut options);
        assert!(options.is_empty());
        assert!(board.ports.iter().all(Option::is_none));
        let coast = (0..board.ports.len())
            .find(|&e| {
                board.port_open(e)
                    && board.map().edges[e]
                        .tiles
                        .iter()
                        .any(|&t| board.tiles[t].number != 0)
            })
            .unwrap();
        let vertex = board.map().edges[coast].ends[0];
        board.buildings[vertex] = Some(Building {
            owner: 1,
            city: false,
        });
        board.tribes_actions(&mut options);
        assert!(options.is_empty(), "不能放在别家海岸");
        board.buildings[vertex] = Some(Building {
            owner: 0,
            city: false,
        });
        board.tribes_actions(&mut options);
        let choose = Act::single("use_gift_port", usize::from(port));
        assert_eq!(options, [choose]);
        assert!(board.tribes_apply(choose));
        assert!(board.tribes_apply(Act::plain("cancel_gift_port")));
        assert!(board.tribes_apply(choose));
        assert!(board.tribes_apply(Act::single("gift_port", coast)));
        assert_eq!(board.ports[coast], Some(port));
    }

    #[test]
    fn cloth_uses_village_stock_then_reserve_and_empty_village_stays_closed() {
        for (seats, count) in [(3, 8), (4, 8), (5, 12), (6, 12)] {
            let (mut board, mut rng) = started(6, seats, 106);
            assert_eq!(board.scenario_state.tribes.villages.len(), count);
            assert_eq!(board.scenario_state.tribes.reserve, 10);
            let Village { node, number, .. } = board.scenario_state.tribes.villages[0];
            let edges = board.map().nodes[node].edges;
            for (p, &e) in edges.iter().take(3).enumerate() {
                board.routes[e] = Some(Route {
                    owner: p,
                    ship: true,
                    warship: false,
                });
                board.tribes_ship(p, e, &mut rng);
                board.tribes_ship(p, e, &mut rng);
                assert_eq!(board.cloth(p), 1);
                assert!(board.cloth_trader(p));
                assert!(board.village_end(p, node));
            }
            board.tribes_roll(number);
            assert_eq!(board.scenario_state.tribes.villages[0].stock, 0);
            assert_eq!(board.scenario_state.tribes.reserve, 9);
            assert_eq!((board.cloth(0), board.cloth(1), board.cloth(2)), (2, 2, 2));
            board.tribes_roll(number);
            assert_eq!(board.scenario_state.tribes.reserve, 9);
            assert!(board.village_end(1, node));
            board.transfer_cloth(1, 0);
            board.transfer_cloth(1, 0);
            board.transfer_cloth(1, 0);
            assert_eq!((board.cloth(0), board.cloth(1)), (4, 0));
            assert!(board.cloth_trader(1), "船路资格不因布匹被抢走而改变");
            assert_eq!(board.scenario_points(0), 2);
        }
    }

    #[test]
    fn depletion_compares_total_victory_points_then_exact_cloth_and_can_share_victory() {
        for seats in [4, 6] {
            let (mut board, _) = started(6, seats, 25);
            let villages = &mut board.scenario_state.tribes.villages;
            for v in villages.iter_mut().skip(4) {
                v.stock = 0;
            }
            assert!(board.cloth_winners().is_none());
            board.scenario_state.tribes.villages[3].stock = 0;
            board.players[0].dev[4] = 1;
            board.players[1].fresh[4] = 1;
            board.players[2].bonus = 2;
            assert_eq!(board.cloth_winners(), Some(vec![2]));
            board.scenario_state.tribes.cloth[0] = 2;
            board.scenario_state.tribes.cloth[1] = 3;
            assert_eq!(board.cloth_winners(), Some(vec![1]));
            board.scenario_state.tribes.cloth[0] = 3;
            assert_eq!(board.cloth_winners(), Some(vec![0, 1]));
        }
    }
}
