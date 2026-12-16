//! 房间权威状态、骰子回合与玩家私有库存。

use crate::map::{self, Layout};
use crate::scenarios::ScenarioState;
use plugin_sdk::abi::{FloorMode, Phase, PlayerSeatView, VictoryResult};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Debug)]
/// 保存单格的权威地形、生产点数、翻面状态和陆块归属。
pub struct Hex {
    pub kind: u8,
    pub number: u8,
    pub second: u8,
    pub hidden: bool,
    pub region: u16,
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Debug)]
/// 交点上的村庄或城市，占用同一处建造位置。
pub struct Building {
    pub owner: usize,
    pub city: bool,
}
#[derive(Clone, Copy, Serialize, Deserialize, PartialEq, Eq, Debug)]
/// 每条边最多一枚道路或船，军舰由同一席的普通船改装。
pub struct Route {
    pub owner: usize,
    pub ship: bool,
    pub warship: bool,
}
#[derive(Clone, Default, Serialize, Deserialize)]
/// 分开保存该席可以使用的发展牌与本回合新得牌。
pub struct Player {
    pub hand: [u16; 5],
    pub dev: [u8; 5],
    pub fresh: [u8; 5],
    pub knights: u8,
    pub bonus: u8,
    pub islands: Vec<u16>,
}
#[derive(Clone, Default, Serialize, Deserialize)]
/// 一笔待确认的资源报价，只有参与者能看到各类资源的数量。
pub struct Trade {
    pub give: [u16; 5],
    pub want: [u16; 5],
    pub recipient: usize,
}
#[derive(Clone, Serialize, Deserialize)]
/// 可确定性恢复的整局状态，交点与边的邻接关系从静态地图取得。
pub struct Board {
    pub room_id: String,
    pub seats: Vec<PlayerSeatView>,
    pub scenario: u8,
    pub target: u8,
    pub tiles: Vec<Hex>,
    pub buildings: Vec<Option<Building>>,
    pub routes: Vec<Option<Route>>,
    pub ports: Vec<Option<u8>>,
    pub robber: Option<usize>,
    pub pirate: Option<usize>,
    pub players: Vec<Player>,
    pub bank: [u16; 5],
    pub deck: Vec<u8>,
    pub first: usize,
    /// 迷雾群岛的点数袋或新世界的待放港口；沿用旧二进制存档的字段顺序。
    #[serde(alias = "port_stack")]
    pub map_tokens: Vec<u8>,
    pub resume: String,
    pub move_from: Option<usize>,
    pub turn: usize,
    pub actor: usize,
    pub round: u32,
    pub stage: String,
    pub setup_count: usize,
    pub anchor: Option<usize>,
    pub special_build: bool,
    pub rolled: bool,
    pub dice: [u8; 2],
    pub played: bool,
    pub built_ships: Vec<usize>,
    pub moved_ship: bool,
    pub free_routes: u8,
    pub award_road: Option<usize>,
    pub award_army: Option<usize>,
    pub lengths: Vec<u8>,
    pub pending_discard: Vec<u16>,
    pub pending_gold: Vec<u16>,
    pub trade: Trade,
    pub victim_tile: Option<usize>,
    pub victim_is_ship: bool,
    pub economy: crate::economy::Economy,
    pub scenario_state: ScenarioState,
    pub summary: String,
    pub outcome: Option<VictoryResult>,
}
/// 动作的内部表示；组合载荷在边界上统一编解码。
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Act(pub &'static str, pub usize, pub usize);
impl Act {
    /// 构建只需一个资源、席位或位置的动作。
    pub fn single(kind: &'static str, index: usize) -> Self {
        Self(kind, index, 0)
    }
    /// 构建无需另选目标的动作。
    pub fn plain(kind: &'static str) -> Self {
        Self(kind, 0, 0)
    }
}
impl Board {
    /// 按本局剧本与人数选用原存档地图。
    pub fn map(&self) -> &'static Layout {
        map::layout(self.scenario, self.players.len())
    }
    /// 向宿主公布当前阶段、轮次和唯一行动席。
    pub fn phase(&self) -> Phase {
        Phase {
            name: self.stage.clone(),
            round_num: self.round,
            floor_mode: FloorMode::Sequential,
            active_speaker_id: self
                .outcome
                .is_none()
                .then(|| self.seats[self.actor].actor_id.clone()),
        }
    }
    /// 在发展牌、劫掠等中断结束后恢复应有的行动者。
    pub fn home_stage(&mut self) {
        if !self.special_build {
            self.actor = self.turn;
        }
        self.stage = if self.rolled || self.special_build {
            "build"
        } else {
            "roll"
        }
        .into();
    }
    /// 从有限银行领取资源，返回实际领取张数。
    pub fn gain(&mut self, p: usize, r: usize, n: u16) -> u16 {
        let n = n.min(self.bank[r]);
        self.bank[r] -= n;
        self.players[p].hand[r] += n;
        n
    }
    /// 将已经验证可支付的建造费用归还银行。
    pub fn pay(&mut self, p: usize, cost: [u16; 5]) {
        for (r, n) in cost.into_iter().enumerate() {
            self.players[p].hand[r] -= n;
            self.bank[r] += n;
        }
    }
    /// 逐种核对持有量与成本，资源之间不能抵扣。
    pub fn can_pay(&self, p: usize, cost: [u16; 5]) -> bool {
        self.players[p]
            .hand
            .iter()
            .zip(cost)
            .all(|(held, n)| *held >= n)
    }
    /// 只合计桌上建筑、公开奖励、布匹与奖牌。
    pub fn public_points(&self, p: usize) -> u16 {
        self.buildings
            .iter()
            .flatten()
            .filter(|b| b.owner == p)
            .map(|b| 1 + u16::from(b.city))
            .sum::<u16>()
            + u16::from(self.players[p].bonus)
            + 2 * u16::from(self.award_army == Some(p))
            + 2 * u16::from(self.award_road == Some(p))
            + self.scenario_points(p)
    }
    /// 在公开分数上加上本人持有的全部胜利点牌，包括本回合新得牌。
    pub fn points(&self, p: usize) -> u16 {
        self.public_points(p)
            + u16::from(self.players[p].dev[4])
            + u16::from(self.players[p].fresh[4])
    }
    /// 公开资源牌总数，发展牌不计入七点弃牌上限。
    pub fn total_hand(&self, p: usize) -> u16 {
        self.players[p].hand.iter().sum()
    }
    /// 交点必须至少邻接一块已揭示、可建造的陆地。
    pub fn site_land(&self, v: usize) -> bool {
        self.map().nodes[v]
            .tiles
            .iter()
            .any(|&t| !self.tiles[t].hidden && self.tiles[t].kind <= map::DESERT)
    }
}
