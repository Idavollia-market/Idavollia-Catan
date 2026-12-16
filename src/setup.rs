//! 依据 TTS 的布置表准备牌库、海港、地块与蛇形开局顺序。

use crate::{
    map::{self, DESERT, FRAME, GOLD, SEA},
    state::*,
};
use plugin_sdk::{PluginRng, abi::PlayerSeatView};

impl Board {
    /// 创建等待首席选择剧本的空棋盘。
    pub fn new(room_id: String, seats: Vec<PlayerSeatView>) -> Self {
        let n = seats.len();
        Self {
            room_id,
            seats,
            scenario: 0,
            target: 10,
            tiles: vec![],
            buildings: vec![],
            routes: vec![],
            ports: vec![],
            robber: None,
            pirate: None,
            players: vec![Player::default(); n],
            bank: [0; 5],
            deck: vec![],
            first: 0,
            map_tokens: vec![],
            resume: String::new(),
            move_from: None,
            turn: 0,
            actor: 0,
            round: 1,
            stage: "choose".into(),
            setup_count: 0,
            anchor: None,
            special_build: false,
            rolled: false,
            dice: [0; 2],
            played: false,
            built_ships: vec![],
            moved_ship: false,
            free_routes: 0,
            award_road: None,
            award_army: None,
            lengths: vec![0; n],
            pending_discard: vec![0; n],
            pending_gold: vec![0; n],
            trade: Trade::default(),
            victim_tile: None,
            victim_is_ship: false,
            economy: Default::default(),
            scenario_state: Default::default(),
            summary: "选择本局使用的基础版或航海家剧本。".into(),
            outcome: None,
        }
    }
    /// 从宿主随机流布置选中剧本并指定起始席。
    pub fn start(&mut self, scenario: u8, rng: &mut impl PluginRng) {
        let n = self.players.len();
        self.scenario = scenario;
        self.target = [10, 14, 13, 12, 14, 13, 14, 10, 10, 12][scenario as usize];
        let map = self.map();
        self.tiles = map
            .cells
            .iter()
            .map(|t| Hex {
                kind: t.kind,
                number: t.number,
                second: t.second,
                hidden: t.fog,
                region: 0,
            })
            .collect();
        self.buildings = vec![None; map.nodes.len()];
        self.routes = vec![None; map.edges.len()];
        self.ports = vec![None; map.edges.len()];
        let shuffled = scenario == 9 || (scenario == 0 && (n == 2 || n >= 5));
        let mix: Vec<_> = map
            .cells
            .iter()
            .enumerate()
            .filter(|(_, c)| c.fog || (shuffled && c.random))
            .map(|(i, _)| i)
            .collect();
        self.map_tokens.clear();
        let mut contents: Vec<_> = mix.iter().map(|&i| self.tiles[i]).collect();
        if scenario == 3 {
            // 原图表逐行记载了两堆组件。先取出点数，再分别洗地形与点数。
            for tile in &mut contents {
                if tile.number != 0 {
                    self.map_tokens.push(std::mem::take(&mut tile.number));
                }
            }
            rng.shuffle(&mut self.map_tokens);
        }
        rng.shuffle(&mut contents);
        for (&i, mut tile) in mix.iter().zip(contents) {
            tile.hidden = map.cells[i].fog;
            self.tiles[i] = tile;
        }
        if shuffled {
            self.space_red_numbers(rng);
        }
        self.robber = map.robber;
        if scenario == 0 && n >= 5 {
            self.robber = self.tiles.iter().position(|t| t.kind == DESERT);
        }
        self.pirate = map.pirate;
        self.assign_regions();
        let mut ports: Vec<_> = map.cells.iter().filter_map(|c| c.harbor).collect();
        if n == 2 {
            let mut supply = [0, 1, 2, 3, 4, 5, 5, 5, 5];
            rng.shuffle(&mut supply);
            for ((_, kind), new) in ports.iter_mut().zip(supply) {
                *kind = new;
            }
        }
        for (edge, kind) in ports {
            self.ports[edge] = Some(kind);
        }
        self.bank = [if n >= 5 { 24 } else { 19 }; 5];
        // 卡种依次是骑士、道路建设、丰收、垄断、胜利点；张数来自对应的 TTS 牌堆。
        let counts = match (scenario, n) {
            (7, 3) => [14, 2, 2, 2, 0],
            (7, 5..=6) => [25, 3, 3, 3, 0],
            (7, _) => [19, 2, 2, 2, 0],
            (_, 2) => [11, 1, 2, 1, 3],
            (_, 5..=6) => [20, 3, 3, 3, 5],
            _ => [14, 2, 2, 2, 5],
        };
        self.deck = counts
            .into_iter()
            .enumerate()
            .flat_map(|(k, count)| std::iter::repeat_n(k as u8, count))
            .collect();
        rng.shuffle(&mut self.deck);
        self.first = rng.gen_range_usize(0..n);
        self.turn = self.first;
        self.actor = self.first;
        self.stage = "setup_site".into();
        self.init_scenario(rng);
        if scenario == 9 {
            self.map_tokens = vec![0, 1, 2, 3, 4, 5, 5, 5, 5, 5];
            if n >= 5 {
                self.map_tokens.push(2);
            }
            rng.shuffle(&mut self.map_tokens);
            self.stage = "port_setup".into();
        }
        self.summary = format!(
            "{} · {} 人，从{}开始布置。",
            map::TITLES[scenario as usize],
            n,
            self.seats[self.first].display_name
        );
    }
    fn space_red_numbers(&mut self, rng: &mut impl PluginRng) {
        let map = self.map();
        let mut spots: Vec<_> = (0..self.tiles.len())
            .filter(|&i| self.tiles[i].number != 0)
            .collect();
        let mut red = vec![];
        let mut black = vec![];
        for &i in &spots {
            let t = self.tiles[i];
            if t.number == 6 || t.number == 8 {
                red.push((t.number, t.second));
            } else {
                black.push((t.number, t.second));
            }
        }
        // 六角网格可三染色，同色格互不相邻。在随机贪心未找到足够格位时使用最大的一类。
        let mut chosen = vec![];
        for _ in 0..8 {
            rng.shuffle(&mut spots);
            chosen.clear();
            for &i in &spots {
                if chosen.iter().all(|&j| {
                    !map.cells[i]
                        .edges
                        .iter()
                        .any(|&e| map.edges[e].tiles.contains(&j))
                }) {
                    chosen.push(i);
                }
                if chosen.len() == red.len() {
                    break;
                }
            }
            if chosen.len() == red.len() {
                break;
            }
        }
        if chosen.len() < red.len() {
            let classes: [Vec<usize>; 3] = std::array::from_fn(|k| {
                spots
                    .iter()
                    .copied()
                    .filter(|&i| map.cells[i].x.rem_euclid(3) == k as i16)
                    .collect()
            });
            chosen = classes.into_iter().max_by_key(Vec::len).unwrap();
            rng.shuffle(&mut chosen);
            chosen.truncate(red.len());
        }
        rng.shuffle(&mut red);
        rng.shuffle(&mut black);
        for i in spots {
            let (number, second) = if chosen.contains(&i) {
                red.pop().unwrap()
            } else {
                black.pop().unwrap()
            };
            self.tiles[i].number = number;
            self.tiles[i].second = second;
        }
    }
    fn assign_regions(&mut self) {
        let map = self.map();
        let mut region = 0u16;
        for start in 0..self.tiles.len() {
            let is_land = |t: &Hex| {
                t.kind <= DESERT && !t.hidden && !(self.scenario == 4 && t.kind == DESERT)
            };
            if self.tiles[start].region != 0 || !is_land(&self.tiles[start]) {
                continue;
            }
            region += 1;
            self.tiles[start].region = region;
            let mut queue = vec![start];
            while let Some(i) = queue.pop() {
                for &edge in &map.cells[i].edges {
                    for &next in map.edges[edge].tiles {
                        if self.tiles[next].region == 0 && is_land(&self.tiles[next]) {
                            self.tiles[next].region = region;
                            queue.push(next);
                        }
                    }
                }
            }
        }
    }
    /// 港口须面向海岸，同一海格及其两个端点不得重复占港。
    pub fn port_open(&self, e: usize) -> bool {
        let map = self.map();
        let edge = &map.edges[e];
        edge.tiles
            .iter()
            .any(|&i| !self.tiles[i].hidden && self.tiles[i].kind <= DESERT)
            && edge.tiles.iter().any(|&i| {
                matches!(self.tiles[i].kind, SEA | FRAME)
                    && !self.tiles[i].hidden
                    && map.cells[i].edges.iter().all(|&f| self.ports[f].is_none())
            })
            && edge
                .ends
                .iter()
                .all(|&v| map.nodes[v].edges.iter().all(|&f| self.ports[f].is_none()))
    }
    /// 揭示并安装当前港口，再交给下一席布港或放置村庄。
    pub fn place_start_port(&mut self, e: usize) {
        self.ports[e] = self.map_tokens.pop();
        if self.map_tokens.is_empty() || !(0..self.ports.len()).any(|i| self.port_open(i)) {
            self.actor = self.first;
            self.stage = "setup_site".into();
        } else {
            self.actor = (self.actor + 1) % self.players.len();
        }
    }
    /// 布匹剧本需要三轮起始布置，其余地图需要两轮。
    pub fn setup_rounds(&self) -> usize {
        if self.scenario == 6 { 3 } else { 2 }
    }
    /// 记录待接道路的村庄，仅最后一座起始村庄产出资源。
    pub fn setup_after_site(&mut self, v: usize) {
        self.anchor = Some(v);
        if self.setup_count / self.players.len() + 1 == self.setup_rounds() {
            for &t in self.map().nodes[v].tiles {
                let tile = self.tiles[t];
                if tile.hidden {
                    continue;
                }
                if tile.kind < 5 {
                    self.gain(self.actor, tile.kind as usize, 1);
                } else if tile.kind == GOLD {
                    self.pending_gold[self.actor] += 1;
                }
            }
        }
        self.stage = "setup_route".into();
    }
    /// 沿蛇形座次交接，最后一段完成后进入起始席的掷骰回合。
    pub fn setup_after_route(&mut self) {
        self.anchor = None;
        self.setup_count += 1;
        let n = self.players.len();
        if self.setup_count == n * self.setup_rounds() {
            self.actor = self.first;
            self.turn = self.first;
            self.stage = "roll".into();
        } else {
            let j = self.setup_count / n;
            let k = self.setup_count % n;
            self.actor = (self.first + if j == 1 { n - 1 - k } else { k }) % n;
            self.stage = "setup_site".into();
        }
    }
}
