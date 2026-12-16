//! 生成六角棋盘、免装桌面与玩家上下文。雾区只投影占位，资源和发展牌仅向持有者揭示。

use crate::{
    actions::verb,
    map::{RES, TITLES},
    state::{Act, Board},
};
use plugin_sdk::{CueBuilder, PresentationBuilder, abi::*};
use serde_json::{Value, json};

// 免装客机无法读取插件本地资源，因此需要在公开投影中随阶段发送同一份中文名称。
const PHASE_LABELS: &[(&str, &str)] = include!(concat!(env!("OUT_DIR"), "/phase_labels.rs"));

const DEVELOPMENT: [&str; 5] = ["骑士", "道路建设", "丰收", "垄断", "胜利点"];

impl Board {
    fn private_stock(&self, p: usize) -> Value {
        let stock = &self.players[p];
        let mut private = self.economy_private(p);
        private["hand"] = json!(stock.hand);
        private["dev"] = json!(stock.dev);
        private["fresh"] = json!(stock.fresh);
        private["points"] = json!(self.points(p));
        if let Some(note) = private["receipt"].as_str() {
            private["receipt"] = json!(format!("第 {} 席 · {note}", self.seats[p].seat_no));
        }
        private
    }

    fn public_summary(&self) -> Value {
        let scores:Vec<_>=(0..self.players.len()).map(|p|{
            let player=&self.players[p];
            let dev:u16=player.dev.iter().chain(&player.fresh).map(|&n|u16::from(n)).sum();
            json!({"points":if self.outcome.is_some(){self.points(p)}else{self.public_points(p)},
                "cards":self.total_hand(p),"dev":dev,"knights":player.knights,"length":self.lengths[p]})
        }).collect();
        let phase_label = PHASE_LABELS
            .iter()
            .find_map(|&(id, label)| (id == self.stage).then_some(label));
        let mut public = json!({
            "title":if self.stage=="choose" {"卡坦岛"}else{TITLES[self.scenario as usize]},
            "scenario":self.scenario,"summary":self.summary,"target":self.target,"dice":self.dice,
            "bank":self.bank,"dev_left":self.deck.len(),"robber":self.robber,"pirate":self.pirate,
            "special_build":self.special_build,
            "trade":self.economy_public()["trade"],"phase_label":phase_label,
            "turn":self.turn,"road_award":self.award_road,"army_award":self.award_army,"winner":self.outcome
        });
        public["scores"] = Value::Array(scores);
        public["special"] = self.scenario_info();
        if self.stage == "port_setup" {
            public["next_port"] = json!(self.map_tokens.last());
        }
        public
    }

    // 只传已揭示的地块与已放置的棋子。面板按编译地图相同的遍历顺序重建交点和边。
    fn public_board(&self) -> Value {
        let mut public = self.public_summary();
        let tiles: Vec<_> = self
            .tiles
            .iter()
            .zip(self.map().cells)
            .map(|(tile, cell)| {
                let face = if tile.hidden {
                    (11, 0, 0)
                } else {
                    (tile.kind, tile.number, tile.second)
                };
                (cell.x, cell.y, face.0, face.1, face.2)
            })
            .collect();
        let buildings: Vec<_> = self
            .buildings
            .iter()
            .enumerate()
            .filter_map(|(i, b)| b.map(|b| (i, b.owner, b.city)))
            .collect();
        let routes: Vec<_> = self
            .routes
            .iter()
            .enumerate()
            .filter_map(|(i, r)| r.map(|r| (i, r.owner, r.ship, r.warship)))
            .collect();
        let ports: Vec<_> = self
            .ports
            .iter()
            .enumerate()
            .filter_map(|(i, p)| p.map(|kind| (i, kind)))
            .collect();
        public["board_rows"] = Value::String(
            serde_json::to_string(&(tiles, buildings, routes, ports))
                .expect("棋盘行仅含有限整数和布尔值"),
        );
        public
    }

    fn viewer_seat(&self, v: &ViewerContext) -> Option<usize> {
        (v.access == ViewerAccess::Player)
            .then(|| self.seats.iter().position(|s| s.actor_id == v.viewer_id))
            .flatten()
    }

    fn allowed_groups(&self, choices: &[Act]) -> Vec<AllowedAction> {
        let mut groups: Vec<(&str, Vec<Value>)> = Vec::new();
        for &a in choices {
            let mut opt = json!({"const":a.choice(),"title":self.option_title(a)});
            if let Some(at) = crate::actions::location_kind(a.0) {
                opt["x-at"] = json!(at);
                opt["x-id"] = json!(a.1);
            }
            if let Some((_, values)) = groups.iter_mut().find(|(k, _)| *k == a.0) {
                values.push(opt);
            } else {
                groups.push((a.0, vec![opt]));
            }
        }
        groups.into_iter().map(|(k,opts)|{
            let mut schema=json!({"type":"object","required":["choice"],"additionalProperties":false,
                "properties":{"choice":{"type":"string","title":"选择"}}});
            schema["properties"]["choice"]["oneOf"]=Value::Array(opts);
            AllowedAction{action_type:k.into(),label:self.action_label(k).to_owned(),payload_schema:schema}
        }).collect()
    }

    /// 标准动作栏和沙盒棋盘共用的动作名称。
    pub fn action_label<'a>(&self, k: &'a str) -> &'a str {
        self.economy_verb(k).unwrap_or_else(|| verb(k))
    }

    /// 依据已验证的席位授权生成可提交动作、棋盘和防窥抽屉。
    pub fn project(&self, v: ViewerContext) -> ProjectedView {
        let mine = self.viewer_seat(&v);
        let choices = if mine == Some(self.actor) {
            self.ranked_options()
        } else {
            vec![]
        };
        let allowed = self.allowed_groups(&choices);
        let mut ui = vec![UiDirective::NamedSandboxPanel {
            panel_id: "board".into(),
        }];
        let mut row = Vec::new();
        if self.stage != "choose" {
            row.push(UiDirective::NamedSandboxPanel {
                panel_id: "ledger".into(),
            });
        }
        if !allowed.is_empty() {
            row.push(UiDirective::ActionBar);
        }
        if !row.is_empty() {
            ui.push(UiDirective::Row { children: row });
        }
        ui.push(self.standard_table(mine, &allowed));
        let mut private = json!({});
        if let Some(p) = mine {
            private = self.private_stock(p);
            let mut entries: Vec<SecretEntry> = (0..5)
                .flat_map(|r| {
                    let stock = &self.players[p];
                    let res = SecretEntry {
                        label: RES[r].into(),
                        content: format!("{} 张", stock.hand[r]),
                        asset_id: Some(format!("r{r}")),
                    };
                    let dev = (stock.dev[r] + stock.fresh[r] > 0).then(|| SecretEntry {
                        label: DEVELOPMENT[r].into(),
                        content: format!(
                            "可用 {} 张，本轮新得 {} 张",
                            stock.dev[r], stock.fresh[r]
                        ),
                        asset_id: Some(format!("d{r}")),
                    });
                    std::iter::once(res).chain(dev)
                })
                .collect();
            if let Some(trade) = private["trade"].as_object() {
                let describe = |stock: &[u16; 5]| -> String {
                    let names = (0..5)
                        .filter(|&r| stock[r] > 0)
                        .map(|r| format!("{} ×{}", RES[r], stock[r]))
                        .collect::<Vec<_>>();
                    if names.is_empty() {
                        "无".into()
                    } else {
                        names.join("、")
                    }
                };
                let from = trade["from"].as_u64().unwrap_or(p as u64) as usize;
                entries.push(SecretEntry {
                    label: "交易条款".into(),
                    content: format!(
                        "{}付出{}，索取{}。",
                        self.seats[from].display_name,
                        describe(&self.trade.give),
                        describe(&self.trade.want)
                    ),
                    asset_id: None,
                });
            }
            if let Some(receipt) = private["receipt"].as_str() {
                entries.push(SecretEntry {
                    label: "最近收据".into(),
                    content: receipt.into(),
                    asset_id: None,
                });
            }
            ui.push(UiDirective::SecretDrawer {
                entries,
                press_to_reveal: true,
            });
        } else if matches!(
            v.access,
            ViewerAccess::GameMaster
                | ViewerAccess::AuthorizedSpectator
                | ViewerAccess::AuthorizedReplay
        ) {
            private = json!({"all_players":self.seats.iter().enumerate().map(|(p,s)|(s.actor_id.clone(),self.private_stock(p))).collect::<serde_json::Map<_,_>>()});
        }
        ProjectedView {
            room_id: self.room_id.clone(),
            viewer_id: v.viewer_id,
            phase: self.stage.clone(),
            phase_seq: 0,
            round_num: self.round,
            floor_mode: FloorMode::Sequential,
            active_speaker_id: self.phase().active_speaker_id,
            players: self.seats.clone(),
            public_state: self.public_board(),
            private_state: private,
            allowed_actions: allowed,
            ui_directives: ui,
        }
    }

    fn standard_table(&self, mine: Option<usize>, groups: &[AllowedAction]) -> UiDirective {
        let seats = self
            .seats
            .iter()
            .enumerate()
            .map(|(p, s)| TableSeat {
                actor_id: s.actor_id.clone(),
                status: format!(
                    "{} 分 · {} 资源 · 商路 {}",
                    if self.outcome.is_some() {
                        self.points(p)
                    } else {
                        self.public_points(p)
                    },
                    self.total_hand(p),
                    self.lengths[p]
                ),
                badges: vec![],
                dimmed: false,
                concealed: 0,
                back_asset: None,
                token_asset: None,
                shown: vec![],
                tokens: None,
            })
            .collect();
        let mut zones = vec![];
        if let Some(p) = mine {
            let cards = (0..5)
                .filter(|&r| self.players[p].hand[r] > 0)
                .map(|r| {
                    card(
                        format!("r{r}"),
                        format!("{} ×{}", RES[r], self.players[p].hand[r]),
                        None,
                    )
                })
                .collect();
            zones.push(zone("hand", TableSlot::Hand, "我的资源", cards));
        }
        // 候选区使用同一套带地形与点数的选项，免装玩家也能选择确切的交点与边。
        for group in groups {
            let opts = group.payload_schema["properties"]["choice"]["oneOf"]
                .as_array()
                .unwrap();
            // 整组选项较多时由动作栏呈现，避免重复几十张图卡和位置描述。
            if opts.len() > 6 && group.action_type != "scenario" {
                continue;
            }
            let cards = opts
                .iter()
                .map(|opt| {
                    let pick = TablePick {
                        action_type: group.action_type.clone(),
                        field: "choice".into(),
                        value: opt["const"].clone(),
                        requires: vec![],
                        target_ids: vec![],
                        primary: true,
                        await_drop: None,
                        hint: None,
                        confirm: Some(true),
                    };
                    let location = opt["const"]
                        .as_str()
                        .and_then(|value| value.split_once(':'))
                        .map(|(id, _)| id)
                        .unwrap_or("");
                    let art = match group.action_type.as_str() {
                        "scenario" => format!("scenario{location}"),
                        "discard" | "choose_gold" | "choose_plenty" | "monopoly" | "bank_trade"
                        | "offer_give" | "offer_want" | "offer_remove_give"
                        | "offer_remove_want" => format!("r{location}"),
                        "knight" => "d0".into(),
                        "road_building" => "d1".into(),
                        "plenty" => "d2".into(),
                        "buy_dev" => "back".into(),
                        _ => "reference".into(),
                    };
                    card(art, opt["title"].as_str().unwrap().into(), Some(pick))
                })
                .collect();
            zones.push(zone(
                &group.action_type,
                TableSlot::Choices,
                &group.label,
                cards,
            ));
        }
        UiDirective::TableScene {
            center_note: None,
            seats,
            zones,
        }
    }

    /// 模型仅接收裁剪的牌面与棋盘；首个候选与离线兜底共享同一排序。
    pub fn agent_context(&self, v: &ViewerContext) -> Value {
        let p = self.viewer_seat(v);
        let mut context = json!({"viewer_id":v.viewer_id,"phase":self.stage,"round_num":self.round,"players":self.seats,
            "can_act":p==Some(self.actor) && self.outcome.is_none()});
        context["public_state"] = self.public_summary();
        context["private_state"] = p
            .map(|p| self.private_stock(p))
            .unwrap_or_else(|| json!({}));
        context
    }

    /// 从宿主已裁剪的权威步骤构造骰点或棋盘锚点强调。同步和回放跳转无需补演。
    pub fn presentation(events: &[GameEvent]) -> Option<Presentation> {
        let event = events.iter().find(|e| e.event_type == "catan_step")?;
        let mut batch = PresentationBuilder::new(event.seq.to_string());
        if let Some(d) = event.payload["dice"].as_array() {
            batch.push(
                CueBuilder::new(MotionKind::Roll)
                    .to(BoardAnchor::custom("dice"))
                    .title("掷骰")
                    .result(format!("{} + {}", d.first()?, d.get(1)?)),
            );
        } else if let (Some(at), Some(id)) =
            (event.payload["at"].as_str(), event.payload["id"].as_u64())
        {
            let cue = if let Some(from) = event.payload["from_id"].as_u64() {
                CueBuilder::new(MotionKind::Move).from(BoardAnchor::custom(format!("{at}:{from}")))
            } else {
                CueBuilder::new(MotionKind::Highlight)
            };
            batch.push(
                cue.to(BoardAnchor::custom(format!("{at}:{id}")))
                    .title(event.payload["summary"].as_str().unwrap_or("棋盘变化")),
            );
        }
        batch.build()
    }
}

fn card(asset_id: String, label: String, pick: Option<TablePick>) -> TableCard {
    TableCard {
        instance_id: None,
        asset_id,
        alt: label.clone(),
        caption: Some(label),
        detail: None,
        detail_placement: None,
        face_down: false,
        pick,
    }
}
fn zone(id: &str, slot: TableSlot, label: &str, cards: Vec<TableCard>) -> TableZone {
    TableZone {
        id: id.into(),
        slot,
        label: label.into(),
        when_field: None,
        count: None,
        order_field: None,
        cards,
        drops: None,
        tokens: None,
    }
}
