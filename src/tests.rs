//! 卡坦岛集成回归。以玩家同一入口检查筹备、私密投影、确定性及各剧本完局。

use super::*;
use crate::map::{DESERT, GOLD};
use crate::state::{Building, Route};

/// 单测用确定性随机源；对局运行时仅使用宿主注入的随机流。
#[derive(Clone)]
pub struct TestRng(pub u64);

impl PluginRng for TestRng {
    fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut v = self.0;
        v = (v ^ (v >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        v = (v ^ (v >> 27)).wrapping_mul(0x94d049bb133111eb);
        v ^ (v >> 31)
    }
}

pub fn started(scenario: u8, n: usize, seed: u64) -> (Board, TestRng) {
    let seats = (0..n)
        .map(|i| PlayerSeatView {
            actor_id: format!("p{}", i + 1),
            seat_no: (i + 1) as u32,
            display_name: format!("玩家{}", i + 1),
        })
        .collect();
    let mut b = Board::new("卡坦测试".into(), seats);
    let mut rng = TestRng(seed);
    b.start(scenario, &mut rng);
    (b, rng)
}
fn viewer(id: &str, access: ViewerAccess) -> ViewerContext {
    ViewerContext {
        viewer_id: id.into(),
        role_id: None,
        team_id: None,
        access,
    }
}

// 在原始海岸找一条合法开局船位，另一端恰好接触一块雾地，便于精确核对筹码和奖励。
fn fog_coast(board: &Board) -> (usize, usize, usize) {
    use std::collections::BTreeSet;
    let map = board.map();
    for (edge, side) in map.edges.iter().enumerate() {
        if side.tiles.len() != 2
            || side.tiles.contains(&board.pirate.unwrap_or(usize::MAX))
            || !side
                .tiles
                .iter()
                .any(|&i| !board.tiles[i].hidden && board.tiles[i].kind == crate::map::SEA)
        {
            continue;
        }
        let hidden: BTreeSet<_> = side
            .ends
            .iter()
            .flat_map(|&v| map.nodes[v].tiles)
            .copied()
            .filter(|&t| board.tiles[t].hidden)
            .collect();
        if hidden.len() != 1 {
            continue;
        }
        let tile = *hidden.first().unwrap();
        if let Some(&site) = side.ends.iter().find(|&&v| {
            !map.nodes[v].tiles.contains(&tile) && board.can_settle(board.actor, v, true)
        }) {
            return (site, edge, tile);
        }
    }
    panic!("迷雾图上没有能在开局发现一块新地形的海岸");
}

fn settle_and_explore(board: &mut Board, site: usize, edge: usize, rng: &mut TestRng) {
    let actor = board.seats[board.actor].actor_id.clone();
    for action in [
        crate::state::Act::single("settlement", site),
        crate::state::Act::single("ship", edge),
    ] {
        board.apply(&actor, &action.wire(), rng).unwrap();
    }
}

#[test]
fn fog_numbers_stay_in_a_private_independent_stack_until_exploration() {
    for n in 3..=6 {
        let (board, _) = started(3, n, 2351);
        let mut numbers = board.map_tokens.clone();
        numbers.sort_unstable();
        let printed = match n {
            3 => vec![3, 3, 4, 5, 6, 8, 9, 10, 11, 12],
            4 => vec![3, 4, 5, 6, 8, 9, 10, 11, 11, 12],
            _ => vec![2, 2, 3, 3, 4, 5, 5, 6, 8, 9, 10, 11, 11, 12],
        };
        assert_eq!(numbers, printed);
        assert!(
            board
                .tiles
                .iter()
                .filter(|t| t.hidden)
                .all(|t| (t.number, t.second) == (0, 0))
        );
        let (again, _) = started(3, n, 2351);
        assert_eq!(board.map_tokens, again.map_tokens);
        assert_eq!(board.tiles, again.tiles);

        let mut other = board.clone();
        other.map_tokens.rotate_left(1);
        let sea = other
            .tiles
            .iter()
            .position(|t| t.hidden && t.kind == crate::map::SEA)
            .unwrap();
        let land = other
            .tiles
            .iter()
            .position(|t| t.hidden && t.kind == GOLD)
            .unwrap();
        other.tiles.swap(sea, land);
        assert_ne!(board.map_tokens, other.map_tokens);
        for (id, access) in [
            ("guest", ViewerAccess::Spectator),
            (&board.seats[board.actor].actor_id, ViewerAccess::Player),
            (
                &board.seats[(board.actor + 1) % n].actor_id,
                ViewerAccess::Player,
            ),
        ] {
            let v = viewer(id, access);
            assert_eq!(
                serde_json::to_value(board.project(v.clone())).unwrap(),
                serde_json::to_value(other.project(v.clone())).unwrap()
            );
        }
    }
}

#[test]
fn opening_ships_draw_only_for_production_and_cannot_extend_the_starting_islands() {
    let (initial, rng) = started(3, 6, 473);
    let (site, edge, tile) = fog_coast(&initial);
    let map = initial.map();
    for kind in [crate::map::WOOD, GOLD, DESERT, crate::map::SEA] {
        let mut board = initial.clone();
        let mut rng = rng.clone();
        let p = board.actor;
        let matching = board
            .tiles
            .iter()
            .position(|t| t.hidden && t.kind == kind)
            .unwrap();
        board.tiles.swap(tile, matching);
        let mut expected_stack = board.map_tokens.clone();
        let number = if kind <= GOLD {
            expected_stack.pop().unwrap()
        } else {
            0
        };
        settle_and_explore(&mut board, site, edge, &mut rng);
        assert!(!board.tiles[tile].hidden);
        assert_eq!(board.tiles[tile].number, number);
        assert_eq!(board.map_tokens, expected_stack);
        assert_eq!(board.total_hand(p), u16::from(kind == crate::map::WOOD));
        assert_eq!(board.pending_gold[p], u16::from(kind == GOLD));

        if kind == crate::map::WOOD {
            // 距开局村庄至少两段的外岛交点，即使已翻出可产资源的地形，也不属于起始两岛。
            let remote = map.cells[tile]
                .nodes
                .into_iter()
                .find(|&v| {
                    map.nodes[v]
                        .tiles
                        .iter()
                        .all(|&i| !matches!(map.cells[i].group, 1 | 2))
                        && map.nodes[v].edges.iter().all(|&e| map.other(e, v) != site)
                })
                .unwrap();
            assert!(board.site_land(remote));
            let settlement = crate::state::Act::single("settlement", remote);
            let current = board.seats[board.actor].actor_id.clone();
            assert!(!board.options().contains(&settlement));
            assert!(board.apply(&current, &settlement.wire(), &mut rng).is_err());
            // 建造阶段在同一地点接上自己的商路即可建村。
            let approach = map.nodes[remote].edges[0];
            board.routes[approach] = Some(Route {
                owner: p,
                ship: false,
                warship: false,
            });
            assert!(board.can_settle(p, remote, false));
        }
    }
}

#[test]
fn earlier_fog_rooms_reveal_their_preassigned_tokens_after_loading() {
    let (mut old, rng) = started(3, 4, 173);
    let (site, edge, tile) = fog_coast(&old);
    let wood = old
        .tiles
        .iter()
        .position(|t| t.hidden && t.kind == crate::map::WOOD)
        .unwrap();
    old.tiles.swap(wood, tile);
    for t in &mut old.tiles {
        if t.hidden && t.kind <= GOLD {
            t.number = old.map_tokens.pop().unwrap();
        }
    }
    let printed = old.tiles[tile].number;
    assert!(printed > 0 && old.map_tokens.is_empty());
    let mut object = serde_json::to_value(&old).unwrap();
    let fields = object.as_object_mut().unwrap();
    let empty = fields.remove("map_tokens").unwrap();
    fields.insert("port_stack".into(), empty);
    for stored in [object, encode_board(&old).unwrap()] {
        let mut restored = decode_board(stored).unwrap();
        settle_and_explore(&mut restored, site, edge, &mut rng.clone());
        assert!(!restored.tiles[tile].hidden);
        assert_eq!(restored.tiles[tile].number, printed);
        assert!(restored.map_tokens.is_empty());
    }
}

#[test]
fn uninstalled_guest_receives_every_chinese_phase_label() {
    let schema: Value = serde_json::from_str(include_str!("../ui_schema.json")).unwrap();
    let (mut board, _) = started(0, 3, 17);
    let guest = viewer("p2", ViewerAccess::Player);
    board.actor = 0;
    for (phase, expected) in schema["phase_labels"].as_object().unwrap() {
        board.stage.clone_from(phase);
        let view = board.project(guest.clone());
        assert_eq!(view.phase, *phase);
        assert_eq!(&view.public_state["phase_label"], expected, "{phase}");
    }
}

#[test]
fn named_panels_share_the_seat_projection_and_keep_standard_actions() {
    let (game, _) = started(1, 3, 17);
    let (ports, _) = started(9, 3, 17);
    let mut finished = game.clone();
    finished.stage = "over".into();
    finished.outcome = Some(VictoryResult {
        winner_ids: vec![finished.seats[0].actor_id.clone()],
        winning_teams: vec![],
        reason: "target_reached".into(),
        summary: "测试终局".into(),
    });
    let board_panel = json!({"component": "sandbox_panel", "panel_id": "board"});
    let ledger_panel = json!({"component": "sandbox_panel", "panel_id": "ledger"});

    for board in [&ports, &game, &finished] {
        let actor = &board.seats[board.actor].actor_id;
        let next = &board.seats[(board.actor + 1) % board.seats.len()].actor_id;
        for context in [
            viewer(actor, ViewerAccess::Player),
            viewer(next, ViewerAccess::Player),
            viewer("guest", ViewerAccess::Spectator),
            viewer("gm", ViewerAccess::GameMaster),
            viewer("replay", ViewerAccess::AuthorizedReplay),
        ] {
            let playing = context.access == ViewerAccess::Player;
            let acting = playing && context.viewer_id == *actor && board.outcome.is_none();
            let view = board.project(context.clone());
            for action in &view.allowed_actions {
                let choice = &action.payload_schema["properties"]["choice"];
                assert_eq!(choice["title"], "选择");
                assert!(choice.get("enum").is_none());
                assert!(choice["oneOf"].as_array().unwrap().iter().all(|option| {
                    option["const"].is_string() && option["title"].is_string()
                }));
            }
            let ui = serde_json::to_value(&view.ui_directives).unwrap();
            let mut directives = ui.as_array().unwrap().iter();
            let layout_dir = directives.next().expect("应包含顶层 layout 指令");
            assert_eq!(layout_dir["component"], "layout");
            assert_eq!(layout_dir["root"]["kind"], "row");
            let children = layout_dir["root"]["children"].as_array().unwrap();
            assert_eq!(children.len(), 2);
            assert_eq!(children[0]["content"], board_panel);
            assert_eq!(children[0]["width"], json!({"fr": 3}));
            assert_eq!(children[0]["height"], "auto");
            assert_eq!(children[0]["min_width"], 480);
            assert_eq!(children[1]["content"], ledger_panel);
            assert_eq!(children[1]["width"], json!({"fr": 1}));
            assert_eq!(children[1]["height"], "auto");
            assert_eq!(children[1]["min_width"], 260);
            assert_eq!(children[1]["max_width"], 360);
            if playing {
                assert_eq!(directives.next().unwrap()["component"], "secret_drawer");
            } else if context.access == ViewerAccess::Spectator {
                assert_eq!(view.private_state, json!({}));
            } else {
                assert!(view.private_state.get("all_players").is_some());
            }
            assert!(directives.next().is_none());
            assert!(
                children
                    .iter()
                    .all(|item| item["content"]["component"] != "table_scene")
            );

            // 免装客机通过标准控件提交同一组 choice，包括棋盘上的每个合法交点。
            let expected = if acting { board.options() } else { vec![] };
            let mut offered = Vec::new();
            for group in &view.allowed_actions {
                let options = &group.payload_schema["properties"]["choice"]["oneOf"];
                for option in options.as_array().unwrap() {
                    offered.push((
                        group.action_type.as_str(),
                        option["const"].as_str().unwrap(),
                    ));
                }
            }
            assert_eq!(offered.len(), expected.len());
            for action in expected {
                assert!(offered.contains(&(action.0, action.choice().as_str())));
            }
        }
    }
}

#[test]
fn map_layouts_and_initial_stocks() {
    for n in 2..=6 {
        for s in 0..=if n == 2 { 0 } else { 9 } {
            let (b, _) = started(s, n, 91);
            let m = b.map();
            assert_eq!(m.nodes.len(), b.buildings.len());
            assert_eq!(m.edges.len(), b.routes.len());
            assert!(
                m.edges
                    .iter()
                    .all(|e| e.ends[0] != e.ends[1] && (1..=2).contains(&e.tiles.len()))
            );
            for (i, t) in m.cells.iter().enumerate() {
                for (d, &e) in t.edges.iter().enumerate() {
                    assert!(m.edges[e].tiles.contains(&i));
                    assert!(m.edges[e].ends.contains(&t.nodes[d]));
                    assert!(m.edges[e].ends.contains(&t.nodes[(d + 1) % 6]));
                }
            }
            for (i, port) in b.ports.iter().enumerate() {
                if port.is_some() {
                    assert!(
                        m.edges[i].tiles.iter().any(|&j| b.tiles[j].kind <= DESERT),
                        "港口不能与陆地脱离，剧本 {s} 人数 {n} 边 {i}"
                    );
                }
            }
            assert!(!b.options().is_empty());
        }
    }
}
#[test]
fn seed_reproduces_random_fog_without_disclosing_it() {
    let (mut b, _) = started(3, 4, 123);
    let (again, _) = started(3, 4, 123);
    assert_eq!(
        serde_json::to_value(&b).unwrap(),
        serde_json::to_value(again).unwrap()
    );
    let v = viewer("guest", ViewerAccess::Spectator);
    let public = b.project(v.clone());
    assert!(public.public_state.get("winner").is_none());
    assert!(public.public_state["scores"][0]["cards"].is_number());
    assert!(public.private_state.as_object().unwrap().is_empty());
    assert!(public.allowed_actions.is_empty());
    assert!(
        public
            .ui_directives
            .iter()
            .all(|d| !matches!(d, UiDirective::SecretDrawer { .. }))
    );
    let hidden = b.tiles.iter().position(|t| t.hidden).unwrap();
    b.tiles[hidden].kind = GOLD;
    b.tiles[hidden].number = 42;
    b.players[0].hand = [1, 3, 1, 4, 2];
    b.players[0].dev[4] = 2;
    let changed = b.project(v.clone());
    assert_eq!(
        public.public_state["board_rows"],
        changed.public_state["board_rows"]
    );
    assert_eq!(
        changed.public_state["scores"][0]["points"],
        public.public_state["scores"][0]["points"]
    );
    assert_eq!(changed.private_state, json!({}));
    let mine = b.project(viewer(&b.seats[0].actor_id, ViewerAccess::Player));
    assert_eq!(mine.private_state["hand"], json!([1, 3, 1, 4, 2]));
    let peer = b.project(viewer(&b.seats[1].actor_id, ViewerAccess::Player));
    assert_eq!(peer.private_state["hand"], json!([0, 0, 0, 0, 0]));
    let gm = b.project(viewer("gm", ViewerAccess::GameMaster));
    assert!(gm.allowed_actions.is_empty());
    assert_eq!(
        gm.private_state["all_players"][&b.seats[0].actor_id]["hand"],
        json!([1, 3, 1, 4, 2])
    );
}
#[test]
fn forged_or_stale_moves_are_rejected_without_side_effects() {
    let (mut b, mut rng) = started(0, 4, 3);
    let active = b.seats[b.actor].actor_id.clone();
    let other = b.seats[(b.actor + 1) % 4].actor_id.clone();
    let a = b.options()[0].wire();
    let saved = serde_json::to_value(&b).unwrap();
    assert!(b.apply(&other, &a, &mut rng).is_err());
    let mut forged = a.clone();
    forged.payload = json!({"choice":"99999:0"});
    assert!(b.apply(&active, &forged, &mut rng).is_err());
    assert_eq!(saved, serde_json::to_value(&b).unwrap());
    let (events, _) = b.apply(&active, &a, &mut rng).unwrap();
    assert!(b.apply(&active, &a, &mut rng).is_err());
    let e = GameEvent {
        seq: 2,
        event_type: events[0].event_type.clone(),
        payload: events[0].payload.clone(),
        actor_id: Some(active.clone()),
        visibility: VisibilityScope::Public,
        created_at_ms: 0,
    };
    let shown = Board::presentation(&[e]).unwrap();
    assert_eq!(
        shown.cues[0].to,
        Some(BoardAnchor::custom(format!(
            "node:{}",
            a.payload["choice"]
                .as_str()
                .unwrap()
                .split(':')
                .next()
                .unwrap()
        )))
    );
}
#[test]
fn shipping_and_roads_require_a_friendly_settlement_to_join() {
    let (mut b, _) = started(1, 4, 54);
    let map = b.map();
    let p = 0;
    let (coast, inland, v) = (0..map.edges.len())
        .find_map(|e| {
            let side = &map.edges[e];
            if side.tiles.len() != 2
                || !side.tiles.iter().any(|&t| b.tiles[t].kind <= DESERT)
                || !side.tiles.iter().any(|&t| b.tiles[t].kind > DESERT)
            {
                return None;
            }
            side.ends.iter().find_map(|&v| {
                map.nodes[v]
                    .edges
                    .iter()
                    .copied()
                    .find(|&f| {
                        f != e
                            && map.edges[f]
                                .tiles
                                .iter()
                                .all(|&t| b.tiles[t].kind <= DESERT)
                    })
                    .map(|f| (e, f, v))
            })
        })
        .unwrap();
    b.routes[coast] = Some(Route {
        owner: p,
        ship: true,
        warship: false,
    });
    assert!(!b.can_place_route(p, inland, false));
    b.buildings[v] = Some(Building {
        owner: p,
        city: false,
    });
    assert!(b.can_place_route(p, inland, false));
    b.routes[inland] = Some(Route {
        owner: p,
        ship: false,
        warship: false,
    });
    b.refresh_lengths();
    assert_eq!(b.lengths[p], 2);
    b.buildings[v] = Some(Building {
        owner: 1,
        city: false,
    });
    b.refresh_lengths();
    assert_eq!(b.lengths[p], 1);
}

#[test]
fn two_player_building_supply_limits_placement_and_returns_upgraded_villages() {
    for seats in [2, 3] {
        let (mut board, mut rng) = started(0, seats, 728);
        let p = board.actor;
        let actor = board.seats[p].actor_id.clone();
        let mut towns = Vec::new();
        for _ in 0..4 {
            let v = (0..board.buildings.len())
                .find(|&v| board.can_settle(p, v, true))
                .unwrap();
            board.buildings[v] = Some(Building {
                owner: p,
                city: false,
            });
            towns.push(v);
        }
        let site = (0..board.buildings.len())
            .find(|&v| board.can_settle(p, v, true))
            .unwrap();
        let edge = *board.map().nodes[site]
            .edges
            .iter()
            .find(|&&e| {
                board.map().edges[e]
                    .tiles
                    .iter()
                    .any(|&t| board.tiles[t].kind <= DESERT)
            })
            .unwrap();
        board.routes[edge] = Some(Route {
            owner: p,
            ship: false,
            warship: false,
        });
        for resource in 0..5 {
            board.gain(p, resource, 15);
        }
        let settlement = crate::state::Act::single("settlement", site);
        assert_eq!(board.options().contains(&settlement), seats == 3);
        board.stage = "build".into();
        board.rolled = true;
        assert_eq!(board.ranked_options().contains(&settlement), seats == 3);
        if seats == 2 {
            assert!(board.apply(&actor, &settlement.wire(), &mut rng).is_err());
        }
        for &v in &towns[..3] {
            let city = crate::state::Act::single("city", v).wire();
            board.apply(&actor, &city, &mut rng).unwrap();
            assert!(board.options().contains(&settlement));
        }
        let fourth_city = crate::state::Act::single("city", towns[3]);
        assert_eq!(board.ranked_options().contains(&fourth_city), seats == 3);
        assert_eq!(
            board.apply(&actor, &fourth_city.wire(), &mut rng).is_ok(),
            seats == 3
        );
    }
}

#[test]
fn all_supported_scenarios_finish_through_legal_actions() {
    for scenario in 0..=9 {
        let counts: &[usize] = if scenario == 0 {
            &[2, 3, 4, 5, 6]
        } else {
            &[3, 4, 5, 6]
        };
        for &n in counts {
            let (mut b, mut rng) = started(scenario, n, 713 + 17 * n as u64 + u64::from(scenario));
            let mut steps = 0;
            while b.outcome.is_none() && steps < 4600 {
                let id = b.seats[b.actor].actor_id.clone();
                let a=b.fallback(&id).unwrap_or_else(||panic!("无合法动作：剧本 {scenario}，{n} 人，第 {} 轮，阶段 {}，布置数 {}，玩家 {}",b.round,b.stage,b.setup_count,b.actor));
                b.apply(&id, &a, &mut rng).unwrap();
                steps += 1;
            }
            assert!(
                b.outcome.is_some(),
                "剧本 {scenario}，{n} 人未完局，轮 {}，阶段 {}，分数 {:?}，手牌 {:?}，商路 {:?}，剧本 {}",
                b.round,
                b.stage,
                (0..n).map(|p| b.points(p)).collect::<Vec<_>>(),
                b.players.iter().map(|p| p.hand).collect::<Vec<_>>(),
                b.lengths,
                b.scenario_info()
            );
            assert!(!b.outcome.as_ref().unwrap().winner_ids.is_empty());
            assert!(b.options().is_empty());
            eprintln!("剧本 {scenario} · {n} 席 · {steps} 步 · {} 轮", b.round);
        }
    }
}

#[test]
fn compact_state_preserves_every_layout_and_loads_earlier_objects() {
    for scenario in 0..=9 {
        let (board, _) = started(scenario, 6, 2241751124);
        let object = serde_json::to_value(&board).unwrap();
        let encoded = encode_board(&board).unwrap();
        assert!(encoded.as_str().unwrap().starts_with("c1:"));
        assert_eq!(
            serde_json::to_value(decode_board(encoded).unwrap()).unwrap(),
            object
        );
        assert_eq!(
            serde_json::to_value(decode_board(object.clone()).unwrap()).unwrap(),
            object
        );
    }
}

#[test]
fn room_settings_start_play_and_reject_unsupported_options() {
    let open = |n: u32, config: Value| Catan.init_game(InitGameInput {
        room_id: "room".into(), config, rng_seed: 18,
        players: (1..=n).map(|seat_no| RoomPlayer {
            id: format!("p{seat_no}"), seat_no, display_name: format!("玩家{seat_no}"), player_type: PlayerType::Ai,
        }).collect(),
    }, &mut TestRng(18));
    for config in (0..=9).map(|scenario| json!({"scenario":scenario})) {
        let out = open(3, config.clone()).unwrap();
        let board = decode_board(out.state.data).unwrap();
        assert_eq!(json!(board.scenario), config["scenario"]);
        assert_eq!(board.stage, if board.scenario == 9 { "port_setup" } else { "setup_site" });
        assert!(!board.options().is_empty());
        assert!(board.options().iter().all(|act| act.0 != "scenario"));
    }
    for (n, config) in [(2, json!({"scenario":1})), (4, json!({"scenario":10})), (3, json!({"scenario":"0"}))] {
        assert!(open(n, config).is_err());
    }
}

#[test]
fn exploration_query_is_seat_bound_and_ignores_hidden_terrain() {
    let (mut g,_) = started(3,3,17);
    let who = viewer(&g.seats[0].actor_id,ViewerAccess::Player);
    let fetch = |g:&Board,id:&str| g.report(&who,AgentQuery::Get{resource:"island".into(),id:id.into(),cursor:None,limit:1});
    let before = fetch(&g,"island-0");
    assert!(matches!(&before,Some(AgentQueryResult::Detail{items,..}) if items.len()==1));
    let tile = g.tiles.iter_mut().find(|t|t.hidden).unwrap();
    tile.number=12;
    tile.kind=crate::map::GOLD;
    assert_eq!(before,fetch(&g,"island-0"));
    assert!(matches!(fetch(&g,"island-1"),Some(AgentQueryResult::Detail{items,..}) if items.is_empty()));
    assert_eq!(g.report(&viewer(&who.viewer_id,ViewerAccess::Spectator),AgentQuery::Describe),None);
}

#[test]
fn construction_stock_tracks_two_player_limits_and_upgrades() {
    let (mut game, _) = started(0, 2, 15);
    let mine = viewer(&game.seats[0].actor_id, ViewerAccess::Player);
    game.routes[0] = Some(Route { owner: 0, ship: false, warship: false });
    game.buildings[0] = Some(Building { owner: 0, city: false });
    let stock = |g: &Board| g.project(mine.clone()).private_state["construction"].clone();
    assert_eq!(stock(&game)["left"], json!([14, 15, 3, 3]));
    game.buildings[0].as_mut().unwrap().city = true;
    assert_eq!(stock(&game)["left"], json!([14, 15, 4, 2]));
    assert_eq!(stock(&game)["cost"][3], json!(crate::routes::CITY));
    let guest = game.project(viewer("guest", ViewerAccess::Spectator));
    assert!(guest.private_state.get("construction").is_none());
}
