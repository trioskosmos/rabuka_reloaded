// Duration helpers + temporary-effect registration.
//
// Extracted from `ability/util.rs` so expiry semantics live in one place.

use crate::core::types::{Duration, TemporaryEffectKind};
#[cfg(feature = "no_std")]
use alloc::string::ToString;

pub fn parse_duration(s: &str) -> Option<Duration> {
    match s {
        "this_turn" => Some(Duration::ThisTurn),
        "live_end" => Some(Duration::LiveEnd),
        "as_long_as" => Some(Duration::AsLongAs),
        "unless" => Some(Duration::Unless),
        "permanent" => Some(Duration::Permanent),
        _ => None,
    }
}

/// True when an effect's duration makes it temporary (set and not `permanent`).
pub fn is_temporary_duration(duration: Option<&str>) -> bool {
    duration.is_some_and(|d| d != "permanent")
}

pub fn push_temporary_effect(
    game_state: &mut crate::game_state::GameState,
    effect_type: TemporaryEffectKind,
    duration: Option<&str>,
    target_player_id: &str,
    description: &str,
    effect_data: Option<crate::core::types::EffectData>,
) {
    if let Some(d) = duration {
        if d != "permanent" {
            let Some(duration) = parse_duration(d) else {
                log::error!(
                    "unsupported duration code '{}' for temporary effect '{}': {}",
                    d,
                    effect_type.as_str(),
                    description
                );
                return;
            };
            game_state
                .temporary_effects
                .push(crate::game_state::TemporaryEffect {
                    effect_type,
                    duration,
                    created_turn: game_state.turn_number,
                    created_phase: game_state.current_phase,
                    target_player_id: target_player_id.to_string(),
                    description: description.to_string(),
                    creation_order: 0,
                    effect_data,
                });
        }
    }
}
