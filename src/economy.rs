//! 骰子产出、银行、玩家交易、发展牌及五六人特别建造的权威结算。

use crate::{
    map::{DESERT, FRAME, GOLD, RES, SEA},
    routes::{CITY, ROAD, SETTLE, SHIP, award},
    state::{Act, Board, Trade},
};
use plugin_sdk::PluginRng;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

const DEV_COST: [u16; 5] = [0, 0, 1, 1, 1];
const DEV_NAMES: [&str; 5] = ["骑士", "道路建设", "丰收", "垄断", "胜利点"];

/// 中断期间保存原有阶段和行动席，交易草稿与个人收据仅向参与者投影。
#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Economy {
    gold_resume: Option<(String, usize)>,
    plenty_left: u8,
    discarded: [u16; 5],
    proposer: usize,
    counterparty: Option<usize>,
    receipts: Vec<Option<String>>,
}

/// 返回经济动作的中文名称；棋盘与标准动作栏共用。
pub fn economy_action_label(code: &str) -> Option<&'static str> {
    Some(match code {
        "roll" => "掷骰",
        "buy_dev" => "购买发展牌",
        "knight" => "打出骑士",
        "road_building" => "打出道路建设",
        "plenty" => "打出丰收",
        "monopoly" => "打出垄断",
        "discard" => "弃置资源",
        "move_robber" => "移动强盗",
        "move_pirate" => "移动海盗",
        "steal_resource" => "随机抽取资源",
        "steal_cloth" => "取走一匹布",
        "choose_gold" => "领取自选资源",
        "choose_plenty" => "领取丰收资源",
        "bank_trade" => "与银行或港口交易",
        "open_trade" => "拟定玩家交易",
        "offer_give" => "增加付出的资源",
        "offer_want" => "增加索取的资源",
        "offer_remove_give" => "减少付出的资源",
        "offer_remove_want" => "减少索取的资源",
        "offer_send" => "发送报价",
        "trade_accept" => "接受报价",
        "trade_reject" => "拒绝报价",
        "trade_counter" => "提出还价",
        "trade_cancel" => "取消报价",
        "end_turn" => "结束回合",
        "finish_special" => "结束特别建造",
        _ => return None,
    })
}

impl Board {
    /// 根据村庄和城市接入的港口计算每种资源的最低交易比率。
    pub fn bank_rates(&self, p: usize) -> [u16; 5] {
        let mut rates = [4; 5];
        for (edge, port) in self.ports.iter().enumerate() {
            let Some(kind) = *port else { continue };
            if self.map().edges[edge]
                .ends
                .iter()
                .all(|&v| !self.buildings[v].is_some_and(|b| b.owner == p))
            {
                continue;
            }
            if kind == 5 {
                for rate in &mut rates {
                    *rate = (*rate).min(3);
                }
            } else if let Some(rate) = rates.get_mut(usize::from(kind)) {
                *rate = 2;
            }
        }
        rates
    }

    fn note(&mut self, p: usize, message: String) {
        self.economy.receipts.resize(self.players.len(), None);
        self.economy.receipts[p] = Some(message);
    }

    /// 购买或获赠的发展牌在该席的下个普通回合开始时加入可打出的牌。
    pub fn draw_dev(&mut self, p: usize) {
        if let Some(card) = self.deck.pop() {
            self.players[p].fresh[usize::from(card)] += 1;
            self.note(p, format!("获得一张{}牌。", DEV_NAMES[usize::from(card)]));
        }
    }

    /// 所有经济动作仅从当前行动者的手牌和桌面公开信息枚举。
    pub fn economy_options(&self, out: &mut Vec<Act>) {
        let p = self.actor;
        match self.stage.as_str() {
            "roll" | "build" => {
                if self.stage == "roll" {
                    out.push(Act::plain("roll"));
                } else {
                    if !self.deck.is_empty() && self.can_pay(p, DEV_COST) {
                        out.push(Act::plain("buy_dev"));
                    }
                    if self.special_build {
                        out.push(Act::plain("finish_special"));
                        return;
                    }
                    let rates = self.bank_rates(p);
                    for (give, rate) in rates.iter().enumerate() {
                        if self.players[p].hand[give] < *rate {
                            continue;
                        }
                        for get in 0..5 {
                            if give != get && self.bank[get] > 0 {
                                out.push(Act("bank_trade", give, get));
                            }
                        }
                    }
                    if self.total_hand(p) > 0 {
                        out.push(Act::plain("open_trade"));
                    }
                    out.push(Act::plain("end_turn"));
                }
                if self.played || self.special_build {
                    return;
                }
                let dev = &self.players[p].dev;
                if dev[0] > 0 && (self.scenario != 7 || self.can_upgrade_warship(p)) {
                    out.push(Act::plain("knight"));
                }
                if dev[1] > 0 && self.free_route_possible(p) {
                    out.push(Act::plain("road_building"));
                }
                if dev[2] > 0 && self.bank.iter().any(|n| *n > 0) {
                    out.push(Act::plain("plenty"));
                }
                if dev[3] > 0 {
                    for r in 0..5 {
                        out.push(Act::single("monopoly", r));
                    }
                }
            }
            "discard" => {
                for r in 0..5 {
                    if self.players[p].hand[r] > 0 {
                        out.push(Act::single("discard", r));
                    }
                }
            }
            "gold" | "plenty" => {
                let kind = if self.stage == "gold" {
                    "choose_gold"
                } else {
                    "choose_plenty"
                };
                for r in 0..5 {
                    if self.bank[r] > 0 {
                        out.push(Act::single(kind, r));
                    }
                }
            }
            "hazard" => {
                for (t, hex) in self.tiles.iter().enumerate() {
                    if hex.hidden {
                        continue;
                    }
                    if hex.kind <= DESERT
                        && (self.scenario != 5 || hex.number != 0)
                        && self.robber != Some(t)
                    {
                        out.push(Act::single("move_robber", t));
                    }
                    if self.pirate != Some(t) && self.pirate_destination(p, t) {
                        out.push(Act::single("move_pirate", t));
                    }
                }
            }
            "steal" => self.steal_options(out),
            "trade_draft" => self.draft_options(out),
            "trade_reply" => {
                if self.can_pay(p, self.trade.want) {
                    out.push(Act::plain("trade_accept"));
                }
                out.push(Act::plain("trade_reject"));
                if self.total_hand(p) > 0 {
                    out.push(Act::plain("trade_counter"));
                }
            }
            _ => {}
        }
    }

    fn free_route_possible(&self, p: usize) -> bool {
        self.has_route_site(p, false) || self.has_route_site(p, true)
    }

    fn has_route_site(&self, p: usize, ship: bool) -> bool {
        if ship && self.scenario == 0 {
            return false;
        }
        let limit = if ship {
            15 - self.reserved_ships(p)
        } else {
            15
        };
        let owned = self.routes.iter().enumerate().filter_map(|(e, r)| {
            r.is_some_and(|r| r.owner == p && r.ship == ship)
                .then_some(e)
        });
        if owned.clone().take(limit).count() == limit {
            return false;
        }
        let map = self.map();
        let buildings = self
            .buildings
            .iter()
            .enumerate()
            .filter_map(|(v, b)| b.is_some_and(|b| b.owner == p).then_some(v));
        // 普通造路、造船只能接己方建筑或同类路线，只需查这些端点旁的空边。
        buildings
            .chain(owned.flat_map(|e| map.edges[e].ends))
            .any(|v| {
                map.nodes[v]
                    .edges
                    .iter()
                    .any(|&e| self.routes[e].is_none() && self.can_place_route(p, e, ship))
            })
    }

    fn pirate_destination(&self, p: usize, t: usize) -> bool {
        if matches!(self.scenario, 0 | 7 | 8) || (self.scenario == 6 && !self.cloth_trader(p)) {
            return false;
        }
        match self.tiles[t].kind {
            SEA => true,
            // 外框上与可航行海岸相接的海域同样能封锁船只。
            FRAME => self.map().cells[t].edges.iter().any(|&e| {
                self.map().edges[e]
                    .tiles
                    .iter()
                    .any(|&i| i != t && (self.tiles[i].hidden || self.tiles[i].kind != FRAME))
            }),
            _ => false,
        }
    }

    fn steal_options(&self, out: &mut Vec<Act>) {
        let p = self.turn;
        for q in 0..self.players.len() {
            if q == p {
                continue;
            }
            let adjacent = self.scenario == 7
                || self.victim_tile.is_some_and(|t| {
                    let cell = &self.map().cells[t];
                    if self.victim_is_ship {
                        cell.edges
                            .iter()
                            .any(|&e| self.routes[e].is_some_and(|r| r.ship && r.owner == q))
                    } else {
                        cell.nodes
                            .iter()
                            .any(|&v| self.buildings[v].is_some_and(|b| b.owner == q))
                    }
                });
            if !adjacent {
                continue;
            }
            if self.total_hand(q) > 0 {
                out.push(Act::single("steal_resource", q));
            }
            if self.victim_is_ship && self.scenario == 6 && self.cloth(q) > 0 {
                out.push(Act::single("steal_cloth", q));
            }
        }
    }

    fn draft_options(&self, out: &mut Vec<Act>) {
        let p = self.actor;
        let cap = if self.players.len() >= 5 { 24 } else { 19 };
        for r in 0..5 {
            if self.trade.want[r] == 0 && self.players[p].hand[r] > self.trade.give[r] {
                out.push(Act::single("offer_give", r));
            }
            if self.trade.give[r] > 0 {
                out.push(Act::single("offer_remove_give", r));
            }
            if self.trade.give[r] == 0 && self.trade.want[r] < cap {
                out.push(Act::single("offer_want", r));
            }
            if self.trade.want[r] > 0 {
                out.push(Act::single("offer_remove_want", r));
            }
        }
        if self.trade.give.iter().any(|n| *n > 0)
            && self.trade.want.iter().any(|n| *n > 0)
            && self.can_pay(p, self.trade.give)
        {
            for q in 0..self.players.len() {
                if q != p && self.economy.counterparty.is_none_or(|fixed| fixed == q) {
                    out.push(Act::single("offer_send", q));
                }
            }
        }
        out.push(Act::plain("trade_cancel"));
    }

    fn produce(&mut self, total: u8) {
        let players = self.players.len();
        let mut demand = vec![[0u16; 5]; players];
        for (tile, hex) in self.tiles.iter().enumerate() {
            if self.robber == Some(tile)
                || hex.hidden
                || hex.kind > GOLD
                || (hex.number != total && hex.second != total)
            {
                continue;
            }
            for &site in &self.map().cells[tile].nodes {
                let Some(b) = self.buildings[site] else {
                    continue;
                };
                let count = 1 + u16::from(b.city);
                if hex.kind == GOLD {
                    self.pending_gold[b.owner] += count;
                } else {
                    demand[b.owner][usize::from(hex.kind)] += count;
                }
            }
        }
        for r in 0..5 {
            let required: u16 = demand.iter().map(|stock| stock[r]).sum();
            let claimants = demand.iter().filter(|stock| stock[r] != 0).count();
            // 多人争同一项短缺资源时无人领取；唯一领取者可以拿走余量。
            if required > self.bank[r] && claimants > 1 {
                continue;
            }
            for (p, stock) in demand.iter().enumerate() {
                if stock[r] > 0 {
                    self.gain(p, r, stock[r]);
                }
            }
        }
        self.tribes_roll(total);
    }

    fn start_dice_effects(&mut self) {
        self.actor = self.turn;
        let total = self.dice[0] + self.dice[1];
        if total == 7 {
            self.economy.discarded = [0; 5];
            for p in 0..self.players.len() {
                let count = self.total_hand(p);
                self.pending_discard[p] = if count > 7 { count / 2 } else { 0 };
            }
            self.next_discard();
        } else {
            self.stage = "build".into();
            self.produce(total);
        }
    }

    fn next_discard(&mut self) {
        if let Some(p) = self.clockwise_with(&self.pending_discard) {
            self.stage = "discard".into();
            self.actor = p;
            return;
        }
        // 全体选完才公开更新银行，其他席位无法从中途库存读出逐张弃牌的种类。
        for (stock, discarded) in self.bank.iter_mut().zip(&mut self.economy.discarded) {
            *stock += std::mem::take(discarded);
        }
        self.actor = self.turn;
        self.victim_tile = None;
        self.victim_is_ship = false;
        if self.scenario == 7 {
            self.start_steal();
        } else {
            self.stage = "hazard".into();
        }
    }

    fn clockwise_with(&self, remaining: &[u16]) -> Option<usize> {
        (0..remaining.len())
            .map(|offset| (self.turn + offset) % remaining.len())
            .find(|&p| remaining[p] > 0)
    }

    fn start_steal(&mut self) {
        let mut options = vec![];
        self.steal_options(&mut options);
        if options.is_empty() {
            self.home_stage();
        } else {
            self.stage = "steal".into();
        }
    }

    fn random_steal(&mut self, p: usize, q: usize, rng: &mut impl PluginRng) {
        let mut index = rng.gen_range_usize(0..usize::from(self.total_hand(q)));
        for (r, name) in RES.iter().enumerate() {
            let held = usize::from(self.players[q].hand[r]);
            if index < held {
                self.players[q].hand[r] -= 1;
                self.players[p].hand[r] += 1;
                self.note(
                    p,
                    format!("从{}抽到一张{name}。", self.seats[q].display_name),
                );
                self.note(
                    q,
                    format!("{}抽走了你的一张{name}。", self.seats[p].display_name),
                );
                break;
            }
            index -= held;
        }
    }

    /// 在任意动作后处理金田、探索或舰队防御奖励，并恢复被中断的行动席。
    pub fn handle_gold(&mut self) {
        if self.outcome.is_some() {
            return;
        }
        loop {
            if self.bank.iter().all(|&n| n == 0) {
                self.pending_gold.fill(0);
            }
            if let Some(next) = self.clockwise_with(&self.pending_gold) {
                if self.stage != "gold" {
                    self.economy.gold_resume = Some((
                        std::mem::replace(&mut self.stage, "gold".into()),
                        self.actor,
                    ));
                }
                self.actor = next;
                return;
            }
            if self.stage == "gold" {
                if let Some((stage, actor)) = self.economy.gold_resume.take() {
                    self.stage = stage;
                    self.actor = actor;
                } else {
                    self.home_stage();
                }
            }
            if self.stage != "fleet_yield" {
                return;
            }
            // 舰队防御者先选牌，随后才统计“七点”的手牌或计算普通生产。
            self.start_dice_effects();
        }
    }

    /// 先完成奖励及中断恢复，再推进只能放弃的特别建造窗口。
    pub fn interrupt_gold(&mut self) {
        self.handle_gold();
        self.skip_empty_builders();
    }

    fn has_special_build_choice(&self) -> bool {
        let p = self.actor;
        if !self.deck.is_empty() && self.can_pay(p, DEV_COST) {
            return true;
        }
        let settle = self.can_pay(p, SETTLE);
        let upgrade = self.can_pay(p, CITY);
        if settle || upgrade {
            let (settlement_limit, city_limit) = self.building_limits();
            let (mut towns, mut cities) = (0, 0);
            for b in self.buildings.iter().flatten().filter(|b| b.owner == p) {
                if b.city {
                    cities += 1;
                } else {
                    towns += 1;
                }
            }
            if upgrade && towns > 0 && cities < city_limit {
                return true;
            }
            if settle && towns + self.reserved_settlements(p) < settlement_limit {
                let map = self.map();
                let connected = self
                    .routes
                    .iter()
                    .enumerate()
                    .filter_map(|(e, r)| r.is_some_and(|r| r.owner == p).then_some(e));
                if connected
                    .flat_map(|e| map.edges[e].ends)
                    .any(|v| self.can_settle(p, v, false))
                {
                    return true;
                }
            }
        }
        if (self.can_pay(p, ROAD) && self.has_route_site(p, false))
            || (self.can_pay(p, SHIP) && self.has_route_site(p, true))
        {
            return true;
        }
        // 认领奇观本身不耗资源，须保留满足前置条件者。赠港或攻堡是否可用由各剧本裁定。
        let mut scenario_actions = vec![];
        match self.scenario {
            5 => self.tribes_actions(&mut scenario_actions),
            7 => self.fortress_actions(&mut scenario_actions),
            8 => self.wonders_actions(&mut scenario_actions),
            _ => {}
        }
        !scenario_actions.is_empty()
    }

    fn skip_empty_builders(&mut self) {
        if !self.special_build || self.stage != "build" || self.players.len() < 5 {
            return;
        }
        // 布匹耗尽可在特别建设中即时终局，必须在转交下一位普通回合之前结算。
        if self.scenario == 6 {
            self.check_end();
        }
        while self.special_build && self.outcome.is_none() && !self.has_special_build_choice() {
            self.advance_turn_window();
        }
    }

    /// 结算一席的建造窗口，轮到下一主回合席时解锁其之前购买的发展牌。
    pub fn end_turn(&mut self) {
        self.advance_turn_window();
        self.skip_empty_builders();
    }

    fn advance_turn_window(&mut self) {
        if self.outcome.is_some() {
            return;
        }
        let n = self.players.len();
        if n >= 5 {
            let next_builder = (self.actor + 1) % n;
            if next_builder != self.turn {
                self.special_build = true;
                self.actor = next_builder;
                self.stage = "build".into();
                return;
            }
        }
        self.turn = (self.turn + 1) % n;
        self.actor = self.turn;
        if self.turn == self.first {
            self.round += 1;
        }
        self.special_build = false;
        self.played = false;
        self.rolled = false;
        self.dice = [0; 2];
        self.free_routes = 0;
        self.victim_tile = None;
        self.victim_is_ship = false;
        self.built_ships.clear();
        self.moved_ship = false;
        self.move_from = None;
        self.stage = "roll".into();
        let player = &mut self.players[self.turn];
        for (held, fresh) in player.dev.iter_mut().zip(&mut player.fresh) {
            *held += std::mem::take(fresh);
        }
    }

    fn play_dev(&mut self, p: usize, kind: usize) {
        self.players[p].dev[kind] -= 1;
        self.played = true;
    }

    fn close_trade(&mut self) {
        self.trade = Trade::default();
        self.economy.counterparty = None;
        self.home_stage();
    }

    fn offer_changed(&mut self) {
        self.summary = format!("{}正在调整交易报价。", self.seats[self.actor].display_name);
    }

    /// 执行已由合法动作列表验证的经济操作。抽牌和偷牌的具体类型写入个人收据。
    pub fn apply_economy(&mut self, a: Act, rng: &mut impl PluginRng) -> bool {
        let Act(kind, i, j) = a;
        let p = self.actor;
        match kind {
            "roll" => {
                self.dice = [
                    rng.gen_range_usize(1..7) as u8,
                    rng.gen_range_usize(1..7) as u8,
                ];
                self.rolled = true;
                self.stage = "fleet_yield".into();
                self.fortress_roll(self.dice, rng);
                self.summary = format!(
                    "{}掷出 {} + {}。",
                    self.seats[p].display_name, self.dice[0], self.dice[1]
                );
            }
            "discard" => {
                self.players[p].hand[i] -= 1;
                self.economy.discarded[i] += 1;
                self.pending_discard[p] -= 1;
                self.summary = format!("{}弃置一张资源。", self.seats[p].display_name);
                self.next_discard();
            }
            "move_robber" | "move_pirate" => {
                self.victim_tile = Some(i);
                self.victim_is_ship = kind == "move_pirate";
                if self.victim_is_ship {
                    self.pirate = Some(i);
                } else {
                    self.robber = Some(i);
                }
                self.start_steal();
            }
            "steal_resource" | "steal_cloth" => {
                if kind == "steal_resource" {
                    self.random_steal(p, i, rng);
                } else {
                    self.transfer_cloth(i, p);
                }
                let item = if kind == "steal_resource" {
                    "一张资源"
                } else {
                    "一匹布"
                };
                self.summary = format!(
                    "{}从{}处取走{item}。",
                    self.seats[p].display_name, self.seats[i].display_name
                );
                self.home_stage();
            }
            "choose_gold" => {
                self.gain(p, i, 1);
                self.pending_gold[p] -= 1;
            }
            "buy_dev" => {
                self.pay(p, DEV_COST);
                self.draw_dev(p);
            }
            "knight" => {
                self.play_dev(p, 0);
                self.players[p].knights += 1;
                if self.scenario == 7 {
                    self.upgrade_warship(p);
                } else {
                    let counts: Vec<_> = self.players.iter().map(|seat| seat.knights).collect();
                    self.award_army = award(&counts, self.award_army, 3);
                    self.victim_tile = None;
                    self.victim_is_ship = false;
                    self.stage = "hazard".into();
                }
            }
            "road_building" => {
                self.play_dev(p, 1);
                self.free_routes = 2;
                self.stage = "free_route".into();
            }
            "plenty" => {
                self.play_dev(p, 2);
                self.economy.plenty_left = 2;
                self.stage = "plenty".into();
            }
            "choose_plenty" => {
                self.gain(p, i, 1);
                self.economy.plenty_left -= 1;
                if self.economy.plenty_left == 0 || self.bank.iter().all(|&n| n == 0) {
                    self.economy.plenty_left = 0;
                    self.home_stage();
                }
            }
            "monopoly" => {
                self.play_dev(p, 3);
                let mut acquired = 0;
                for (q, seat) in self.players.iter_mut().enumerate() {
                    if q != p {
                        acquired += std::mem::take(&mut seat.hand[i]);
                    }
                }
                self.players[p].hand[i] += acquired;
                self.summary = format!(
                    "{}用垄断获得 {} 张{}。",
                    self.seats[p].display_name, acquired, RES[i]
                );
            }
            "bank_trade" => {
                let mut cost = [0; 5];
                cost[i] = self.bank_rates(p)[i];
                self.pay(p, cost);
                self.gain(p, j, 1);
            }
            "open_trade" => {
                self.trade = Trade::default();
                self.economy.proposer = p;
                self.economy.counterparty = None;
                self.stage = "trade_draft".into();
            }
            "offer_give" => {
                self.trade.give[i] += 1;
                self.offer_changed();
            }
            "offer_want" => {
                self.trade.want[i] += 1;
                self.offer_changed();
            }
            "offer_remove_give" => {
                self.trade.give[i] -= 1;
                self.offer_changed();
            }
            "offer_remove_want" => {
                self.trade.want[i] -= 1;
                self.offer_changed();
            }
            "offer_send" => {
                self.trade.recipient = i;
                self.actor = i;
                self.stage = "trade_reply".into();
                self.summary = format!(
                    "{}向{}发送了交易报价。",
                    self.seats[p].display_name, self.seats[i].display_name
                );
            }
            "trade_counter" => {
                let original = self.economy.proposer;
                std::mem::swap(&mut self.trade.give, &mut self.trade.want);
                for (r, give) in self.trade.give.iter_mut().enumerate() {
                    *give = (*give).min(self.players[p].hand[r]);
                }
                self.economy.proposer = p;
                self.economy.counterparty = Some(original);
                self.stage = "trade_draft".into();
            }
            "trade_accept" => {
                let proposer = self.economy.proposer;
                for r in 0..5 {
                    let give = self.trade.give[r];
                    let want = self.trade.want[r];
                    self.players[proposer].hand[r] = self.players[proposer].hand[r] - give + want;
                    self.players[p].hand[r] = self.players[p].hand[r] - want + give;
                }
                self.close_trade();
            }
            "trade_reject" | "trade_cancel" => self.close_trade(),
            // 统一的动作收尾会先结清临时奖励，再筛选此轮还有哪些席位可特别建造。
            "end_turn" | "finish_special" => self.advance_turn_window(),
            _ => return false,
        }
        true
    }

    /// 为牌桌动作栏提供中文动作名。
    pub fn economy_verb(&self, code: &str) -> Option<&'static str> {
        economy_action_label(code)
    }

    /// 返回只在本动作候选列表中展示的资源、席位、地格等目标。
    pub fn economy_choice(&self, a: Act) -> Option<String> {
        let Act(kind, i, j) = a;
        let action = economy_action_label(kind)?;
        Some(match kind {
            "discard" | "choose_gold" | "choose_plenty" | "monopoly" | "offer_give"
            | "offer_want" | "offer_remove_give" | "offer_remove_want" => {
                format!("{action} · {}", RES[i])
            }
            "move_robber" | "move_pirate" => {
                format!("{action} · {}（地块 {}）", self.tile_name(i), i + 1)
            }
            "steal_resource" | "steal_cloth" | "offer_send" => {
                format!("{action} · {}", self.seats[i].display_name)
            }
            "bank_trade" => format!(
                "{} 张{}换 1 张{}",
                self.bank_rates(self.actor)[i],
                RES[i],
                RES[j]
            ),
            _ => return None,
        })
    }

    /// 统一输出动作整句；无目标的操作同样有明确中文名称。
    pub fn economy_title(&self, a: Act) -> Option<String> {
        self.economy_choice(a)
            .or_else(|| economy_action_label(a.0).map(str::to_owned))
    }

    /// 公开交易仅显示参与席，报价明细由两席各自的裁剪投影携带。
    pub fn economy_public(&self) -> Value {
        let offered = (self.stage == "trade_reply").then(|| {
            json!({
                "from": self.economy.proposer, "to": self.trade.recipient
            })
        });
        json!({"trade": offered})
    }

    /// 导出该席的交易条款、剩余选择、可用港口和最近私密收据。
    pub fn economy_private(&self, p: usize) -> Value {
        let visible_draft = self.stage == "trade_draft" && self.actor == p;
        let visible_offer = self.stage == "trade_reply"
            && (self.economy.proposer == p || self.trade.recipient == p);
        let trade = (visible_draft || visible_offer).then(|| json!({
            "from": self.economy.proposer,
            "to": if visible_offer { Some(self.trade.recipient) } else { self.economy.counterparty },
            "give": self.trade.give, "want": self.trade.want,
        }));
        json!({
            "trade": trade, "discard_left": self.pending_discard[p], "gold_left": self.pending_gold[p],
            "plenty_left": if self.stage == "plenty" && p == self.actor { self.economy.plenty_left } else { 0 },
            "bank_rates": self.bank_rates(p), "receipt": self.economy.receipts.get(p).and_then(Option::as_ref),
        })
    }
}

#[cfg(test)]
#[path = "economy_tests.rs"]
mod tests;
