//! 卡坦奇观回归测试。覆盖初始禁区、五种准入条件、原牌成本、库存占用与两条胜利路径。

use super::*;
use crate::state::{Building, Route};
use crate::tests::started;
use std::collections::BTreeSet;

fn turn(b: &mut Board, p: usize) {
    b.stage = "build".into();
    b.actor = p;
    b.turn = p;
    b.rolled = true;
    b.special_build = false;
}

fn building(b: &mut Board, owner: usize, city: bool) -> usize {
    let v = (0..b.buildings.len())
        .find(|&v| b.buildings[v].is_none() && b.site_land(v))
        .unwrap();
    b.buildings[v] = Some(Building { owner, city });
    v
}

fn qualify(b: &mut Board, player: usize, kind: usize) {
    match kind {
        0 => {
            let edge = b.ports.iter().position(Option::is_some).unwrap();
            let v = b.map().edges[edge].ends[0];
            b.buildings[v] = Some(Building {
                owner: player,
                city: true,
            });
            b.lengths[player] = 5;
        }
        1 => {
            building(b, player, true);
            building(b, player, true);
        }
        2 => {
            building(b, player, true);
            b.players[player].bonus = 4;
        }
        3 | 4 => {
            let w = &b.scenario_state.wonders;
            let v = if kind == 3 { w.bridge[0] } else { w.wall[0] };
            b.buildings[v] = Some(Building {
                owner: player,
                city: false,
            });
        }
        _ => panic!("不存在的奇观种类"),
    }
}

fn options(b: &Board) -> Vec<Act> {
    let mut out = Vec::new();
    b.wonders_actions(&mut out);
    out
}

#[test]
fn all_opening_exclusions_use_printed_vertex_markers_and_main_island() {
    for n in 3..=6 {
        let (mut b, _) = started(8, n, 12);
        let w = &b.scenario_state.wonders;
        let markers: BTreeSet<_> = w
            .bridge
            .iter()
            .chain(&w.wall)
            .chain(&w.blocked)
            .copied()
            .collect();
        assert_eq!(markers.len(), if n < 5 { 11 } else { 17 });
        assert_eq!(w.cards.len(), if n < 5 { 5 } else { 7 });
        assert!(b.pirate.is_none());
        assert!(b.robber.is_some());
        let main = w.main_island;
        let mut open = 0;
        let mut foreign = 0;
        for v in 0..b.buildings.len() {
            let adj = b.map().nodes[v].tiles;
            let home = adj.iter().any(|&i| b.tiles[i].region == main);
            assert_eq!(b.wonders_site(v, true), home && !markers.contains(&v));
            assert_eq!(b.scenario_site(0, v, true), b.wonders_site(v, true));
            assert!(b.wonders_site(v, false));
            open += usize::from(home && !markers.contains(&v));
            foreign += usize::from(b.site_land(v) && !home);
        }
        assert!(open > 2 * n && foreign > 0);
        assert_eq!(
            b.wonders_public()["marks"].as_array().unwrap().len(),
            markers.len()
        );
        turn(&mut b, 0);
        assert_eq!(
            b.wonders_public()["marks"].as_array().unwrap().len(),
            if n < 5 { 7 } else { 9 }
        );
    }
}

#[test]
fn each_wonder_uses_its_own_prerequisite_cost_and_reserved_ship() {
    let (initial, _) = started(8, 4, 28);
    // 顺序为木、砖、羊、麦、矿，逐张核对存档的中文奇观牌。
    let prices = [
        [0, 0, 0, 3, 2],
        [1, 1, 3, 0, 0],
        [0, 1, 0, 1, 3],
        [3, 0, 1, 1, 0],
        [1, 3, 0, 1, 0],
    ];
    for (slot, price) in prices.into_iter().enumerate() {
        let mut b = initial.clone();
        turn(&mut b, 0);
        assert!(!options(&b).contains(&Act::single("wonder_claim", slot)));
        qualify(&mut b, 0, slot);
        assert!(options(&b).contains(&Act::single("wonder_claim", slot)));
        assert!(b.wonders_apply(Act::single("wonder_claim", slot)));
        assert!(b.wonder_claimed(0));
        assert_eq!(b.reserved_ships(0), 1);
        assert_eq!(b.wonder_cost(0), Some(price));
        assert!(!b.wonders_apply(Act::single("wonder_stage", slot)));
        assert!(!b.wonders_apply(Act::single("wonder_claim", (slot + 1) % 5)));
        // 认领后失去原条件仍可续建，且同一回合允许支付多阶。
        b.buildings.fill(None);
        b.lengths[0] = 0;
        b.players[0].bonus = 0;
        b.players[0].hand = price.map(|x| x * 4);
        let bank = b.bank;
        for stage in 1..=4 {
            assert!(b.wonders_apply(Act::single("wonder_stage", slot)));
            assert_eq!(b.players[0].hand, price.map(|x| x * (4 - stage)));
            for r in 0..5 {
                assert_eq!(b.bank[r], bank[r] + price[r] * stage);
            }
            assert_eq!(b.wonder_win(0), stage == 4);
        }
        assert!(!b.wonders_apply(Act::single("wonder_stage", slot)));
        assert_eq!(b.wonder_cost(0), None);
        assert_eq!(b.points(0), 0);
        b.check_end();
        assert_eq!(b.outcome.unwrap().winner_ids, [b.seats[0].actor_id.clone()]);
    }
}

#[test]
fn monument_requires_a_harbor_city_and_five_contiguous_links() {
    let (mut b, _) = started(8, 4, 8);
    turn(&mut b, 0);
    let e = b.ports.iter().position(Option::is_some).unwrap();
    let harbor = b.map().edges[e].ends[0];
    b.buildings[harbor] = Some(Building {
        owner: 0,
        city: false,
    });
    b.lengths[0] = 5;
    assert!(!b.meets_wonder_requirement(0, 0));
    b.buildings[harbor].as_mut().unwrap().city = true;
    b.lengths[0] = 4;
    assert!(!b.meets_wonder_requirement(0, 0));
    b.lengths[0] = 5;
    assert!(b.meets_wonder_requirement(0, 0));
    b.buildings[harbor].as_mut().unwrap().owner = 1;
    assert!(!b.meets_wonder_requirement(0, 0));
}

#[test]
fn each_physical_card_can_be_claimed_only_once_even_with_duplicate_designs() {
    let (mut b, _) = started(8, 6, 1);
    turn(&mut b, 0);
    qualify(&mut b, 0, 1);
    let theaters: Vec<_> = options(&b)
        .into_iter()
        .filter(|a| b.wonder_name(a.1) == "剧院")
        .collect();
    assert_eq!(theaters.len(), 2);
    let [first, second] = [theaters[0], theaters[1]];
    assert!(b.wonders_apply(first));
    assert!(!b.wonders_apply(second));
    turn(&mut b, 1);
    qualify(&mut b, 1, 1);
    assert!(!b.wonders_apply(first));
    assert!(b.wonders_apply(second));
    assert_eq!(b.reserved_ships(0), 1);
    assert_eq!(b.reserved_ships(1), 1);
    let public = b.wonders_public();
    assert_eq!(public["wonders"][first.1]["owner"], 0);
    assert_eq!(public["wonders"][second.1]["owner"], 1);
    assert_eq!(
        public["wonders"][first.1]["name"],
        public["wonders"][second.1]["name"]
    );
}

#[test]
fn full_ship_inventory_cannot_supply_a_wonder_marker() {
    let (mut b, _) = started(8, 4, 2);
    turn(&mut b, 0);
    qualify(&mut b, 0, 2);
    for r in &mut b.routes[..15] {
        *r = Some(Route {
            owner: 0,
            ship: true,
            warship: false,
        });
    }
    assert!(!b.wonders_apply(Act::single("wonder_claim", 2)));
    b.routes[0] = None;
    assert!(b.wonders_apply(Act::single("wonder_claim", 2)));
    b.players[0].hand = [1; 5];
    let mut choices = vec![];
    b.geometry_options(&mut choices);
    assert!(choices.iter().all(|a| a.0 != "ship"));
}

#[test]
fn ten_points_require_a_strict_lead_in_completed_stages_and_own_turn() {
    let (mut b, _) = started(8, 4, 40);
    for p in 0..2 {
        turn(&mut b, p);
        qualify(&mut b, p, p + 1);
        assert!(b.wonders_apply(Act::single("wonder_claim", p + 1)));
        let price = b.wonder_cost(p).unwrap();
        b.players[p].hand = price.map(|x| x * 2);
        b.players[p].bonus = 10;
        assert!(!b.wonder_win(p));
    }
    turn(&mut b, 0);
    assert!(b.wonders_apply(Act::single("wonder_stage", 1)));
    assert!(b.wonder_win(0));
    turn(&mut b, 1);
    assert!(b.wonders_apply(Act::single("wonder_stage", 2)));
    assert!(!b.wonder_win(0) && !b.wonder_win(1));
    b.turn = 0;
    b.special_build = true;
    assert!(b.wonders_apply(Act::single("wonder_stage", 2)));
    b.check_end();
    assert!(b.outcome.is_none());
    turn(&mut b, 1);
    b.check_end();
    assert_eq!(b.outcome.unwrap().winner_ids, [b.seats[1].actor_id.clone()]);
}
