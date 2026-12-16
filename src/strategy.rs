//! 离线玩家与超时兜底。只使用桌面公开信息和行动席的库存，所有建议都来自当前合法动作。

use crate::{
    map::{DESERT, FRAME, GOLD},
    routes::{CITY, ROAD, SETTLE, SHIP},
    state::{Act, Board},
};
use plugin_sdk::abi::GameAction;
use std::{cmp::Reverse, collections::VecDeque};

const BUY: [u16; 5] = [0, 0, 1, 1, 1];
const PIPS: [i32; 13] = [0, 0, 1, 2, 3, 4, 5, 0, 5, 4, 3, 2, 1];

struct Outlook {
    site: Vec<i32>,
    // 道路与船各沿一种交通方式反向寻找可用交点，避免反复绕已有村庄铺路。
    distance: [Vec<u16>; 2],
    objectives: Vec<[u16; 5]>,
    rates: [u16; 5],
    can_settle_now: bool,
    income: [i32; 5],
}

impl Board {
    fn production(&self, p: usize) -> [i32; 5] {
        let mut income = [0; 5];
        for (v, b) in self.buildings.iter().enumerate() {
            if let Some(b) = b.filter(|b| b.owner == p) {
                for &i in self.map().nodes[v].tiles {
                    let tile = self.tiles[i];
                    if tile.hidden || tile.kind >= 5 {
                        continue;
                    }
                    income[tile.kind as usize] += (1 + i32::from(b.city))
                        * (PIPS[tile.number as usize] + PIPS[tile.second as usize]);
                }
            }
        }
        income
    }

    fn site_quality(&self, p: usize, v: usize, income: &[i32; 5]) -> i32 {
        let mut value = 0;
        let mut represented = 0u8;
        let mut foreign = false;
        let mut hidden = 0;
        for &i in self.map().nodes[v].tiles {
            let t = self.tiles[i];
            if t.hidden {
                hidden += 1;
                continue;
            }
            if t.kind > GOLD {
                continue;
            }
            let weight = if t.kind == GOLD {
                23
            } else {
                let kind = t.kind as usize;
                represented |= 1 << kind;
                [12, 12, 12, 15, 17][kind] + 10 / (1 + income[kind])
            };
            value += (PIPS[t.number as usize] + PIPS[t.second as usize]) * weight;
            foreign |= t.region != 0 && !self.players[p].islands.contains(&t.region);
        }
        value += represented.count_ones() as i32 * 9 + hidden * 17;
        if !self.stage.starts_with("setup") && foreign && matches!(self.scenario, 1 | 2 | 4 | 8 | 9)
        {
            value += 150;
        }
        if self.map().nodes[v]
            .edges
            .iter()
            .any(|&e| self.ports[e].is_some())
        {
            value += 38;
        }
        value
    }

    fn outlook(&self, options: &[Act]) -> Outlook {
        let p = self.actor;
        let map = self.map();
        let income = self.production(p);
        let mut ctx = Outlook {
            site: vec![],
            distance: [vec![], vec![]],
            objectives: vec![],
            rates: self.bank_rates(p),
            can_settle_now: false,
            income,
        };
        if self.tiles.is_empty() {
            return ctx;
        }
        let growing = matches!(
            self.stage.as_str(),
            "setup_site" | "setup_route" | "build" | "free_route" | "gold" | "plenty" | "discard"
        );
        if !growing {
            return ctx;
        }
        let wants_route = options
            .iter()
            .any(|a| matches!(a.0, "road" | "ship" | "move_ship"));
        let towns = self
            .buildings
            .iter()
            .flatten()
            .filter(|b| b.owner == p && !b.city)
            .count();
        let cities = self
            .buildings
            .iter()
            .flatten()
            .filter(|b| b.owner == p && b.city)
            .count();
        let (settlement_limit, city_limit) = self.building_limits();
        let has_piece = towns + self.reserved_settlements(p) < settlement_limit;
        ctx.site = (0..self.buildings.len())
            .map(|v| self.site_quality(p, v, &income))
            .collect();
        let mut vacant = vec![false; self.buildings.len()];
        for (v, node) in map.nodes.iter().enumerate() {
            if !self.site_land(v)
                || self.buildings[v].is_some()
                || node
                    .edges
                    .iter()
                    .any(|&e| self.buildings[map.other(e, v)].is_some())
            {
                continue;
            }
            vacant[v] = self.scenario_site(p, v, false);
            if has_piece
                && vacant[v]
                && node
                    .edges
                    .iter()
                    .any(|&e| self.routes[e].is_some_and(|r| r.owner == p))
            {
                ctx.can_settle_now = true;
            }
        }
        if let Some(cost) = self.wonder_cost(p) {
            ctx.objectives.push(cost);
        }
        if self.scenario == 7 && !self.fortress_captured(p) {
            if self.warship_strength(p) < 5
                && !self.deck.is_empty()
                && self.players[p].dev[0] + self.players[p].fresh[0] == 0
            {
                ctx.objectives.push(BUY);
            }
            if self
                .routes
                .iter()
                .flatten()
                .filter(|r| r.ship && r.owner == p)
                .count()
                < 10
            {
                ctx.objectives.push(SHIP);
            }
        }
        if ctx.can_settle_now {
            ctx.objectives.push(SETTLE);
        }
        if towns > 0 && cities < city_limit {
            ctx.objectives.push(CITY);
        }
        if !self.deck.is_empty() {
            ctx.objectives.push(BUY);
        }
        if has_piece && !ctx.can_settle_now {
            ctx.objectives.push(ROAD);
        }
        if !wants_route {
            return ctx;
        }
        for medium in 0..=usize::from(self.scenario != 0) {
            let ship = medium == 1;
            let mut dist = vec![u16::MAX; map.nodes.len()];
            let mut queue = VecDeque::new();
            for (v, free) in vacant.iter().enumerate() {
                if *free {
                    dist[v] = 0;
                    queue.push_back(v);
                }
            }
            // 造船可前往无陆地建造权的布匹村或礼物海岸。
            if ship && matches!(self.scenario, 5 | 6) {
                let special = self.tribes_public();
                for mark in special["marks"].as_array().into_iter().flatten() {
                    let Some(i) = mark["id"].as_u64().map(|i| i as usize) else {
                        continue;
                    };
                    if mark["at"] == "node"
                        && !self.village_end(p, i)
                        && mark["stock"].as_u64().unwrap_or(0) > 0
                    {
                        dist[i] = 0;
                        ctx.site[i] += 280;
                        queue.push_back(i);
                    }
                    if mark["at"] == "edge" {
                        for &v in &map.edges[i].ends {
                            dist[v] = 0;
                            ctx.site[v] += 170;
                            queue.push_back(v);
                        }
                    }
                }
            }
            while let Some(v) = queue.pop_front() {
                if self.buildings[v].is_some_and(|b| b.owner != p) {
                    continue;
                }
                for &e in map.nodes[v].edges {
                    let next = map.other(e, v);
                    if dist[next] <= dist[v] + 1 || self.routes[e].is_some() {
                        continue;
                    }
                    let tiles = map.edges[e].tiles;
                    let possible = if ship {
                        tiles.len() == 2
                            && tiles.iter().any(|&i| {
                                !self.tiles[i].hidden && matches!(self.tiles[i].kind, 7..=9)
                            })
                            && tiles
                                .iter()
                                .any(|&i| self.tiles[i].hidden || self.tiles[i].kind != FRAME)
                    } else {
                        tiles
                            .iter()
                            .any(|&i| !self.tiles[i].hidden && self.tiles[i].kind <= DESERT)
                    };
                    if possible {
                        dist[next] = dist[v] + 1;
                        queue.push_back(next);
                    }
                }
            }
            ctx.distance[medium] = dist;
        }
        ctx
    }

    fn route_value(&self, a: Act, ctx: &Outlook) -> i32 {
        let p = self.actor;
        let ship = a.0 == "ship";
        if ship && self.scenario == 7 {
            return 6300;
        }
        let ends = self.map().edges[a.1].ends;
        let mut best = -600;
        for &v in &ends {
            // 铺向既有道路或已占地块无法开辟新的村址。
            if self.buildings[v].is_some()
                || self.map().nodes[v]
                    .edges
                    .iter()
                    .any(|&e| self.routes[e].is_some_and(|r| r.owner == p && r.ship == ship))
            {
                continue;
            }
            let d = ctx.distance[ship as usize][v];
            if d == u16::MAX {
                continue;
            }
            best = best.max((ctx.site[v] / 4).min(160) - i32::from(d) * 105);
        }
        let mut value = 2600 + best;
        if self.scenario == 3
            && ends.iter().any(|&v| {
                self.map().nodes[v]
                    .tiles
                    .iter()
                    .any(|&i| self.tiles[i].hidden)
            })
        {
            value += 260;
        }
        if self.stage == "build" && ctx.can_settle_now {
            value -= 1800;
        }
        if self.stage == "build" && self.players[p].hand[0] <= 1 && ctx.can_settle_now {
            value -= 800;
        }
        if self.stage == "build" && self.lengths[p] >= 6 && best < 0 {
            value -= 1000;
        }
        value
    }

    fn resource_value(&self, kind: usize, ctx: &Outlook) -> i32 {
        let held = self.players[self.actor].hand;
        let mut value = 36 - 9 * i32::from(held[kind].min(7)) - ctx.income[kind].min(16);
        for (i, cost) in ctx.objectives.iter().enumerate() {
            if held[kind] >= cost[kind] {
                continue;
            }
            let missing: u16 = (0..5).map(|r| cost[r].saturating_sub(held[r])).sum();
            value += ((55 - i as i32 * 7).max(12)) / i32::from(missing.max(1));
        }
        value
    }
    fn desirability(&self, a: Act, ctx: &Outlook) -> i32 {
        let p = self.actor;
        let Act(k, i, j) = a;
        match k {
            "scenario" => 1100 - i as i32,
            "start_port" => 1000,
            "roll" => 6000,
            "settlement" => 7300 + ctx.site[i],
            "city" => 7200 + ctx.site[i],
            "wonder_claim" => 9000,
            "wonder_stage" => 9400,
            "fortress_assault" => {
                if self.warship_strength(p) >= 4
                    || (self.warship_strength(p) >= 2 && self.deck.len() < 3)
                {
                    8800
                } else {
                    500
                }
            }
            "road" | "ship" => self.route_value(a, ctx),
            "buy_dev" => {
                if self.scenario == 7
                    && self.warship_strength(p) < 5
                    && self.players[p].fresh[0] + self.players[p].dev[0] == 0
                {
                    6600
                } else {
                    3250
                }
            }
            "knight" => {
                if self.scenario == 7
                    || self.robber.is_some_and(|t| {
                        self.map().cells[t]
                            .nodes
                            .iter()
                            .any(|&v| self.buildings[v].is_some_and(|b| b.owner == p))
                    })
                {
                    8500
                } else {
                    5900
                }
            }
            "road_building" => 8100,
            "plenty" => 7900,
            "monopoly" => {
                // 总发行量减银行库存与本人持有量，即对手合计；无需读取任何对手手牌。
                let supply = if self.players.len() >= 5 { 24 } else { 19 };
                6200 + 20 * (supply - i32::from(self.bank[i]) - i32::from(self.players[p].hand[i]))
            }
            "move_robber" | "move_pirate" => {
                let tile = self.tiles[i];
                let mut score = 0;
                for &v in &self.map().cells[i].nodes {
                    if let Some(b) = self.buildings[v] {
                        let weight = if b.owner == p { -4 } else { 1 };
                        score +=
                            weight * (1 + i32::from(b.city)) * (PIPS[tile.number as usize] + 2);
                    }
                }
                if k == "move_pirate" {
                    for &e in &self.map().cells[i].edges {
                        if let Some(r) = self.routes[e] {
                            if r.ship {
                                score += if r.owner == p { -9 } else { 3 };
                            }
                        }
                    }
                }
                4000 + score
            }
            "steal_cloth" => 5000,
            "steal_resource" => {
                4000 + i32::from(self.public_points(i)) * 2 + i32::from(self.total_hand(i))
            }
            "choose_gold" | "choose_plenty" => 4000 + self.resource_value(i, ctx),
            "discard" => 4000 - self.resource_value(i, ctx),
            "bank_trade" => {
                let h = self.players[p].hand;
                let mut best = 0;
                for (priority, cost) in ctx.objectives.iter().enumerate() {
                    if h[i] < ctx.rates[i] + cost[i] || h[j] >= cost[j] {
                        continue;
                    }
                    let missing: u16 = (0..5).map(|r| cost[r].saturating_sub(h[r])).sum();
                    best = best.max(3000 + 230 / i32::from(missing.max(1)) - 45 * priority as i32);
                }
                if best == 0 {
                    return -200;
                }
                best + (i32::from(h[i]) - i32::from(ctx.rates[i])) * 3
                    + self.resource_value(j, ctx) / 5
            }
            "trade_accept" => {
                if self.trade.give.iter().sum::<u16>() >= self.trade.want.iter().sum() {
                    3000
                } else {
                    0
                }
            }
            "trade_reject" | "trade_cancel" => 2200,
            "gift_port" | "use_gift_port" => 4000,
            "end_turn" | "finish_special" => 1800,
            "finish_free" | "cancel_move" | "cancel_gift_port" => 50,
            "move_ship" => 500,
            _ => 0,
        }
    }
    /// 为客户端、离线策略和超时恢复提供同源顺序。
    pub fn ranked_options(&self) -> Vec<Act> {
        let mut opts = self.options();
        if opts.len() > 1 {
            let ctx = self.outlook(&opts);
            opts.sort_by_cached_key(|&a| Reverse(self.desirability(a, &ctx)));
        }
        opts
    }
    /// 只为当前行动席返回确定性的合法首选。
    pub fn fallback(&self, actor: &str) -> Option<GameAction> {
        if self.seats[self.actor].actor_id != actor {
            return None;
        }
        self.ranked_options().first().copied().map(Act::wire)
    }
}
