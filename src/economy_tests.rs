//! 经济裁决回归：有限供应、私密报价、劫掠、插入阶段和回合所有权。

use super::*;
use crate::{
    map::CLOTH_ISLE,
    state::Building,
    tests::{TestRng, started},
};

fn room(s: u8, n: usize) -> (Board, TestRng) {
    let (mut b, rng) = started(s, n, 7681);
    b.turn = 0;
    b.actor = 0;
    b.first = 0;
    b.rolled = true;
    b.stage = "build".into();
    (b, rng)
}

fn choices(b: &Board) -> Vec<Act> {
    let mut out = vec![];
    b.economy_options(&mut out);
    out
}

fn play(b: &mut Board, action: Act, rng: &mut impl PluginRng) {
    assert!(
        choices(b).contains(&action),
        "阶段 {} 缺少 {action:?}",
        b.stage
    );
    assert!(b.apply_economy(action, rng));
    b.interrupt_gold();
}

fn fill(b: &mut Board, p: usize, stock: [u16; 5]) {
    for (r, count) in stock.into_iter().enumerate() {
        assert_eq!(b.gain(p, r, count), count);
    }
}

fn conservation(b: &Board) {
    let supply = if b.players.len() >= 5 { 24 } else { 19 };
    for (r, bank) in b.bank.iter().enumerate() {
        assert_eq!(
            b.players.iter().map(|p| p.hand[r]).sum::<u16>() + bank + b.economy.discarded[r],
            supply
        );
    }
}

#[test]
fn scarce_production_checks_claimants_per_resource_and_respects_second_number() {
    let (mut b, _) = room(0, 4);
    let productive: Vec<_> = b
        .tiles
        .iter()
        .enumerate()
        .filter_map(|(i, t)| (t.kind < GOLD).then_some(i))
        .collect();
    let first = productive[0];
    let other = *productive
        .iter()
        .find(|&&t| {
            b.map().cells[t]
                .nodes
                .iter()
                .all(|v| !b.map().cells[first].nodes.contains(v))
        })
        .unwrap();
    for t in &mut b.tiles {
        t.number = 0;
        t.second = 0;
    }
    b.tiles[first].kind = 0;
    b.tiles[first].second = 8;
    b.tiles[other].kind = 1;
    b.tiles[other].number = 8;
    let [a, _, c, ..] = b.map().cells[first].nodes;
    let d = b.map().cells[other].nodes[0];
    b.buildings[a] = Some(Building {
        owner: 0,
        city: true,
    });
    b.buildings[c] = Some(Building {
        owner: 1,
        city: false,
    });
    b.buildings[d] = Some(Building {
        owner: 1,
        city: false,
    });
    fill(&mut b, 3, [18, 0, 0, 0, 0]);
    b.produce(8);
    assert_eq!(b.players[0].hand[0], 0);
    assert_eq!(b.players[1].hand, [0, 1, 0, 0, 0]);
    b.buildings[c] = None;
    b.produce(8);
    assert_eq!(b.players[0].hand[0], 1);
    b.tiles[other].hidden = true;
    b.produce(8);
    assert_eq!(b.players[1].hand[1], 2);
    b.tiles[other].hidden = false;
    b.robber = Some(other);
    b.produce(8);
    assert_eq!(b.players[1].hand[1], 2);
    conservation(&b);
}

#[test]
fn bank_chooses_best_of_personal_ports_and_reserves_the_returned_resource() {
    let (mut b, mut rng) = room(1, 4);
    let generic = b.ports.iter().position(|k| *k == Some(5)).unwrap();
    let specific = b.ports.iter().position(|k| *k == Some(1)).unwrap();
    let generic_site = b.map().edges[generic].ends[0];
    let specific_site = b.map().edges[specific].ends[0];
    b.buildings[generic_site] = Some(Building {
        owner: 0,
        city: false,
    });
    b.buildings[specific_site] = Some(Building {
        owner: 0,
        city: true,
    });
    assert_eq!(b.bank_rates(0), [3, 2, 3, 3, 3]);
    assert_eq!(b.bank_rates(1), [4; 5]);
    fill(&mut b, 0, [2, 2, 0, 0, 0]);
    fill(&mut b, 1, [0, 0, 19, 0, 0]);
    let options = choices(&b);
    assert!(!options.contains(&Act("bank_trade", 0, 4)));
    assert!(!options.contains(&Act("bank_trade", 1, 2)));
    assert!(!options.contains(&Act("bank_trade", 1, 1)));
    play(&mut b, Act("bank_trade", 1, 4), &mut rng);
    assert_eq!(b.players[0].hand, [2, 0, 0, 0, 1]);
    conservation(&b);
}

#[test]
fn a_mixed_domestic_offer_is_private_until_reply_and_settles_atomically() {
    let (mut b, mut rng) = room(0, 4);
    fill(&mut b, 0, [3, 1, 0, 0, 0]);
    fill(&mut b, 1, [0, 0, 1, 2, 0]);
    let before_bank = b.bank;
    for a in [
        Act::plain("open_trade"),
        Act::single("offer_give", 0),
        Act::single("offer_give", 1),
        Act::single("offer_give", 0),
        Act::single("offer_want", 2),
        Act::single("offer_want", 3),
        Act::single("offer_want", 3),
    ] {
        play(&mut b, a, &mut rng);
    }
    assert_eq!(
        b.economy_private(0)["trade"]["give"],
        json!([2, 1, 0, 0, 0])
    );
    assert!(b.economy_private(1)["trade"].is_null());
    assert!(b.economy_public()["trade"].is_null());
    let available = choices(&b);
    assert!(available.contains(&Act::single("offer_send", 2)));
    assert!(!available.contains(&Act::single("offer_want", 0)));
    play(&mut b, Act::single("offer_send", 1), &mut rng);
    assert_eq!(b.economy_private(0)["trade"], b.economy_private(1)["trade"]);
    assert!(b.economy_private(2)["trade"].is_null());
    assert!(b.economy_public()["trade"].get("give").is_none());
    play(&mut b, Act::plain("trade_accept"), &mut rng);
    assert_eq!(b.stage, "build");
    assert_eq!(b.actor, 0);
    assert_eq!(b.players[0].hand, [1, 0, 1, 2, 0]);
    assert_eq!(b.players[1].hand, [2, 1, 0, 0, 0]);
    assert_eq!(b.bank, before_bank);
    assert!(b.economy_private(0)["trade"].is_null());
    conservation(&b);
}

#[test]
fn an_unaffordable_offer_can_be_rejected_or_countered_without_inspecting_other_hands() {
    let (mut b, mut rng) = room(0, 4);
    fill(&mut b, 0, [2, 0, 0, 0, 0]);
    fill(&mut b, 1, [0, 1, 0, 0, 0]);
    let before: Vec<_> = b.players.iter().map(|s| s.hand).collect();
    for a in [
        Act::plain("open_trade"),
        Act::single("offer_give", 0),
        Act::single("offer_want", 4),
        Act::single("offer_send", 1),
    ] {
        play(&mut b, a, &mut rng);
    }
    assert!(!choices(&b).contains(&Act::plain("trade_accept")));
    let mut declined = b.clone();
    play(&mut declined, Act::plain("trade_reject"), &mut rng);
    assert_eq!(
        declined.players.iter().map(|s| s.hand).collect::<Vec<_>>(),
        before
    );
    play(&mut b, Act::plain("trade_counter"), &mut rng);
    play(&mut b, Act::single("offer_give", 1), &mut rng);
    let opts = choices(&b);
    assert!(opts.contains(&Act::single("offer_send", 0)));
    assert!(!opts.contains(&Act::single("offer_send", 2)));
    play(&mut b, Act::single("offer_send", 0), &mut rng);
    play(&mut b, Act::plain("trade_accept"), &mut rng);
    assert_eq!(b.players[0].hand, [1, 1, 0, 0, 0]);
    assert_eq!(b.players[1].hand, [1, 0, 0, 0, 0]);
    assert_eq!(b.actor, b.turn);
    conservation(&b);
}

#[test]
fn seven_discards_half_rounded_down_then_only_robs_an_eligible_owner() {
    let (mut b, mut rng) = room(0, 4);
    fill(&mut b, 0, [5, 3, 1, 0, 0]);
    fill(&mut b, 1, [0, 4, 4, 0, 0]);
    fill(&mut b, 2, [0, 0, 0, 7, 0]);
    let before_bank = b.bank;
    b.dice = [3, 4];
    b.stage = "fleet_yield".into();
    b.handle_gold();
    assert_eq!(b.pending_discard, [4, 4, 0, 0]);
    for _ in 0..4 {
        play(&mut b, Act::single("discard", 0), &mut rng);
    }
    assert_eq!(b.actor, 1);
    assert_eq!(b.bank, before_bank);
    for _ in 0..4 {
        play(&mut b, Act::single("discard", 1), &mut rng);
    }
    assert_eq!(b.actor, 0);
    assert_eq!(b.stage, "hazard");
    let t = b
        .tiles
        .iter()
        .enumerate()
        .position(|(i, tile)| tile.kind < 5 && Some(i) != b.robber)
        .unwrap();
    let ends = b.map().cells[t].nodes;
    b.buildings[ends[0]] = Some(Building {
        owner: 1,
        city: false,
    });
    b.buildings[ends[2]] = Some(Building {
        owner: 1,
        city: false,
    });
    b.buildings[ends[4]] = Some(Building {
        owner: 3,
        city: false,
    });
    play(&mut b, Act::single("move_robber", t), &mut rng);
    assert_eq!(choices(&b), [Act::single("steal_resource", 1)]);
    play(&mut b, Act::single("steal_resource", 1), &mut rng);
    assert_eq!(b.players[1].hand, [0, 0, 3, 0, 0]);
    assert_eq!(b.players[0].hand, [1, 3, 2, 0, 0]);
    assert!(!b.summary.contains("羊毛"));
    assert!(
        b.economy_private(0)["receipt"]
            .as_str()
            .unwrap()
            .contains("羊毛")
    );
    assert!(
        b.economy_private(1)["receipt"]
            .as_str()
            .unwrap()
            .contains("羊毛")
    );
    assert!(b.economy_private(2)["receipt"].is_null());
    assert_eq!(b.stage, "build");
    conservation(&b);
}

#[test]
fn fleet_reward_is_received_before_discard_and_gold_resumes_a_setup_or_special_actor() {
    let (mut b, mut rng) = room(7, 4);
    fill(&mut b, 1, [2, 2, 2, 1, 0]);
    b.pending_gold[1] = 1;
    b.dice = [1, 6];
    b.stage = "fleet_yield".into();
    b.handle_gold();
    assert_eq!((b.stage.as_str(), b.actor), ("gold", 1));
    play(&mut b, Act::single("choose_gold", 4), &mut rng);
    assert_eq!(
        (b.stage.as_str(), b.actor, b.pending_discard[1]),
        ("discard", 1, 4)
    );
    for r in [0, 0, 1, 1] {
        play(&mut b, Act::single("discard", r), &mut rng);
    }
    assert_eq!((b.stage.as_str(), b.actor), ("steal", 0));
    assert_eq!(choices(&b), [Act::single("steal_resource", 1)]);
    for (stage, active, special) in [
        ("setup_route", 2, false),
        ("build", 3, true),
        ("free_route", 0, false),
    ] {
        b.stage = stage.into();
        b.actor = active;
        b.special_build = special;
        b.pending_gold = vec![0, 1, 0, 1];
        b.handle_gold();
        assert_eq!(b.actor, 1);
        play(&mut b, Act::single("choose_gold", 2), &mut rng);
        assert_eq!(b.actor, 3);
        play(&mut b, Act::single("choose_gold", 4), &mut rng);
        assert_eq!(
            (b.stage.as_str(), b.actor, b.special_build),
            (stage, active, special)
        );
    }
    conservation(&b);
}

#[test]
fn special_builders_move_clockwise_and_only_unlock_development_on_their_own_turn() {
    let (mut b, mut rng) = room(0, 6);
    b.deck = vec![0];
    fill(&mut b, 1, [4, 0, 1, 1, 1]);
    b.players[1].dev[2] = 1;
    for p in [3, 5] {
        let v = (0..b.buildings.len())
            .find(|&v| b.can_settle(p, v, true))
            .unwrap();
        b.buildings[v] = Some(Building {
            owner: p,
            city: false,
        });
    }
    fill(&mut b, 3, [1, 1, 0, 0, 0]);
    fill(&mut b, 5, [0, 0, 0, 2, 3]);
    play(&mut b, Act::plain("end_turn"), &mut rng);
    assert_eq!((b.turn, b.actor, b.special_build), (0, 1, true));
    assert_eq!(
        choices(&b),
        [Act::plain("buy_dev"), Act::plain("finish_special")]
    );
    play(&mut b, Act::plain("buy_dev"), &mut rng);
    assert_eq!(b.players[1].fresh[0], 1);
    for (who, available) in [(3, "road"), (5, "city")] {
        assert_eq!((b.turn, b.actor, b.special_build), (0, who, true));
        assert!(b.options().iter().any(|a| a.0 == available));
        play(&mut b, Act::plain("finish_special"), &mut rng);
    }
    assert_eq!(
        (b.turn, b.actor, b.special_build, b.stage.as_str()),
        (1, 1, false, "roll")
    );
    assert!(choices(&b).contains(&Act::plain("knight")));
    assert!(choices(&b).contains(&Act::plain("plenty")));
    assert_eq!(b.players[1].fresh[0], 0);
    assert_eq!(b.players[1].dev[0], 1);
    play(&mut b, Act::plain("knight"), &mut rng);
    assert_eq!((b.rolled, b.stage.as_str()), (false, "hazard"));
    let empty_hex = choices(&b)
        .into_iter()
        .find(|a| {
            a.0 == "move_robber"
                && b.map().cells[a.1]
                    .nodes
                    .iter()
                    .all(|&v| b.buildings[v].is_none())
        })
        .unwrap();
    play(&mut b, empty_hex, &mut rng);
    assert_eq!((b.rolled, b.stage.as_str()), (false, "roll"));
    assert!(!choices(&b).contains(&Act::plain("plenty")));
    conservation(&b);
}

#[test]
fn development_purchase_monopoly_and_year_of_plenty_preserve_the_bank() {
    let (mut b, mut rng) = room(0, 4);
    b.deck = vec![4, 0];
    fill(&mut b, 0, [0, 0, 2, 2, 2]);
    for _ in 0..2 {
        play(&mut b, Act::plain("buy_dev"), &mut rng);
    }
    assert!(!choices(&b).contains(&Act::plain("knight")));
    assert_eq!(b.public_points(0), 0);
    assert_eq!(b.points(0), 1);
    b.players[0].dev[3] = 1;
    fill(&mut b, 1, [1, 2, 0, 0, 0]);
    fill(&mut b, 2, [0, 3, 1, 0, 0]);
    let before = b.bank;
    play(&mut b, Act::single("monopoly", 1), &mut rng);
    assert_eq!(b.players[0].hand[1], 5);
    assert_eq!(b.bank, before);
    assert_eq!(b.players[1].hand[1] + b.players[2].hand[1], 0);
    conservation(&b);

    let (mut b, mut rng) = room(0, 4);
    fill(&mut b, 1, [19, 19, 19, 19, 18]);
    b.players[0].dev[2] = 1;
    play(&mut b, Act::plain("plenty"), &mut rng);
    assert_eq!(choices(&b), [Act::single("choose_plenty", 4)]);
    play(&mut b, Act::single("choose_plenty", 4), &mut rng);
    assert_eq!(b.stage, "build");
    assert_eq!(b.players[0].hand, [0, 0, 0, 0, 1]);
    b.pending_gold[1] = 3;
    b.handle_gold();
    assert_eq!(b.pending_gold[1], 0);
    assert_eq!(b.stage, "build");
    conservation(&b);
}

#[test]
fn unavailable_special_builds_do_not_create_steps_or_change_the_next_regular_seat() {
    for n in [5, 6] {
        let (mut b, mut rng) = room(0, n);
        b.turn = n - 1;
        b.actor = b.turn;
        b.deck.clear();
        // 原料足够但没有落点、没有村庄或没有发展牌库存，都不能发起特别建设。
        fill(&mut b, 0, [1, 1, 0, 0, 0]);
        fill(&mut b, 1, [0, 0, 0, 2, 3]);
        fill(&mut b, 2, DEV_COST);
        b.players[3].dev[1] = 1;
        b.players[0].fresh[2] = 1;
        if n == 6 {
            b.players[0].bonus = b.target;
        }
        let id = b.seats[b.actor].actor_id.clone();
        let (events, _) = b
            .apply(&id, &Act::plain("end_turn").wire(), &mut rng)
            .unwrap();
        assert_eq!(events.len(), 1);
        assert_eq!(
            (b.turn, b.actor, b.round, b.special_build),
            (0, 0, 2, false)
        );
        assert_eq!(b.players[0].fresh[2], 0);
        assert_eq!(b.players[0].dev[2], 1);
        if n == 6 {
            assert_eq!(
                b.outcome.as_ref().unwrap().winner_ids,
                [b.seats[0].actor_id.clone()]
            );
        } else {
            assert_eq!(b.stage, "roll");
        }
        conservation(&b);
    }
}

#[test]
fn special_build_keeps_free_wonder_claims_and_paid_stages_in_clockwise_order() {
    let (mut b, mut rng) = room(8, 6);
    let p = 4;
    // 港口城市和五段商路已满足纪念碑的认领条件。首轮没有任何可花的资源。
    let port = b.ports.iter().position(Option::is_some).unwrap();
    let v = b.map().edges[port].ends[0];
    b.buildings[v] = Some(Building {
        owner: p,
        city: true,
    });
    b.lengths[p] = 5;
    play(&mut b, Act::plain("end_turn"), &mut rng);
    assert_eq!((b.turn, b.actor, b.special_build), (0, p, true));
    let claim = b
        .options()
        .into_iter()
        .find(|a| a.0 == "wonder_claim" && b.wonder_name(a.1) == "纪念碑")
        .unwrap();
    let id = b.seats[p].actor_id.clone();
    b.apply(&id, &claim.wire(), &mut rng).unwrap();
    assert_eq!((b.turn, b.actor, b.stage.as_str()), (1, 1, "roll"));
    let cost = b.wonder_cost(p).unwrap();
    fill(&mut b, p, cost);
    b.rolled = true;
    b.stage = "build".into();
    play(&mut b, Act::plain("end_turn"), &mut rng);
    assert_eq!((b.turn, b.actor, b.special_build), (1, p, true));
    assert_eq!(
        b.options(),
        [
            Act::plain("finish_special"),
            Act::single("wonder_stage", claim.1)
        ]
    );
    b.apply(&id, &Act::single("wonder_stage", claim.1).wire(), &mut rng)
        .unwrap();
    assert_eq!((b.turn, b.actor, b.stage.as_str()), (2, 2, "roll"));
    conservation(&b);
}

#[test]
fn special_build_waits_for_pending_rewards_and_for_immediate_cloth_victory() {
    let (mut b, mut rng) = room(3, 5);
    b.actor = 2;
    b.special_build = true;
    fill(&mut b, 2, [0, 0, 1, 0, 1]);
    b.pending_gold[2] = 1;
    b.interrupt_gold();
    assert_eq!((b.turn, b.actor, b.stage.as_str()), (0, 2, "gold"));
    play(&mut b, Act::single("choose_gold", 3), &mut rng);
    assert_eq!((b.turn, b.actor, b.stage.as_str()), (0, 2, "build"));
    assert!(b.options().contains(&Act::plain("buy_dev")));
    play(&mut b, Act::plain("buy_dev"), &mut rng);
    assert_eq!((b.turn, b.actor, b.stage.as_str()), (1, 1, "roll"));
    conservation(&b);

    let (mut b, _) = room(6, 5);
    b.actor = 4;
    b.special_build = true;
    let mut tribes = serde_json::to_value(&b.scenario_state.tribes).unwrap();
    for v in tribes["villages"]
        .as_array_mut()
        .unwrap()
        .iter_mut()
        .skip(3)
    {
        v["stock"] = json!(0);
    }
    b.scenario_state.tribes = serde_json::from_value(tribes).unwrap();
    b.players[4].bonus = 1;
    b.interrupt_gold();
    assert_eq!((b.turn, b.actor, b.stage.as_str()), (0, 4, "over"));
    assert_eq!(
        b.outcome.as_ref().unwrap().winner_ids,
        [b.seats[4].actor_id.clone()]
    );
}

#[test]
fn special_build_availability_matches_every_scenarios_authoritative_choices() {
    let hands = [[0; 5], ROAD, SHIP, SETTLE, CITY, DEV_COST, [5; 5]];
    for s in 0..=9 {
        let n = 5 + usize::from(s % 2);
        let (mut b, _) = room(s, n);
        b.special_build = true;
        for p in 1..n {
            let v = (0..b.buildings.len())
                .find(|&v| b.can_settle(p, v, true))
                .unwrap();
            b.buildings[v] = Some(Building {
                owner: p,
                city: p % 2 == 0,
            });
            if let Some(e) = (0..b.routes.len()).find(|&e| b.can_place_route(p, e, false)) {
                b.routes[e] = Some(crate::state::Route {
                    owner: p,
                    ship: false,
                    warship: false,
                });
            }
        }
        for p in 1..n {
            b.actor = p;
            for hand in hands {
                b.players[p].hand = hand;
                let has_offer = b.options().iter().any(|a| a.0 != "finish_special");
                assert_eq!(
                    b.has_special_build_choice(),
                    has_offer,
                    "剧本 {s} 席位 {p} 手牌 {hand:?}"
                );
            }
        }
    }
}

#[test]
fn robber_and_pirate_destinations_obey_the_scenario_and_fog() {
    for s in [0, 3, 5, 6, 8] {
        let (mut b, _) = room(s, 4);
        b.stage = "hazard".into();
        let actions = choices(&b);
        assert!(actions.iter().any(|a| a.0 == "move_robber"));
        for a in &actions {
            assert!(!b.tiles[a.1].hidden);
            if a.0 == "move_robber" {
                assert_ne!(Some(a.1), b.robber);
                assert!(b.tiles[a.1].kind <= DESERT);
                assert_ne!(b.tiles[a.1].kind, CLOTH_ISLE);
                if s == 5 {
                    assert_ne!(b.tiles[a.1].number, 0);
                }
            } else {
                assert!(matches!(s, 3 | 5));
                assert!(matches!(b.tiles[a.1].kind, SEA | FRAME));
                assert_ne!(Some(a.1), b.pirate);
            }
        }
    }
}
#[test]
fn a_trader_moving_the_pirate_can_take_cloth_or_a_resource_from_a_ship_owner() {
    let (mut b, mut rng) = room(6, 4);
    let village = b.tribes_public()["marks"][0]["id"].as_u64().unwrap() as usize;
    let edges = b.map().nodes[village].edges;
    for (p, e) in [(0, edges[0]), (1, edges[1])] {
        b.routes[e] = Some(crate::state::Route {
            owner: p,
            ship: true,
            warship: false,
        });
        b.tribes_ship(p, e, &mut rng);
    }
    assert_eq!(b.cloth(1), 1);
    let destination = *b.map().edges[edges[1]]
        .tiles
        .iter()
        .find(|&&t| b.tiles[t].kind == SEA)
        .unwrap();
    b.pirate = None;
    b.stage = "hazard".into();
    fill(&mut b, 1, [0, 0, 1, 0, 0]);
    play(&mut b, Act::single("move_pirate", destination), &mut rng);
    assert!(choices(&b).contains(&Act::single("steal_cloth", 1)));
    assert!(choices(&b).contains(&Act::single("steal_resource", 1)));
    play(&mut b, Act::single("steal_cloth", 1), &mut rng);
    assert_eq!((b.cloth(0), b.cloth(1)), (2, 0));
    assert_eq!(b.players[1].hand[2], 1);
    assert!(b.cloth_trader(1));
    conservation(&b);
}

#[test]
fn repeated_private_offer_edits_publish_only_their_progress() {
    let (mut b, mut rng) = room(0, 4);
    fill(&mut b, 0, [0, 0, 0, 0, 3]);
    let actor = b.seats[0].actor_id.clone();
    for action in [
        Act::plain("open_trade"),
        Act::single("offer_give", 4),
        Act::single("offer_give", 4),
        Act::single("offer_remove_give", 4),
        Act::single("offer_remove_give", 4),
        Act::single("offer_want", 3),
        Act::single("offer_want", 3),
        Act::single("offer_remove_want", 3),
        Act::single("offer_remove_want", 3),
    ] {
        let (events, _) = b.apply(&actor, &action.wire(), &mut rng).unwrap();
        for event in events {
            let summary = event.payload["summary"].as_str().unwrap();
            assert!(
                !summary.contains("小麦") && !summary.contains("矿石"),
                "报价草稿泄露: {summary}"
            );
        }
    }
}
#[test]
fn two_player_save_uses_one_roll_and_discards_only_above_seven_cards() {
    // 3、2 在 1..7 的等概率映射下分别产生 4、3；SDK 会丢弃小于 4 的样本，故加一个整周期。
    struct Seven(std::array::IntoIter<u64, 2>);
    impl PluginRng for Seven {
        fn next_u64(&mut self) -> u64 {
            self.0.next().expect("本回合只应掷两枚骰子")
        }
    }

    let (mut b, mut rng) = room(0, 2);
    b.rolled = false;
    b.stage = "roll".into();
    fill(&mut b, 0, [7, 0, 0, 0, 0]);
    fill(&mut b, 1, [0, 8, 0, 0, 0]);
    let mut fixed = Seven([9, 8].into_iter());
    play(&mut b, Act::plain("roll"), &mut fixed);
    assert_eq!(b.dice, [4, 3]);
    assert_eq!((b.actor, b.pending_discard.clone()), (1, vec![0, 4]));
    for _ in 0..4 {
        play(&mut b, Act::single("discard", 1), &mut rng);
    }
    let t = choices(&b)[0].1;
    play(&mut b, Act::single("move_robber", t), &mut rng);
    assert_eq!(b.stage, "build");
    assert!(!choices(&b).contains(&Act::plain("roll")));
    play(&mut b, Act::plain("end_turn"), &mut rng);
    assert_eq!((b.turn, b.actor, b.stage.as_str()), (1, 1, "roll"));
    conservation(&b);
}
