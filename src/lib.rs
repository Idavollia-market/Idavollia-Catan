//! 卡坦岛规则插件入口。统一处理席位身份、离线裁决和各视角的数据投影。

mod actions;
mod economy;
mod fortress;
mod map;
mod routes;
mod scenarios;
mod setup;
mod state;
mod strategy;
mod tribes;
mod view;
mod wonders;

#[cfg(test)]
mod tests;

use base64::{Engine as _, engine::general_purpose::STANDARD_NO_PAD};
use bincode::Options;
use plugin_sdk::{AtpPlugin, PluginRng, abi::*, export_plugin};
use serde_json::{Value, json};
use std::collections::BTreeMap;

use state::Board;

/// 无状态规则裁决器。
#[derive(Default)]
pub struct Catan;

impl AtpPlugin for Catan {
    fn init_game(
        &self,
        mut input: InitGameInput,
        rng: &mut impl PluginRng,
    ) -> Result<InitGameOutput, AbiError> {
        input.players.retain(|p| p.player_type != PlayerType::Gm);
        if input.players.iter().any(|p| p.seat_no == 0) {
            return Err(AbiError::new("invalid_players", "座号必须从 1 开始"));
        }
        if input
            .players
            .iter()
            .any(|p| p.player_type == PlayerType::Npc)
        {
            return Err(AbiError::new("invalid_players", "本游戏不支持 NPC 席位"));
        }
        input.players.sort_unstable_by_key(|p| p.seat_no);

        let ids: BTreeMap<_, _> = input.players.iter().map(|p| (&p.id, ())).collect();
        if !(2..=6).contains(&input.players.len())
            || ids.len() != input.players.len()
            || input
                .players
                .iter()
                .any(|p| p.id.trim().is_empty() || p.display_name.trim().is_empty())
            || input
                .players
                .windows(2)
                .any(|w| w[0].seat_no == w[1].seat_no)
        {
            return Err(AbiError::new(
                "invalid_players",
                "参战席位人数（2–6）、标识、昵称或座次无效",
            ));
        }

        let seats: Vec<PlayerSeatView> = input
            .players
            .into_iter()
            .map(|p| PlayerSeatView {
                actor_id: p.id,
                seat_no: p.seat_no,
                display_name: p.display_name,
            })
            .collect();

        let identities: BTreeMap<_, _> = seats
            .iter()
            .map(|s| {
                (
                    s.actor_id.clone(),
                    PlayerIdentity {
                        role_id: Some("settler".into()),
                        team_id: None,
                    },
                )
            })
            .collect();

        if !input.config.as_object().is_some_and(|fields| fields.keys().all(|key| key == "scenario")) {
            return Err(AbiError::new("invalid_config", "房间规则格式无效或含未知选项"));
        }
        let mut board = Board::new(input.room_id, seats);
        let scenario = input.config.get("scenario").map_or(Some(0), Value::as_u64)
            .filter(|&n| n < map::TITLES.len() as u64 && (n == 0 || board.seats.len() >= 3))
            .ok_or_else(|| AbiError::new("invalid_config", "剧本编号无效或人数不足"))?;
        board.start(scenario as u8, rng);
        let phase = board.phase();
        let data = encode_board(&board)?;

        Ok(InitGameOutput {
            state: PluginState {
                phase,
                data,
                identities,
            },
            events: vec![NewEvent {
                event_type: "game_created".into(),
                actor_id: None,
                payload: json!({ "summary": board.summary }),
                visibility: VisibilityScope::Public,
            }],
        })
    }

    fn query_agent_context(&self, input: QueryAgentContextInput) -> Result<Option<AgentQueryResult>, AbiError> {
        if input.viewer.access != ViewerAccess::Player { return Ok(None); }
        let game = decode_board(input.state.data)?;
        Ok(game.report(&input.viewer, input.query))
    }

    fn project_view(&self, input: ProjectViewInput) -> Result<ProjectedView, AbiError> {
        let board = decode_board(input.state.data)?;
        Ok(board.project(input.viewer))
    }

    fn project_presentation(
        &self,
        input: ProjectPresentationInput,
    ) -> Result<Option<Presentation>, AbiError> {
        Ok(Board::presentation(&input.step_events))
    }

    fn validate_action(&self, input: ValidateActionInput) -> Result<ValidationResult, AbiError> {
        let board = decode_board(input.state)?;
        Ok(board.validate(&input.actor_id, &input.action))
    }

    fn apply_action(
        &self,
        input: ApplyActionInput,
        rng: &mut impl PluginRng,
    ) -> Result<ApplyActionOutput, AbiError> {
        let mut state = input.state;
        let mut board = decode_board(std::mem::take(&mut state.data))?;
        let (events, reenter_phase) = board.apply(&input.actor_id, &input.action, rng)?;
        state.phase = board.phase();
        state.data = encode_board(&board)?;
        Ok(ApplyActionOutput {
            state,
            events,
            reenter_phase,
        })
    }

    fn check_victory(&self, input: CheckVictoryInput) -> Result<Option<VictoryResult>, AbiError> {
        let board = decode_board(input.state)?;
        Ok(board.outcome)
    }

    fn get_fallback_action(
        &self,
        input: FallbackActionInput,
    ) -> Result<Option<GameAction>, AbiError> {
        let board = decode_board(input.state.data)?;
        Ok(board.fallback(&input.actor_id))
    }
}

// 存档只在宿主和规则裁决器间传递。变长整数与稀疏棋子的标记可避免各席每步重复解析整张 JSON 对象树。
fn encode_board(board: &Board) -> Result<Value, AbiError> {
    let bytes = bincode::DefaultOptions::new()
        .serialize(board)
        .map_err(|e| AbiError::new("state_encode", e.to_string()))?;
    let mut encoded = String::from("c1:");
    STANDARD_NO_PAD.encode_string(bytes, &mut encoded);
    Ok(Value::String(encoded))
}

fn decode_board(state: Value) -> Result<Board, AbiError> {
    if let Value::String(encoded) = state {
        let data = encoded
            .strip_prefix("c1:")
            .ok_or_else(|| AbiError::new("invalid_state", "未知的卡坦岛存档格式"))?;
        let bytes = STANDARD_NO_PAD
            .decode(data)
            .map_err(|e| AbiError::new("invalid_state", e.to_string()))?;
        return bincode::DefaultOptions::new()
            .with_limit(32 << 20)
            .deserialize(&bytes)
            .map_err(|e| AbiError::new("invalid_state", e.to_string()));
    }
    serde_json::from_value(state).map_err(|e| AbiError::new("invalid_state", e.to_string()))
}

export_plugin!(Catan);
