//! The public cost and terms of an exact card's play permission, shared by policy inputs.
use super::observation::CastPermissionData;
use crate::{
    flow::cast_permission::PlayGrant,
    state::{
        card::PrintedCharacteristics,
        game_object::PlayerId,
        mana::{ManaCost, ManaSpending},
        permission::{LeaveStack, PlayCost, PlayDuration, PlayFace, PlayKeyword},
    },
    Game,
};

impl CastPermissionData {
    pub(crate) fn from_grant(
        game: &Game,
        grant: &PlayGrant,
        caster: PlayerId,
        face: &PrintedCharacteristics,
    ) -> Self {
        Self {
            player_id: game.state.players[caster.0].id.0 as i32,
            cost: grant.cast_cost(face),
            this_turn: grant.until == PlayDuration::ThisTurn,
            through_next_turn: grant.until == PlayDuration::ThroughYourNextTurn,
            own_turn_only: grant.terms.own_turn_only,
            after_turn: grant.after_turn(),
            source_permanent_id: grant.source.and_then(|source| {
                game.lookup_current_permanent(source)
                    .ok()
                    .and_then(|id| game.permanent_event_ref(id))
                    .map(|object| object.entity.0 as i32)
            }),
            flash: grant.terms.flash,
            any_mana: grant.terms.spending == Some(ManaSpending::AnyType),
            any_color: grant.terms.spending == Some(ManaSpending::AnyColor),
            waterbend: grant.terms.cost == PlayCost::WaterbendManaValue,
            foretold: grant.is_keyword(PlayKeyword::Foretold),
            plotted: grant.is_keyword(PlayKeyword::Plot),
            follows_source_controller: grant.follows_source_controller(),
            flashback: grant.terms.leave_stack == LeaveStack::Exile
                && !grant.is_keyword(PlayKeyword::Harmonize),
            harmonize: grant.is_keyword(PlayKeyword::Harmonize),
            on_adventure: grant.is_keyword(PlayKeyword::Adventure),
            adventure_only: grant.terms.face == PlayFace::AdventureOnly,
            prepared: grant.is_keyword(PlayKeyword::Prepared),
            face_down: !grant.is_keyword(PlayKeyword::Foretold)
                && game.is_face_down_in_exile(grant.object),
            play_lands: grant.terms.play_lands,
            pay_life: grant.terms.cost == PlayCost::PayLifeManaValue,
            put_lore_counter_on_source: grant.terms.condition
                == Some(
                    crate::state::ability::Condition::PutCounterOnSourceThisTurn {
                        kind: Some(crate::state::permanent::CounterKind::Lore),
                    },
                )
                && grant.source.is_some_and(|source| {
                    game.state.turn.put_counter_on(
                        caster,
                        source,
                        Some(crate::state::permanent::CounterKind::Lore),
                    )
                }),
            until_your_next_end_step: grant.until == PlayDuration::UntilYourNextEndStep,
            until_next_turn_of: (grant.until == PlayDuration::UntilYourNextTurn).then(|| {
                game.state.players[grant.expires_on_turn_of.unwrap_or(grant.player).0]
                    .id
                    .0 as i32
            }),
            one_of: grant
                .group
                .is_some_and(|group| game.state.cast_permissions.plays_left(group) == 1),
            group_plays: grant
                .group
                .map(|group| game.state.cast_permissions.plays_left(group))
                .filter(|plays| *plays > 1),
            condition: grant.terms.condition.as_ref().map(|condition| {
                crate::agent::ability_description::condition_text("permanent", condition)
            }),
            cost_increase: grant.terms.cost_increase.clone(),
            lands_enter_tapped: grant.terms.lands_enter_tapped,
            warped: grant.terms.warped,
        }
    }
}

/// Grant terms added after the positional tuple, each omitted when unset.
#[derive(Default, PartialEq, serde::Serialize)]
pub(crate) struct PlayGrantExtension<'a> {
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) any_color: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) prepared: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) face_down: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) condition: Option<&'a str>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) play_lands: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) pay_life: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) put_lore_counter_on_source: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) until_your_next_end_step: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) one_of: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) group_plays: Option<u8>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) cost_increase: Option<&'a ManaCost>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) lands_enter_tapped: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) warped: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) plotted: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) harmonize: bool,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub(crate) adventure_only: bool,
    /// Whether the player whose next turn ends the grant is the viewer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) until_next_turn_of: Option<bool>,
}
