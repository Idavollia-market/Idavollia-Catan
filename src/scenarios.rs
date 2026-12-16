//! 串联各剧本的初始部署、建造限制、计分和终局条件。

use crate::{fortress::Fortress, map::DESERT, state::Board, tribes::Tribes, wonders::Wonders};
use plugin_sdk::{PluginRng, abi::VictoryResult};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[derive(Default, Clone, Serialize, Deserialize)]
/// 保存布匹、礼物、堡垒与奇观独立的组件状态。
pub struct ScenarioState {
    pub tribes: Tribes,
    pub fortress: Fortress,
    pub wonders: Wonders,
}

impl Board {
    /// 在通用棋盘就位后部署所选剧本的专用组件。
    pub fn init_scenario(&mut self, rng: &mut impl PluginRng) {
        match self.scenario {
            5 | 6 => self.tribes_init(rng),
            7 => self.fortress_init(),
            8 => self.wonders_init(),
            _ => {}
        }
    }
    /// 按剧本检查起始岛、禁建标记和专属登岸位置。
    pub fn scenario_site(&self, p: usize, v: usize, setup: bool) -> bool {
        let tiles = self.map().nodes[v].tiles;
        match self.scenario {
            1 | 4 if setup => tiles
                .iter()
                .any(|&i| self.map().cells[i].group == 1 && self.tiles[i].kind <= DESERT),
            3 if setup => tiles
                .iter()
                .any(|&i| matches!(self.map().cells[i].group, 1 | 2)),
            5 => tiles.iter().any(|&i| {
                self.tiles[i].number != 0
                    || (self.tiles[i].kind == DESERT
                        && self.tiles[i].region != 0
                        && self
                            .tiles
                            .iter()
                            .any(|x| x.region == self.tiles[i].region && x.number != 0))
            }),
            7 => self.fortress_site(p, v, setup),
            8 => self.wonders_site(v, setup),
            _ => true,
        }
    }
    /// 海盗群岛的船须遵守本席固定航线。
    pub fn scenario_edge(&self, p: usize, e: usize, ship: bool) -> bool {
        self.scenario != 7 || self.fortress_edge(p, e, ship)
    }
    /// 在造船与移船之后处理通商、礼物或抵达堡垒航路。
    pub fn ship_arrived(&mut self, p: usize, e: usize, rng: &mut impl PluginRng) {
        match self.scenario {
            5 | 6 => self.tribes_ship(p, e, rng),
            7 => self.fortress_ship(p, e),
            _ => {}
        }
    }
    /// 认领奇观时，一枚备用船会占在奇观牌上。
    pub fn reserved_ships(&self, p: usize) -> usize {
        usize::from(self.scenario == 8 && self.wonder_claimed(p))
    }
    /// 尚未解放的堡垒占用该席一枚村庄棋子。
    pub fn reserved_settlements(&self, p: usize) -> usize {
        usize::from(self.scenario == 7 && !self.fortress_captured(p))
    }
    /// 布匹按两匹一分向下取整。
    pub fn scenario_points(&self, p: usize) -> u16 {
        if self.scenario == 6 {
            self.cloth(p) / 2
        } else {
            0
        }
    }
    /// 返回当前剧本可以公开展示的标记、库存和进度。
    pub fn scenario_info(&self) -> Value {
        match self.scenario {
            5 | 6 => self.tribes_public(),
            7 => self.fortress_public(),
            8 => self.wonders_public(),
            _ => json!({}),
        }
    }
    /// 按当前剧本和行动时机确定胜者，终局后封闭所有动作。
    pub fn check_end(&mut self) {
        if self.outcome.is_some() {
            return;
        }
        let p = self.turn;
        let (winners, reason) =
            if let Some(winners) = (self.scenario == 6).then(|| self.cloth_winners()).flatten() {
                (winners, "布匹村庄库存触发终局，依次比较胜利点与布匹")
            } else {
                if self.special_build
                    || self.actor != p
                    || !matches!(self.stage.as_str(), "roll" | "build" | "free_route")
                {
                    return;
                }
                let win = match self.scenario {
                    7 => self.points(p) >= 10 && self.fortress_captured(p),
                    8 => self.wonder_win(p),
                    _ => self.points(p) >= u16::from(self.target),
                };
                if !win {
                    return;
                }
                (
                    vec![p],
                    match self.scenario {
                        7 => "解放海盗堡垒并取得目标胜利点",
                        8 => "达成卡坦奇观胜利条件",
                        _ => "在自己的回合达到目标胜利点",
                    },
                )
            };
        let names = winners
            .iter()
            .map(|&p| format!("{}（{} 分）", self.seats[p].display_name, self.points(p)))
            .collect::<Vec<_>>()
            .join("、");
        self.summary = format!("{names}获胜。{reason}。");
        self.outcome = Some(VictoryResult {
            winning_teams: vec![],
            winner_ids: winners
                .iter()
                .map(|&p| self.seats[p].actor_id.clone())
                .collect(),
            reason: reason.into(),
            summary: self.summary.clone(),
        });
        self.stage = "over".into();
    }
}
