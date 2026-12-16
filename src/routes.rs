//! 建筑间距、海陆连接、开放航路与最长商路的权威裁决。

use crate::{
    map::{DESERT, FRAME, SEA, SKULL},
    state::*,
};
use plugin_sdk::PluginRng;

/// 道路费用，依次为木、砖、羊、麦、矿。
pub const ROAD: [u16; 5] = [1, 1, 0, 0, 0];
/// 造船费用，一木一羊。
pub const SHIP: [u16; 5] = [1, 0, 1, 0, 0];
/// 新村庄费用，木、砖、羊、麦各一张。
pub const SETTLE: [u16; 5] = [1, 1, 1, 1, 0];
/// 城市升级费用，两麦三矿。
pub const CITY: [u16; 5] = [0, 0, 0, 2, 3];

impl Board {
    /// 原存档的双人基础版缩减实体棋子，返回每席的村庄和城市库存上限。
    pub(crate) fn building_limits(&self) -> (usize, usize) {
        if self.scenario == 0 && self.players.len() == 2 {
            (4, 3)
        } else {
            (5, 4)
        }
    }

    fn distance_clear(&self, v: usize) -> bool {
        self.buildings[v].is_none()
            && self.map().nodes[v]
                .edges
                .iter()
                .all(|&e| self.buildings[self.map().other(e, v)].is_none())
    }
    /// 验证间距、剧本禁建区和本席的路线连接。
    pub fn can_settle(&self, p: usize, v: usize, setup: bool) -> bool {
        if !self.site_land(v) || !self.distance_clear(v) || !self.scenario_site(p, v, setup) {
            return false;
        }
        if setup {
            return self.map().nodes[v].edges.iter().any(|&e| {
                self.route_at(p, e, false, Some(v), None)
                    || self.route_at(p, e, true, Some(v), None)
            });
        }
        self.map().nodes[v]
            .edges
            .iter()
            .any(|&e| self.routes[e].is_some_and(|r| r.owner == p))
    }
    fn route_at(
        &self,
        p: usize,
        e: usize,
        ship: bool,
        anchor: Option<usize>,
        skip: Option<usize>,
    ) -> bool {
        if self.routes[e].is_some() || !self.scenario_edge(p, e, ship) {
            return false;
        }
        let edge = &self.map().edges[e];
        if ship {
            if self.scenario == 0
                || self
                    .pirate
                    .is_some_and(|t| self.scenario != 7 && edge.tiles.contains(&t))
            {
                return false;
            }
            // 外框只代表邻接海岸的海水，不能沿两段外框对接的位置或版图外沿航行。
            if edge.tiles.len() != 2
                || !edge.tiles.iter().any(|&i| {
                    let t = self.tiles[i];
                    !t.hidden && matches!(t.kind, SEA | SKULL | FRAME)
                })
                || edge.tiles.iter().all(|&i| self.tiles[i].kind == FRAME)
            {
                return false;
            }
        } else if !edge
            .tiles
            .iter()
            .any(|&i| !self.tiles[i].hidden && self.tiles[i].kind <= DESERT)
        {
            return false;
        }
        if let Some(v) = anchor {
            return edge.ends.contains(&v);
        }
        edge.ends.iter().any(|&v| {
            if let Some(b) = self.buildings[v] {
                return b.owner == p;
            }
            self.map().nodes[v].edges.iter().any(|&f| {
                Some(f) != skip && self.routes[f].is_some_and(|r| r.owner == p && r.ship == ship)
            })
        })
    }
    /// 验证普通建造阶段新路线的地形、海盗封锁和连接关系。
    pub fn can_place_route(&self, p: usize, e: usize, ship: bool) -> bool {
        self.route_at(p, e, ship, None, None)
    }
    fn can_lift(&self, p: usize, e: usize) -> bool {
        if self.scenario == 7
            || self.moved_ship
            || self.built_ships.contains(&e)
            || !self.routes[e].is_some_and(|r| r.owner == p && r.ship)
        {
            return false;
        }
        let map = self.map();
        let edge = &map.edges[e];
        if self.pirate.is_some_and(|t| edge.tiles.contains(&t)) {
            return false;
        }
        edge.ends.iter().any(|&v| {
            !self.buildings[v].is_some_and(|b| b.owner == p)
                && !self.village_end(p, v)
                && map.nodes[v]
                    .edges
                    .iter()
                    .all(|&f| f == e || !self.routes[f].is_some_and(|r| r.owner == p && r.ship))
        })
    }
    /// 只枚举当前阶段、材料和实体棋子库存允许的建造或移船动作。
    pub fn geometry_options(&self, out: &mut Vec<Act>) {
        let p = self.actor;
        let stage = self.stage.as_str();
        let setup = stage == "setup_site";
        let build = stage == "build";
        let free = stage == "free_route";
        let initial = stage == "setup_route";
        if stage == "move_ship_dest" {
            for e in 0..self.routes.len() {
                if self.route_at(p, e, true, None, self.move_from) {
                    out.push(Act::single("move_ship", e));
                }
            }
            out.push(Act::plain("cancel_move"));
            return;
        }
        if setup || build {
            let towns = self
                .buildings
                .iter()
                .flatten()
                .filter(|b| b.owner == p && !b.city)
                .count();
            let (settlement_limit, city_limit) = self.building_limits();
            // 海盗堡垒使用该席的一枚村庄棋子，直到收复为止。
            if towns + self.reserved_settlements(p) < settlement_limit
                && (setup || self.can_pay(p, SETTLE))
            {
                for v in 0..self.buildings.len() {
                    if self.can_settle(p, v, setup) {
                        out.push(Act::single("settlement", v));
                    }
                }
            }
            if build
                && self.can_pay(p, CITY)
                && self
                    .buildings
                    .iter()
                    .flatten()
                    .filter(|b| b.owner == p && b.city)
                    .count()
                    < city_limit
            {
                for (v, b) in self.buildings.iter().enumerate() {
                    if b.is_some_and(|b| b.owner == p && !b.city) {
                        out.push(Act::single("city", v));
                    }
                }
            }
        }
        if !(build || initial || free) {
            return;
        }
        let anchor = if initial { self.anchor } else { None };
        for (ship, name, cost) in [(false, "road", ROAD), (true, "ship", SHIP)] {
            if ship && self.scenario == 0 {
                continue;
            }
            let held = self
                .routes
                .iter()
                .flatten()
                .filter(|r| r.owner == p && r.ship == ship)
                .count();
            let stock = if ship {
                15 - self.reserved_ships(p)
            } else {
                15
            };
            if held >= stock || (build && !self.can_pay(p, cost)) {
                continue;
            }
            for e in 0..self.routes.len() {
                if self.route_at(p, e, ship, anchor, None) {
                    out.push(Act::single(name, e));
                }
            }
        }
        if free {
            out.push(Act::plain("finish_free"));
        }
        if build && self.scenario != 0 && !self.special_build && !self.moved_ship {
            for e in 0..self.routes.len() {
                if self.can_lift(p, e)
                    && (0..self.routes.len()).any(|f| self.route_at(p, f, true, None, Some(e)))
                {
                    out.push(Act::single("lift_ship", e));
                }
            }
        }
    }
    fn discover(&mut self, p: usize, e: usize) {
        // 到达交点即翻开与该交点相邻的雾区。隐藏面的种类不参与路线合法性判断。
        for &v in &self.map().edges[e].ends {
            for &t in self.map().nodes[v].tiles {
                if !self.tiles[t].hidden {
                    continue;
                }
                self.tiles[t].hidden = false;
                let kind = self.tiles[t].kind;
                // 旧局把点数预先分给了地块；保留其原值，新局只有揭开产地时才取栈顶。
                if self.scenario == 3 && kind <= crate::map::GOLD && self.tiles[t].number == 0 {
                    self.tiles[t].number = self.map_tokens.pop().expect("迷雾产地缺少点数筹码");
                }
                if kind < 5 {
                    self.gain(p, kind as usize, 1);
                } else if kind == crate::map::GOLD {
                    self.pending_gold[p] += 1;
                }
            }
        }
    }
    fn visit_island(&mut self, p: usize, v: usize, setup: bool) {
        for &t in self.map().nodes[v].tiles {
            let region = self.tiles[t].region;
            if region == 0 || self.players[p].islands.contains(&region) {
                continue;
            }
            let first_foreign = self.players[p].bonus == 0;
            self.players[p].islands.push(region);
            if !setup {
                self.players[p].bonus += match self.scenario {
                    1 | 2 | 4 | 9 => 2,
                    8 if first_foreign => 1,
                    _ => 0,
                };
            }
        }
    }
    /// 结算棋子、费用、探索和受影响的最长商路。
    pub fn apply_geometry(&mut self, action: Act, rng: &mut impl PluginRng) -> bool {
        let Act(kind, i, _) = action;
        let p = self.actor;
        let initial = self.stage.starts_with("setup_");
        match kind {
            "settlement" => {
                if !initial {
                    self.pay(p, SETTLE);
                }
                self.buildings[i] = Some(Building {
                    owner: p,
                    city: false,
                });
                self.visit_island(p, i, initial);
                if initial {
                    self.setup_after_site(i);
                }
            }
            "city" => {
                self.pay(p, CITY);
                self.buildings[i] = Some(Building {
                    owner: p,
                    city: true,
                });
            }
            "road" | "ship" | "move_ship" => {
                let ship = kind != "road";
                let moving = kind == "move_ship";
                let free = self.stage == "free_route";
                if moving {
                    let old = self.move_from.take().unwrap();
                    self.routes[old] = None;
                    self.moved_ship = true;
                    self.home_stage();
                } else if !initial && !free {
                    self.pay(p, if ship { SHIP } else { ROAD });
                }
                self.routes[i] = Some(Route {
                    owner: p,
                    ship,
                    warship: false,
                });
                if ship {
                    self.built_ships.push(i);
                }
                self.discover(p, i);
                if initial {
                    self.setup_after_route();
                }
                if free {
                    self.free_routes -= 1;
                    if self.free_routes == 0 {
                        self.home_stage();
                    }
                }
                if ship {
                    self.ship_arrived(p, i, rng);
                }
            }
            "lift_ship" => {
                self.move_from = Some(i);
                self.stage = "move_ship_dest".into();
                return true;
            }
            "cancel_move" => {
                self.move_from = None;
                self.home_stage();
                return true;
            }
            "finish_free" => {
                self.free_routes = 0;
                self.home_stage();
                return true;
            }
            _ => return false,
        }
        if kind != "city" {
            let mut changed = 1u8 << p;
            if kind == "settlement" {
                // 新村庄可以连接本席的海陆商路，也可能切断穿过交点的其他席位。
                for &e in self.map().nodes[i].edges {
                    if let Some(route) = self.routes[e] {
                        changed |= 1 << route.owner;
                    }
                }
            }
            self.update_lengths(changed);
        }
        true
    }
    /// 重算所有席位的商路，用于战败退船、收复堡垒等涉及多枚棋子的结算。
    pub fn refresh_lengths(&mut self) {
        self.update_lengths(u8::MAX);
    }
    fn update_lengths(&mut self, changed: u8) {
        for p in 0..self.players.len() {
            if changed & (1 << p) != 0 {
                self.lengths[p] = self.longest(p);
            }
        }
        if matches!(self.scenario, 6 | 7) {
            self.award_road = None;
        } else {
            self.award_road = award(&self.lengths, self.award_road, 5);
        }
    }
    fn longest(&self, p: usize) -> u8 {
        let edges: Vec<_> = self
            .routes
            .iter()
            .enumerate()
            .filter_map(|(i, r)| r.is_some_and(|r| r.owner == p).then_some(i))
            .collect();
        if edges.is_empty() {
            return 0;
        }
        let mut used = vec![false; self.routes.len()];
        let mut best = 0;
        for &e in &edges {
            used[e] = true;
            for &v in &self.map().edges[e].ends {
                best = best.max(1 + self.longest_from(p, v, e, &mut used));
                if best as usize == edges.len() {
                    return best;
                }
            }
            used[e] = false;
        }
        best
    }
    fn longest_from(&self, p: usize, v: usize, prev: usize, used: &mut [bool]) -> u8 {
        let building = self.buildings[v];
        if building.is_some_and(|b| b.owner != p) {
            return 0;
        }
        let was_ship = self.routes[prev].unwrap().ship;
        let mut best = 0;
        for &e in self.map().nodes[v].edges {
            if used[e]
                || !self.routes[e]
                    .is_some_and(|r| r.owner == p && (r.ship == was_ship || building.is_some()))
            {
                continue;
            }
            used[e] = true;
            best = best.max(1 + self.longest_from(p, self.map().other(e, v), e, used));
            used[e] = false;
        }
        best
    }
}

/// 达到门槛且独占领先者获奖，原持有者在并列领先时保留奖牌。
pub fn award(scores: &[u8], old: Option<usize>, minimum: u8) -> Option<usize> {
    let best = *scores.iter().max()?;
    if best < minimum {
        return None;
    }
    if old.is_some_and(|p| scores[p] == best) {
        return old;
    }
    let mut tied = (0..scores.len()).filter(|&p| scores[p] == best);
    let p = tied.next()?;
    tied.next().is_none().then_some(p)
}
