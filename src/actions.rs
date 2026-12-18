//! 将房间请求映射到棋盘当前允许的动作，并原子结算该步及其公开事件。

use crate::{
    map,
    state::{Act, Board},
};
use plugin_sdk::{PluginRng, abi::*};
use serde_json::{Value, json};

impl Act {
    /// 界面、人工操作与确定性兜底共用同一载荷编码。
    pub fn choice(self) -> String {
        format!("{}:{}", self.1, self.2)
    }

    /// 为宿主生成与界面相同的协议动作。
    pub fn wire(self) -> GameAction {
        GameAction {
            action_type: self.0.into(),
            payload: json!({"choice":self.choice()}),
            client_req_id: None,
            expected_phase_seq: None,
        }
    }
}

impl Board {
    /// 从权威状态枚举选择；任一入口都重新校验所选席位、阶段与位置。
    pub fn options(&self) -> Vec<Act> {
        if self.outcome.is_some() {
            return vec![];
        }
        if self.stage == "choose" {
            let last = if self.players.len() == 2 { 0 } else { 9 };
            return (0..=last).map(|s| Act::single("scenario", s)).collect();
        }
        if self.stage == "port_setup" {
            return (0..self.ports.len())
                .filter(|&e| self.port_open(e))
                .map(|e| Act::single("start_port", e))
                .collect();
        }
        let mut out = vec![];
        self.geometry_options(&mut out);
        self.economy_options(&mut out);
        match self.scenario {
            5 => self.tribes_actions(&mut out),
            7 => self.fortress_actions(&mut out),
            8 => self.wonders_actions(&mut out),
            _ => {}
        }
        out
    }

    fn resolve(&self, actor: &str, action: &GameAction) -> Result<Act, AbiError> {
        if self.outcome.is_some() || self.seats[self.actor].actor_id != actor {
            return Err(AbiError::new("wrong_actor", "当前未轮到该席位行动"));
        }
        let parts = action
            .payload
            .as_object()
            .filter(|o| o.len() == 1)
            .and_then(|o| o.get("choice"))
            .and_then(Value::as_str)
            .and_then(|s| s.split_once(':'))
            .and_then(|(a, b)| Some((a.parse::<usize>().ok()?, b.parse::<usize>().ok()?)));
        self.options()
            .into_iter()
            .find(|a| {
                a.0 == action.action_type
                    && Some((a.1, a.2)) == parts
                    && action.payload["choice"] == a.choice()
            })
            .ok_or_else(|| {
                AbiError::new("illegal_action", "该选项在当前局面不可用，请按最新棋盘选择")
            })
    }
    /// 使用当前候选验证身份、选项及载荷格式。
    pub fn validate(&self, actor: &str, action: &GameAction) -> ValidationResult {
        match self.resolve(actor, action) {
            Ok(_) => ValidationResult::Valid,
            Err(e) => ValidationResult::Invalid {
                code: e.code,
                message: e.message,
                hint: Some("请在当前动作内选择完整的 choice，切换动作后不要沿用上次的交点或边编号。".into()),
            },
        }
    }
    /// 原子处理合法动作，并将公开摘要与演出锚点交给宿主。
    pub fn apply(
        &mut self,
        actor: &str,
        action: &GameAction,
        rng: &mut impl PluginRng,
    ) -> Result<(Vec<NewEvent>, bool), AbiError> {
        let selected = self.resolve(actor, action)?;
        let player = self.actor;
        let from = match selected.0 {
            "move_ship" => self.move_from,
            "move_robber" => self.robber,
            "move_pirate" => self.pirate,
            _ => None,
        };
        let phase = self.phase();
        let pre_label = self.option_title(selected);
        let old_summary = self.summary.clone();
        match selected {
            Act("scenario", s, _) => self.start(s as u8, rng),
            Act("start_port", e, _) => self.place_start_port(e),
            a if self.apply_geometry(a, rng) => {}
            a if self.apply_economy(a, rng) => {}
            a if self.tribes_apply(a) => {}
            a if self.wonders_apply(a) => {}
            a if self.fortress_apply(a, rng) => {}
            _ => return Err(AbiError::new("action_handler", "动作缺少结算入口")),
        }
        self.interrupt_gold();
        if self.summary == old_summary {
            let player = &self.seats[player].display_name;
            // 玩家逐张弃牌与交易草稿只公示进度，类型与数量由私有投影交还给本人。
            let public = match selected.0 {
                "discard" => "弃置了一张资源牌".into(),
                "buy_dev" => "购买了一张发展牌".into(),
                "offer_give" | "offer_want" | "offer_remove_give" | "offer_remove_want" => {
                    "调整了交易报价".into()
                }
                _ => pre_label,
            };
            self.summary = format!("{player} · {public}");
        }
        self.check_end();
        let mut payload = json!({"summary":self.summary});
        if selected.0 == "roll" {
            payload["dice"] = json!(self.dice);
        }
        if let Some(at) = location_kind(selected.0) {
            payload["at"] = json!(at);
            payload["id"] = json!(selected.1);
            if let Some(from) = from {
                payload["from_id"] = json!(from);
            }
        }
        let events = vec![NewEvent {
            event_type: "catan_step".into(),
            actor_id: Some(actor.into()),
            visibility: VisibilityScope::Public,
            payload,
        }];
        let next = self.phase();
        let reenter = phase.name == next.name
            && phase.round_num == next.round_num
            && phase.active_speaker_id != next.active_speaker_id;
        Ok((events, reenter))
    }

    /// 分组展示开局模式和棋盘位置；序号与免装回退、地图点选完全相同。
    pub fn option_title(&self, a: Act) -> String {
        let Act(kind, i, _) = a;
        match kind {
            "scenario" => map::TITLES[i].into(),
            "wonder_claim" | "wonder_stage" => format!("{} · {}", verb(kind), self.wonder_name(i)),
            "use_gift_port" => format!("安置{}港", map::RES.get(i).unwrap_or(&"通用")),
            _ if location_kind(kind).is_some() => {
                let place = match location_kind(kind) {
                    Some("node") => "交点",
                    Some("edge") => "边",
                    _ => "地块",
                };
                let detail = match location_kind(kind) {
                    Some("node") => self.map().nodes[i].tiles,
                    Some("edge") => self.map().edges[i].tiles,
                    _ => std::slice::from_ref(&a.1),
                }
                .iter()
                .map(|&t| self.tile_name(t))
                .collect::<Vec<_>>()
                .join("／");
                let port = if location_kind(kind) == Some("node") {
                    self.map().nodes[i]
                        .edges
                        .iter()
                        .find_map(|&e| self.ports[e])
                        .map(|p| {
                            format!(" · {}港", map::RES.get(usize::from(p)).unwrap_or(&"通用"))
                        })
                        .unwrap_or_default()
                } else {
                    String::new()
                };
                format!(
                    "{} · {place} {}（{detail}）{port}",
                    self.action_label(kind),
                    i + 1
                )
            }
            _ => self.economy_title(a).unwrap_or_else(|| verb(kind).into()),
        }
    }
    /// 玩家可见的地块描述，迷雾格只显示背面。
    pub fn tile_name(&self, i: usize) -> String {
        let t = self.tiles[i];
        if t.hidden {
            return "迷雾".into();
        }
        let name = [
            "森林",
            "丘陵",
            "牧场",
            "麦田",
            "矿山",
            "金矿",
            "沙漠",
            "海",
            "外海",
            "骷髅海",
            "布匹岛",
        ][usize::from(t.kind)];
        if t.second != 0 {
            format!("{name}{}/{}", t.number, t.second)
        } else if t.number != 0 {
            format!("{name}{}", t.number)
        } else {
            name.into()
        }
    }
}

/// 声明空间动作的锚点类型，同一编号用于标准牌桌、面板与演出。
pub fn location_kind(kind: &str) -> Option<&'static str> {
    match kind {
        "settlement" | "city" => Some("node"),
        "road" | "ship" | "move_ship" | "lift_ship" | "start_port" | "gift_port" => Some("edge"),
        "move_robber" | "move_pirate" => Some("tile"),
        _ => None,
    }
}
/// 给棋盘与剧本动作提供统一的中文名称。
pub fn verb(kind: &str) -> &str {
    match kind {
        "scenario" => "选择剧本",
        "settlement" => "建村庄",
        "city" => "升级城市",
        "road" => "铺设道路",
        "ship" => "建造船只",
        "move_ship" => "移船至",
        "lift_ship" => "选择待移动船只",
        "cancel_move" => "取消移船",
        "finish_free" => "结束免费建路",
        "start_port" | "gift_port" => "安置港口",
        "cancel_gift_port" => "暂缓安置",
        "use_gift_port" => "使用港口礼物",
        "fortress_assault" => "进攻海盗堡垒",
        "wonder_claim" => "认领奇观",
        "wonder_stage" => "建造一阶奇观",
        _ => kind,
    }
}
