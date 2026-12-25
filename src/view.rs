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
        let (villages,cities) = self.building_limits();
        let mut remaining = [15usize,15-self.reserved_ships(p),villages-self.reserved_settlements(p),cities];
        for r in self.routes.iter().flatten().filter(|r| r.owner==p) {
            let slot = usize::from(r.ship);
            remaining[slot] = remaining[slot].saturating_sub(1);
        }
        for b in self.buildings.iter().flatten().filter(|b| b.owner==p) {
            let slot = 2+usize::from(b.city);
            remaining[slot] = remaining[slot].saturating_sub(1);
        }
        use crate::routes::{ROAD,SHIP,SETTLE,CITY};
        private["construction"] = json!({"left":remaining,"cost":[ROAD,SHIP,SETTLE,CITY]});
        if let Some(note) = private["receipt"].as_str() {
            private["receipt"] = json!(format!("第 {} 席 · {note}", self.seats[p].seat_no));
        }
        private.as_object_mut().unwrap().retain(|key, value| {
            !value.is_null() && !(matches!(key.as_str(), "discard_left" | "gold_left" | "plenty_left") && value == 0)
        });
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
            "title":TITLES[self.scenario as usize],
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
        public.as_object_mut().unwrap().retain(|key, value| {
            !value.is_null() && !(key == "special_build" && value == false)
        });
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
                "properties":{"choice":{"title":"选择"}}});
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
        let stage = layout(row([
            item(StageComponent::NamedSandboxPanel {
                panel_id: "board".into(),
            })
            .width(fr(3))
            .height(auto())
            .min_width(480),
            item(StageComponent::NamedSandboxPanel {
                panel_id: "ledger".into(),
            })
            .width(fr(1))
            .height(auto())
            .min_width(260)
            .max_width(360),
        ]));
        let mut ui = vec![stage];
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

impl Board {
    /// 只提供本席当前报告，跨席标识、旧游标和未知资源一律返回空页。
    pub(crate) fn report(&self, v: &ViewerContext, query: AgentQuery) -> Option<AgentQueryResult> {
        if v.access != ViewerAccess::Player {return None;}
        let p = self.viewer_seat(v)?;
        let key = "island";
        let id = format!("{key}-{p}");
        let title = "海港与产出";
        Some(match query {
            AgentQuery::Describe => AgentQueryResult::Description { resources: vec![ResourceDescriptor {
                key:key.into(),label:title.into(),description:"已探索地格、港口编号及本席沿岸建筑的生产点数".into()
            }] },
            AgentQuery::List { resource, cursor, limit } => AgentQueryResult::List {
                items: if resource==key && cursor.is_none() && limit>0 {
                    vec![ResourceSummary {id,title:title.into(),summary:"已探索地格、港口编号及本席沿岸建筑的生产点数".into()}]
                } else {vec![]}, next:None
            },
            AgentQuery::Get { resource, id: requested, cursor, limit } => AgentQueryResult::Detail {
                items: if resource==key && requested==id && cursor.is_none() && limit>0 {
                    let content = self.report_text(p);
                    vec![ResourceChunk {id,title:title.into(),content}]
                } else {vec![]}, next:None
            }
        })
    }

    fn report_text(&self, p: usize) -> String {
        let mut rows = vec![format!("{}，目标 {} 分。地格按棋盘索引排列，点数不含封锁修正。",TITLES[self.scenario as usize],self.target)];
        for (i,(tile,cell)) in self.tiles.iter().zip(self.map().cells).enumerate() {
            if tile.hidden || tile.kind>5 {continue;}
            let units:u16=cell.nodes.iter().filter_map(|&v|self.buildings[v]).filter(|b|b.owner==p).map(|b|if b.city {2}else{1}).sum();
            let resource=RES.get(tile.kind as usize).copied().unwrap_or("金田");
            rows.push(format!("格{i} {resource} {}{}点，己方产能 {units}{}",tile.number, if tile.second>0 {format!("/{}",tile.second)} else {String::new()}, if self.robber==Some(i) {"（强盗）"}else{""}));
        }
        for (edge,kind) in self.ports.iter().enumerate().filter_map(|(e,k)| k.map(|n|(e,n))) {
            rows.push(format!("边{edge} {}港",RES.get(kind as usize).copied().unwrap_or("通用")));
        }
        rows.join("；")
    }
}
