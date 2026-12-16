//! 海盗群岛回归测试。用原存档的两套棋盘验证航线、袭击时序及收复后的棋子与胜负。

use super::*;
use crate::tests::started;
use std::collections::BTreeSet;

/// 固定单骰结果，采样值高于 SDK 的拒绝采样阈值。
struct Die(u8);
impl PluginRng for Die {
    fn next_u64(&mut self) -> u64 {
        60 + u64::from(self.0 - 1)
    }
}

fn build_turn(b: &mut Board, p: usize) {
    b.actor = p;
    b.turn = p;
    b.stage = "build".into();
    b.special_build = false;
    b.rolled = true;
}

fn sail(b: &mut Board, p: usize, edge: usize) {
    build_turn(b, p);
    assert!(
        b.can_place_route(p, edge, true),
        "席 {p} 应可沿边 {edge} 造船"
    );
    b.gain(p, crate::map::WOOD as usize, 1);
    b.gain(p, crate::map::WOOL as usize, 1);
    assert!(b.apply_geometry(Act::single("ship", edge), &mut Die(1)));
}

fn sail_to(b: &mut Board, p: usize, count: usize) {
    let line = &b.scenario_state.fortress.voyages[p];
    let edges = line.paths[0][line.sailed.len()..count].to_vec();
    for e in edges {
        sail(b, p, e);
    }
}

fn set_patrol_destination(b: &mut Board, destination: usize, steps: usize) {
    let ring = &b.scenario_state.fortress.ring;
    let i = ring.iter().position(|&t| t == destination).unwrap();
    b.pirate = Some(ring[(i + ring.len() - steps) % ring.len()]);
}

#[test]
fn all_printed_routes_are_shortest_separate_and_navigable() {
    for n in 3..=6 {
        let (initial, _) = started(7, n, 11);
        assert!(initial.robber.is_none());
        assert_eq!(initial.buildings.iter().flatten().count(), n);
        assert_eq!(initial.routes.iter().flatten().count(), n);
        let mut occupied = BTreeSet::new();
        for p in 0..n {
            let line = &initial.scenario_state.fortress.voyages[p];
            let len = if n >= 5 { 10 } else { 9 };
            assert_eq!(line.shields, 3);
            assert!(!initial.fortress_site(p, line.fort, false));
            assert!(!initial.fortress_site(p, line.landing, true));
            assert!(!initial.fortress_site(p, line.landing, false));
            let mut own = BTreeSet::new();
            for path in &line.paths {
                let mut b = initial.clone();
                assert_eq!(path.len(), len);
                for &edge in path {
                    assert!(!occupied.contains(&edge), "两席航线不能相互封锁");
                    own.insert(edge);
                }
                let mut seen = BTreeSet::new();
                let map = b.map();
                let mut v = map.edges[path[0]]
                    .ends
                    .into_iter()
                    .find(|&v| b.buildings[v].is_some_and(|building| building.owner == p))
                    .unwrap();
                seen.insert(v);
                for (step, &edge) in path.iter().enumerate() {
                    assert!(map.edges[edge].ends.contains(&v));
                    if step > 0 {
                        sail(&mut b, p, edge);
                    }
                    v = map.other(edge, v);
                    assert!(seen.insert(v), "海盗航线不能回折或成环");
                }
                assert_eq!(v, line.fort);
                assert!(seen.contains(&line.landing));
                assert!(b.can_settle(p, line.landing, false));
                assert!(!b.fortress_site((p + 1) % n, line.landing, false));
                assert!(b.can_assault());
                assert!(!(0..b.routes.len()).any(|e| b.can_place_route(p, e, true)));
            }
            occupied.extend(own);
        }
        let map = initial.map();
        let ring = &initial.scenario_state.fortress.ring;
        for (&a, &b) in ring.iter().zip(ring.iter().cycle().skip(1)) {
            assert_eq!(map.cells[a].kind, SKULL);
            assert!(
                map.cells[a]
                    .edges
                    .iter()
                    .any(|&e| map.edges[e].tiles.contains(&b))
            );
        }
    }
}

#[test]
fn coastal_setup_ship_must_extend_its_own_unbranched_voyage() {
    let (mut b, _) = started(7, 4, 70);
    let p = 0;
    b.actor = p;
    // 红线第一段之后可沿主岛海岸铺一艘船。新村既要满足间距，也须与该船相邻。
    let map = b.map();
    let coast = map
        .nodes
        .iter()
        .position(|v| (v.x, v.y) == (2, -10))
        .unwrap();
    assert!(b.can_settle(p, coast, true));
    assert!(b.apply_geometry(Act::single("settlement", coast), &mut Die(1)));
    let mut out = vec![];
    b.geometry_options(&mut out);
    let ships: Vec<_> = out.into_iter().filter(|a| a.0 == "ship").collect();
    assert_eq!(ships.len(), 1);
    assert!(map.edges[ships[0].1].ends.contains(&coast));
    assert!(b.apply_geometry(ships[0], &mut Die(1)));
    assert_eq!(b.scenario_state.fortress.voyages[p].sailed.len(), 2);
}

#[test]
fn settlements_and_roads_cannot_strand_an_opponents_only_passage() {
    let (mut b, _) = started(7, 4, 1);
    let map = b.map();
    let coastal_site = map
        .nodes
        .iter()
        .position(|v| (v.x, v.y) == (2, -10))
        .unwrap();
    let alternate = b.scenario_state.fortress.voyages[0]
        .paths
        .iter()
        .find(|path| {
            !path
                .iter()
                .any(|&e| map.edges[e].ends.contains(&coastal_site))
        })
        .unwrap()
        .clone();
    assert!(b.fortress_site(1, coastal_site, true));
    b.buildings[coastal_site] = Some(Building {
        owner: 1,
        city: false,
    });
    // 剩余候选船位仍可到达堡垒，但不能在唯一可行的下一段抢铺道路。
    assert!(!b.fortress_edge(1, alternate[1], false));
    assert!(b.fortress_edge(0, alternate[1], true));
    let touching = b.scenario_state.fortress.voyages[0]
        .paths
        .iter()
        .find(|path| map.edges[path[1]].ends.contains(&coastal_site))
        .unwrap()[1];
    assert!(!b.fortress_edge(0, touching, true));
}

#[test]
fn raids_use_lower_die_whole_empire_city_count_and_private_random_losses() {
    let (mut b, _) = started(7, 4, 15);
    let p = 0;
    let tile = tile_index(b.map(), 14);
    let origin = b
        .buildings
        .iter()
        .position(|b| b.is_some_and(|s| s.owner == p))
        .unwrap();
    assert!(b.map().cells[tile].nodes.contains(&origin));
    // 非临海的城市也增加损失；同一玩家在同一格有多座建筑时只结算一次。
    let far = (0..b.buildings.len())
        .find(|&v| {
            !b.map().cells[tile].nodes.contains(&v) && b.buildings[v].is_none() && b.site_land(v)
        })
        .unwrap();
    b.buildings[far] = Some(Building {
        owner: p,
        city: true,
    });
    let local = b.map().cells[tile]
        .nodes
        .iter()
        .copied()
        .find(|&v| v != origin && b.buildings[v].is_none())
        .unwrap();
    b.buildings[local] = Some(Building {
        owner: p,
        city: false,
    });
    b.players[p].hand = [1, 2, 3, 4, 5];
    let mut other = b.clone();
    other.players[p].hand = [5, 4, 3, 2, 1];
    for board in [&mut b, &mut other] {
        set_patrol_destination(board, tile, 2);
        let bank: u16 = board.bank.iter().sum();
        board.fortress_roll([5, 2], &mut Die(2));
        assert_eq!(board.pirate, Some(tile));
        assert_eq!(board.total_hand(p), 13);
        assert_eq!(board.bank.iter().sum::<u16>(), bank + 2);
        assert_eq!(board.pending_gold[p], 0);
        let raids: Vec<_> = board
            .scenario_state
            .fortress
            .raids
            .iter()
            .filter(|raid| raid.owner == p)
            .collect();
        assert_eq!(raids.len(), 1);
        assert_eq!(raids[0].lost, 2);
    }
    assert_eq!(b.fortress_public(), other.fortress_public());
}

#[test]
fn raids_handle_equal_strength_reward_empty_hand_and_safe_hex() {
    let (mut b, _) = started(7, 6, 18);
    let p = 1;
    let tile = tile_index(b.map(), 14);
    let len = b.scenario_state.fortress.voyages[p].paths[0].len();
    sail_to(&mut b, p, len);
    for _ in 0..2 {
        assert!(b.upgrade_warship(p));
    }
    b.players[p].hand = [0; 5];
    set_patrol_destination(&mut b, tile, 2);
    b.fortress_roll([2, 5], &mut Die(2));
    assert_eq!(b.pending_gold[p], 0);
    assert_eq!(b.total_hand(p), 0);
    let tie = b
        .scenario_state
        .fortress
        .raids
        .iter()
        .find(|raid| raid.owner == p)
        .unwrap();
    assert!(!tie.reward);
    assert_eq!((tie.warships, tie.lost), (2, 0));
    assert!(b.upgrade_warship(p));
    set_patrol_destination(&mut b, tile, 2);
    b.fortress_roll([5, 2], &mut Die(4));
    assert_eq!(b.pending_gold[p], 1);
    set_patrol_destination(&mut b, tile, 4);
    b.fortress_roll([4, 5], &mut Die(2));
    assert_eq!(b.total_hand(p), 0);
    let safe = b.scenario_state.fortress.safe.unwrap();
    let harbor = b.map().cells[safe].nodes[0];
    b.buildings[harbor] = Some(Building {
        owner: p,
        city: true,
    });
    b.players[p].hand = [2; 5];
    set_patrol_destination(&mut b, safe, 4);
    b.fortress_roll([4, 6], &mut Die(2));
    assert_eq!(b.pirate, Some(safe));
    assert!(b.scenario_state.fortress.raids.is_empty());
    assert_eq!(b.total_hand(p), 10);
}

#[test]
fn upgrading_and_battle_losses_use_opposite_ends_of_the_line() {
    let (mut b, _) = started(7, 4, 15);
    let p = 0;
    let path = b.scenario_state.fortress.voyages[p].paths[0].clone();
    sail_to(&mut b, p, path.len());
    for &edge in &path[..3] {
        assert!(b.can_upgrade_warship(p));
        assert!(b.upgrade_warship(p));
        assert!(b.routes[edge].unwrap().warship);
    }
    assert_eq!(b.warship_strength(p), 3);
    for (die, loss) in [(3, 1), (5, 2)] {
        let mut battle = b.clone();
        battle.special_build = true;
        assert!(!battle.fortress_apply(Act::plain("fortress_assault"), &mut Die(die)));
        battle.special_build = false;
        assert!(battle.fortress_apply(Act::plain("fortress_assault"), &mut Die(die)));
        assert_eq!(battle.scenario_state.fortress.voyages[p].shields, 3);
        for &e in &path[path.len() - loss..] {
            assert!(battle.routes[e].is_none());
        }
        assert_eq!(
            battle.scenario_state.fortress.voyages[p].sailed,
            path[..path.len() - loss]
        );
        assert_ne!(battle.turn, p);
        assert!(!battle.can_assault());
        sail_to(&mut battle, p, path.len());
        assert!(battle.can_assault());
    }
}

#[test]
fn each_seat_has_seven_warships_and_an_eighth_conversion_keeps_the_knight() {
    for n in 3..=6 {
        let (mut board, _) = started(7, n, 39);
        let path = board.scenario_state.fortress.voyages[0].paths[0].clone();
        sail_to(&mut board, 0, path.len());
        for _ in 0..6 {
            assert!(board.upgrade_warship(0));
        }
        board.players[0].dev[0] = 2;
        let knight = Act::plain("knight");
        assert!(board.options().contains(&knight));
        board.apply("p1", &knight.wire(), &mut Die(1)).unwrap();
        assert_eq!(board.warship_strength(0), 7);
        assert!(board.routes[path[6]].unwrap().warship);
        assert!(!board.routes[path[7]].unwrap().warship);
        assert_eq!(board.players[0].dev[0], 1);
        // 即使进入下一回合、有骑士且还有普通船，也不能借用其他席位的军舰。
        board.played = false;
        assert!(!board.options().contains(&knight));
        assert!(board.apply("p1", &knight.wire(), &mut Die(1)).is_err());
        assert!(!board.upgrade_warship(0));
        assert_eq!(board.players[0].dev[0], 1);
        assert_eq!(board.scenario_state.fortress.voyages[0].sailed, path);
        assert_eq!(board.warship_strength(0), 7);
        assert!(board.upgrade_warship(1));
    }
}

#[test]
fn third_success_converts_fort_to_village_and_checks_victory_before_passing() {
    let (mut b, _) = started(7, 4, 14);
    let p = 0;
    let line = &b.scenario_state.fortress.voyages[p];
    let fort = line.fort;
    let length = line.paths[0].len();
    sail_to(&mut b, p, length);
    for _ in 0..2 {
        assert!(b.upgrade_warship(p));
    }
    b.players[p].bonus = 8;
    assert_eq!(b.points(p), 9);
    for expected in [2, 1, 0] {
        build_turn(&mut b, p);
        assert!(b.fortress_apply(Act::plain("fortress_assault"), &mut Die(1)));
        assert_eq!(b.scenario_state.fortress.voyages[p].shields, expected);
        if expected > 0 {
            assert!(b.outcome.is_none());
            assert!(b.buildings[fort].is_none());
            assert_eq!(b.reserved_settlements(p), 1);
            assert_ne!(b.turn, p);
        }
    }
    assert_eq!(b.reserved_settlements(p), 0);
    assert_eq!(
        b.buildings[fort],
        Some(Building {
            owner: p,
            city: false
        })
    );
    assert_eq!(b.points(p), 10);
    assert_eq!(b.turn, p);
    assert_eq!(
        b.outcome.as_ref().unwrap().winner_ids,
        [b.seats[p].actor_id.clone()]
    );
    assert!(b.pirate.is_some());
}

#[test]
fn fleet_retires_when_every_fort_has_fallen() {
    let (mut b, _) = started(7, 3, 5);
    for p in 0..3 {
        let length = b.scenario_state.fortress.voyages[p].paths[0].len();
        sail_to(&mut b, p, length);
        for _ in 0..2 {
            assert!(b.upgrade_warship(p));
        }
        for _ in 0..3 {
            build_turn(&mut b, p);
            assert!(b.fortress_apply(Act::plain("fortress_assault"), &mut Die(1)));
        }
        assert!(b.fortress_captured(p));
        assert_eq!(b.pirate.is_some(), p != 2);
        assert!(b.outcome.is_none());
    }
    b.fortress_roll([1, 3], &mut Die(1));
    assert!(b.pirate.is_none());
    let fort = b.scenario_state.fortress.voyages[0].fort;
    build_turn(&mut b, 0);
    b.players[0].hand = [0, 0, 0, 2, 3];
    let mut choices = vec![];
    b.geometry_options(&mut choices);
    assert!(choices.contains(&Act::single("city", fort)));
}

#[test]
fn fleet_reward_precedes_seven_discard_and_any_opponent_can_be_robbed() {
    struct TwoThenFive(bool);
    impl PluginRng for TwoThenFive {
        fn next_u64(&mut self) -> u64 {
            if std::mem::take(&mut self.0) { 61 } else { 64 }
        }
    }
    let (mut b, _) = started(7, 4, 43);
    sail_to(&mut b, 0, 3);
    for _ in 0..3 {
        assert!(b.upgrade_warship(0));
    }
    b.gain(0, 0, 7);
    b.gain(2, 2, 1);
    b.actor = 1;
    b.turn = 1;
    b.stage = "roll".into();
    b.rolled = false;
    let tile = tile_index(b.map(), 14);
    set_patrol_destination(&mut b, tile, 2);
    b.apply("p2", &Act::plain("roll").wire(), &mut TwoThenFive(true))
        .unwrap();
    assert_eq!(b.dice, [2, 5]);
    assert_eq!((b.stage.as_str(), b.actor, b.total_hand(0)), ("gold", 0, 7));
    b.apply("p1", &Act::single("choose_gold", 4).wire(), &mut Die(1))
        .unwrap();
    assert_eq!(
        (b.stage.as_str(), b.total_hand(0), b.pending_discard[0]),
        ("discard", 8, 4)
    );
    for _ in 0..4 {
        b.apply("p1", &Act::single("discard", 0).wire(), &mut Die(1))
            .unwrap();
    }
    assert_eq!((b.stage.as_str(), b.actor), ("steal", 1));
    let allowed = b.options();
    assert!(allowed.contains(&Act::single("steal_resource", 0)));
    assert!(allowed.contains(&Act::single("steal_resource", 2)));
    b.apply("p2", &Act::single("steal_resource", 2).wire(), &mut Die(1))
        .unwrap();
    assert_eq!(b.total_hand(2), 0);
    assert_eq!((b.stage.as_str(), b.turn), ("build", 1));
    assert_eq!((b.robber, b.pirate), (None, Some(tile)));
}

fn play_to_printed_objective(scenario: usize, n: usize, seed: u64) {
    use crate::tests::TestRng;
    use plugin_sdk::abi::PlayerSeatView;

    let seats = (1..=n)
        .map(|i| PlayerSeatView {
            actor_id: format!("p{i}"),
            seat_no: i as u32,
            display_name: format!("玩家{i}"),
        })
        .collect();
    let mut board = Board::new("航海家专项验收".into(), seats);
    let mut rng = TestRng(seed);
    board
        .apply("p1", &Act::single("scenario", scenario).wire(), &mut rng)
        .unwrap();
    let mut assaults = vec![0; n];
    let mut stages = vec![0; n];
    let mut steps = 0;
    while board.outcome.is_none() {
        let p = board.actor;
        let id = board.seats[p].actor_id.clone();
        assert!(
            steps < 4600,
            "S{scenario} {n}人种子{seed}第{}轮 {}，分数 {:?}，攻堡次数 {assaults:?}，奇观进度 {stages:?}，手牌 {:?}，剧本 {}",
            board.round,
            board.stage,
            (0..n).map(|q| board.points(q)).collect::<Vec<_>>(),
            board.players.iter().map(|q| q.hand).collect::<Vec<_>>(),
            board.scenario_info()
        );
        let action = board.fallback(&id).unwrap_or_else(|| {
            panic!(
                "S{scenario} {n}人种子{seed}第{}轮 {} 没有动作",
                board.round, board.stage
            )
        });
        board.apply(&id, &action, &mut rng).unwrap();
        match action.action_type.as_str() {
            "fortress_assault" => assaults[p] += 1,
            "wonder_stage" => stages[p] += 1,
            _ => {}
        }
        steps += 1;
    }
    let p = board.turn;
    assert_eq!(
        board.outcome.as_ref().unwrap().winner_ids,
        [board.seats[p].actor_id.clone()]
    );
    assert!(!board.special_build && board.options().is_empty());
    if scenario == 7 {
        let fort = &board.scenario_state.fortress.voyages[p];
        assert!(assaults[p] >= 3 && board.points(p) >= 10);
        assert_eq!(fort.shields, 0);
        assert_eq!(board.buildings[fort.fort].unwrap().owner, p);
    } else {
        let others = (0..n).filter(|&q| q != p).map(|q| stages[q]).max().unwrap();
        assert!(stages[p] == 4 || (stages[p] > others && board.points(p) >= 10));
        assert!(board.wonder_claimed(p));
    }
    eprintln!(
        "S{scenario} {n}人种子{seed} {steps} 步，{} 轮，玩家{}获胜，{}分，攻堡{}次，建成奇观{}阶",
        board.round,
        p + 1,
        board.points(p),
        assaults[p],
        stages[p]
    );
}

#[test]
fn ai_finishes_fortresses_and_wonders_with_the_required_objective_at_every_table_size() {
    for scenario in [7, 8] {
        for n in 3..=6 {
            for base in [3401, 29, 509, 1733, 4261, 6007, 8803, 12899] {
                play_to_printed_objective(scenario, n, base + 19 * scenario as u64 + 37 * n as u64);
            }
        }
    }
}
