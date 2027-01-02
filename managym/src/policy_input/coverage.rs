//! Observation coverage for the policy input’s direct reads from Game. These typed
//! declarations force a decision on schema changes without building an Observation.
use super::{EdgeKind, TextTerm};
use crate::agent::continuation::{ClauseTarget, ContinuationFrame, ManaOutput, VisibleReference};
use crate::agent::observation::{
    ActionOption, ActionSpaceData, CardData, CardTypeData, CastPermissionData, CharacteristicsData,
    ContinuousEffectData, CopyData, EventData, Observation, PermanentData, PlayerData,
    PooledManaClassData, RestrictedManaData, SideboardCardData, SpellData, StackObjectData,
    StackTargetData, TurnData,
};
use crate::agent::shared_effects::{EffectMembership, EffectObject, SharedEffectData};
use crate::decision_view::PendingPrograms;
use crate::flow::turn::PlayerControl;

#[derive(Clone, Copy)]
#[cfg_attr(not(test), allow(dead_code))]
enum Coverage {
    Column(&'static str),
    Program,
    Term(TextTerm),
    EffectNode,
    Edge(EdgeKind),
    Node,
    Definition,
    Derived(&'static str),
    Omitted(&'static str),
}

use Coverage::*;

macro_rules! coverage {
    ($table:ident, $record:ident { $($field:ident => $projection:expr),+ $(,)? }) => {
        const _: fn($record) = |$record { $($field: _,)+ }| {};
        const $table: &[(&str, Coverage)] = &[$((stringify!($field), $projection)),+];
    };
}

// The records below support the viewer, including its public history and
// continuation. Review new fields here even when the graph reads the same
// facts directly from Game. The tables below classify the graph fields.
macro_rules! viewer_fields {
    ($ty:ident { $($field:ident),+ $(,)? }) => {
        const _: fn(&$ty) = |$ty { $($field: _),+ }| {};
    };
}

viewer_fields!(Observation {
    shared_effects,
    continuation,
    decision,
    decklists_closed,
    game_over,
    won,
    turn,
    action_space,
    agent,
    agent_cards,
    agent_sideboard,
    agent_permanents,
    opponent,
    opponent_cards,
    opponent_permanents,
    stack_objects,
    recent_events,
    policy_history,
    decision_memory,
});
viewer_fields!(SharedEffectData {
    effect,
    controller_id,
    source,
    members,
});
viewer_fields!(EffectObject {
    object_id,
    incarnation,
});
viewer_fields!(EffectMembership { target, order });
viewer_fields!(CastPermissionData {
    player_id,
    cost,
    this_turn,
    own_turn_only,
    after_turn,
    source_permanent_id,
    flash,
    any_mana,
    any_color,
    waterbend,
    flashback,
    follows_source_controller,
    harmonize,
    on_adventure,
    adventure_only,
    prepared,
    face_down,
    play_lands,
    pay_life,
    put_lore_counter_on_source,
    until_your_next_end_step,
    until_next_turn_of,
    one_of,
    group_plays,
    condition,
    foretold,
    plotted,
    through_next_turn,
    cost_increase,
    lands_enter_tapped,
    warped,
});
viewer_fields!(PooledManaClassData {
    combat,
    expiry,
    restriction,
    effect,
    mana,
    program,
});
viewer_fields!(RestrictedManaData {
    spells,
    abilities,
    except_nonartifact_spells,
    mana,
});
viewer_fields!(CardTypeData {
    is_castable,
    is_permanent,
    is_non_land_permanent,
    is_non_creature_permanent,
    is_spell,
    is_creature,
    is_land,
    is_planeswalker,
    is_enchantment,
    is_artifact,
    is_kindred,
    is_battle,
    is_conspiracy,
});
viewer_fields!(SideboardCardData {
    candidate_id,
    owner_id,
    registry_key,
    name,
    text_box,
});
viewer_fields!(CopyData {
    registry_key,
    name,
    exceptions,
});
viewer_fields!(ContinuousEffectData {
    program,
    description,
    modification,
    power,
    toughness,
    amount,
    keywords,
    subtypes,
    color,
    duration,
    source_registry_key,
    source_name,
    timestamp,
});
viewer_fields!(StackTargetData {
    kind,
    player_id,
    permanent_id,
    stack_object_id,
    card_id,
});
viewer_fields!(ContinuationFrame {
    effect_execution,
    effect_execution_references,
    effect_execution_description,
    effect_execution_summary,
    program,
    program_description,
    remembered,
    inherited_from,
    attackers,
    trigger_damage,
    source_transforms,
    kind,
    decision,
    parent,
    controller,
    source,
    mode,
    ability,
    kicked,
    spell_profile,
    active_clause,
    targets,
    context,
    sacrifice,
    cost,
    hybrid,
    phyrexian,
    phyrexian_any,
    any_mana,
    mana_remaining,
    lesson,
    waterbend,
    can_decline,
    mana_outputs,
    triggering_amount,
    resolutions_this_turn,
    x,
    division_remaining,
    granted_keywords,
    this_turn,
    until_next_turn,
    until_end_of_next_turn,
    delayed_frequency,
});
viewer_fields!(ClauseTarget {
    reference,
    clause,
    legal_at_resolution_start,
    division,
});
viewer_fields!(VisibleReference {
    object,
    definition,
    player,
});
viewer_fields!(ManaOutput { mode, mana, lesson });
viewer_fields!(ActionSpaceData {
    action_space_type,
    actions,
    focus,
});
viewer_fields!(ActionOption {
    description,
    action_type,
    focus,
    declared,
    mode_index,
    name_definition,
    name_index,
    name_group,
    name_group_artifact_only,
    ability_index,
    continuation_index,
    pays_directly,
    is_mana_ability,
    spell_profile,
    route_mana_value,
    quota_type,
    play_route,
    announces_x,
    division_amount,
});
viewer_fields!(EventData {
    event_type,
    source_kind,
    source_id,
    target_kind,
    target_id,
    amount,
    controller_id,
    from_zone,
    to_zone,
    source_incarnation,
    target_incarnation,
});

coverage!(PENDING, PendingPrograms {
    opening => Derived("opening player facts and bottom prompt"),
    stack => EffectNode,
    delayed => EffectNode,
    turns => Term(TextTerm::ExtraTurn),
    combats => Term(TextTerm::AdditionalCombat),
    controls => EffectNode,
    delegation => Edge(EdgeKind::Answers),
    offered_triggers => Program,
});

coverage!(CONTROL, PlayerControl {
    player => Edge(EdgeKind::Affects),
    controller => Column("viewer_controls"),
    duration => Program,
    active => Term(TextTerm::PlayerControlActive),
    extra_turn_after => Program,
});

coverage!(TURN, TurnData {
    creature_died_this_turn => Derived("either player has a current CreaturesDied history fact"),
    day_night => Program,
    turn_number => Column("turn"),
    phase => Column("phase"),
    step => Column("step"),
    active_player_id => Derived("Player.active"),
    agent_player_id => Derived("Player.is_viewer"),
    last_turn_player_id => Term(TextTerm::WasActiveLastTurn),
});

coverage!(PLAYER, PlayerData {
    companion => Term(TextTerm::RevealedCompanion),
    player_index => Derived("seat relative to Player.is_viewer"),
    id => Node,
    is_agent => Column("is_viewer"),
    is_active => Column("active"),
    life => Column("life"),
    counters => Program,
    zone_counts => Derived("zone nodes and Player hand_count and library_count"),
    graveyard_lessons => Derived("graveyard definitions"),
    combat_mana => Program,
    mana => Program,
    lesson_mana => Program,
    restricted_mana => Program,
    pooled_mana_classes => Program,
    pooled_mana_sources => Program,
    hand_only_until => EffectNode,
    spent_graveyard_types => Term(TextTerm::SpentGraveyardType),
    combat_damage_sources => Term(TextTerm::CombatDamageSource),
    damage_dealt_this_turn => Term(TextTerm::DamageDealtThisTurn),
    damage_sources_this_turn => Term(TextTerm::DamageSourcesThisTurn),
    no_maximum_hand_size => EffectNode,
    enduring_story => Term(TextTerm::EnduringStory),
    citys_blessing => Term(TextTerm::CitysBlessing),
    monarch => Term(TextTerm::Monarch),
    speed => Term(TextTerm::Speed),
    ring_temptations => Term(TextTerm::RingTemptations),
    venture_marker => Term(TextTerm::VentureMarker),
    completed_dungeons => Term(TextTerm::CompletedDungeons),
    hexproof => Derived("effect nodes and player static rules in definitions"),
    known_hand => Node,
    known_library => Node,
    main_counts => Omitted("visible zones and the unseen pool already account for the live inventory"),
    unseen_counts => Node,
    sideboard_counts => Omitted("only remaining sideboard cards can still be accessed"),
    remaining_sideboard_counts => Node,
    keeps_red_mana => EffectNode,
    turn_history => Program,
    noncombat_damage_taken_last_turn => Derived("previous-turn NoncombatDamageTaken count"),
    spells_cast => Derived("current SpellsCast count"),
    spells_cast_from_hand => Derived("current SpellsCastFromHand count"),
    spells_cast_last_turn => Derived("previous-turn SpellsCast count"),
    extra_turns => Term(TextTerm::ExtraTurn),
    extra_turns_begun => Term(TextTerm::ExtraTurnsBegun),
    cast_in_earlier_turn => Term(TextTerm::CastInEarlierTurn),
    names_cast => Term(TextTerm::CastNamed),
    additional_combats => Term(TextTerm::AdditionalCombat),
    additional_upkeep_steps => Term(TextTerm::AdditionalUpkeepSteps),
    additional_end_steps => Term(TextTerm::AdditionalEndSteps),
    effects => EffectNode,
});

coverage!(PERMANENT, PermanentData {
    chosen => Program,
    front_mana_value => Column("mana_value"),
    back_face_up => Definition,
    characteristics => Derived("CharacteristicsData coverage below"),
    object_id => Node,
    owner_id => Column("viewer_owns"),
    is_token => Column("is_token"),
    colors => Term(TextTerm::EffectiveColors),
    color_sources => Omitted("Inspect labels for the effective colors already encoded"),
    keyword_counter_timestamps => Omitted("layered characteristics already resolve timestamp order"),
    transforms => Term(TextTerm::Transforms),
    id => Node,
    registry_key => Definition,
    controller_id => Column("viewer_controls"),
    tapped => Column("tapped"),
    damage => Column("damage"),
    is_summoning_sick => Column("summoning_sick"),
    plus1_counters => Column("plus_one_counters"),
    cant_be_blocked_this_turn => Program,
    is_animated => Derived("shown definition and effective types"),
    has_exile_link => Edge(EdgeKind::Answers),
    exile_if_dies_this_turn => EffectNode,
    attacking => Column("attacking"),
    blocked => Column("blocked"),
    entry_controller_id => Edge(EdgeKind::Answers),
    first_strike_participant => Term(TextTerm::FirstStrikeParticipant),
    dealt_combat_damage => Term(TextTerm::DealtCombatDamage),
    exhausted_abilities => Column("exhausted_abilities"),
    power_up_activations => Term(TextTerm::PowerUpActivations),
    phased_out => Term(TextTerm::PhasedOut),
    designations => Derived("one flag word per Designation"),
    noted_mana_types => Term(TextTerm::NotedManaType),
    class_level => Term(TextTerm::ClassLevel),
    chosen_modes => Term(TextTerm::ChosenMode),
    once_triggers_used => Derived("SpentTrigger programs"),
    once_each_turn_used => Derived("UsedAbility and AbilityTriggered programs"),
    loyalty_activated_this_turn => Term(TextTerm::LoyaltyActivatedThisTurn),
    further_loyalty_activations_this_turn => Term(TextTerm::FurtherLoyaltyActivations),
    granted_firebending => Term(TextTerm::GrantedFirebending),
    toxic => Program,
    temp_subtypes => Term(TextTerm::EffectiveSubtypes),
    counters => Program,
    counters_put_this_turn => Term(TextTerm::CounterPutThisTurn),
    opponent_counters_put_this_turn => Term(TextTerm::CounterPutThisTurn),
    targeted_this_turn => Term(TextTerm::TargetedThisTurn),
    opponent_targeted_this_turn => Term(TextTerm::TargetedThisTurn),
    attached_to => Edge(EdgeKind::Attached),
    name => Term(TextTerm::EffectiveName),
    creature_types => Term(TextTerm::EffectiveSubtypes),
    is_granted_land => Derived("shown definition and effective types"),
    blocking => Edge(EdgeKind::Blocks),
    attacked_permanent => Edge(EdgeKind::Attacks),
    abilities_lost => Term(TextTerm::AbilitiesLost),
    remaining_activated_abilities => Program,
    granted_mana_abilities => Program,
    remaining_activations => Derived("remaining_activated_abilities programs"),
    granted_mana_activations => Derived("granted_mana_abilities programs"),
    hexproof_from => Program,
    cant_be_targeted_by => Program,
    protection_from => Program,
    landwalk => Program,
    face_down => Column("face_down"),
    used_abilities => Term(TextTerm::UsedAbility),
    combat_damage_to_players => Edge(EdgeKind::Answers),
    damaged_permanents => Edge(EdgeKind::Answers),
    crewed_vehicles => Edge(EdgeKind::Answers),
    saddled_mounts => Edge(EdgeKind::Answers),
    chosen_permanents => Edge(EdgeKind::Answers),
    ability_resolutions => Term(TextTerm::AbilityResolved),
    activation_resolutions => Term(TextTerm::AbilityResolved),
    dealt_damage_this_turn => Term(TextTerm::DealtDamageThisTurn),
    damage_received_this_turn => Term(TextTerm::DamageReceivedThisTurn),
    crewers_this_turn => Term(TextTerm::CrewersThisTurn),
    has_dealt_damage => Term(TextTerm::HasDealtDamage),
    has_dealt_damage_this_turn => Term(TextTerm::HasDealtDamageThisTurn),
    tapped_this_turn => Term(TextTerm::TappedThisTurn),
    entered_this_turn => Term(TextTerm::EnteredThisTurn),
    attacked_this_turn => Term(TextTerm::AttackedThisTurn),
    kicked => Column("kicked"),
    cast_with => Term(TextTerm::CastWith),
    effects => EffectNode,
    timestamp => Omitted("layered characteristics already resolve timestamp order"),
    copy => EffectNode,
});

coverage!(CHARACTERISTICS, CharacteristicsData {
    printed_loyalty => Definition,
    printed_defense => Definition,
    name => Definition,
    text_box => Definition,
    power => Column("power"),
    toughness => Column("toughness"),
    is_legendary => Column("is_legendary"),
    is_ally => Term(TextTerm::EffectiveSubtypes),
    is_lesson => Term(TextTerm::EffectiveSubtypes),
    ward_cost => Term(TextTerm::Ward),
    ward_life => Term(TextTerm::Ward),
    ward_program => Term(TextTerm::Ward),
    kicker_cost => Definition,
    card_types => Term(TextTerm::EffectiveCharacteristics),
    keywords => Term(TextTerm::EffectiveCharacteristics),
    mana_cost => Definition,
});

coverage!(CARD, CardData {
    characteristics => Derived("CharacteristicsData coverage above"),
    zone => Column("zone"),
    owner_id => Column("viewer_owns"),
    id => Node,
    registry_key => Definition,
    is_token => Column("is_token"),
    face_down => Column("face_down"),
    cast_permissions => Program,
    x => Omitted("legacy stack-spell JSON field; live non-stack cards have no announced X"),
    graveyard_rank => Column("rank"),
    from_battlefield_this_turn => Term(TextTerm::FromBattlefieldThisTurn),
    put_into_graveyard_this_turn => Term(TextTerm::PutIntoGraveyardThisTurn),
    discarded_this_turn => Term(TextTerm::DiscardedThisTurn),
    drawn_this_turn => Term(TextTerm::DrawnThisTurn),
    counters => Program,
    chosen_creature_type => Program,
    chosen => Program,
    colors => Term(TextTerm::EffectiveColors),
    color_sources => Omitted("Inspect labels for the effective colors already encoded"),
});

coverage!(STACK_OBJECT, StackObjectData {
    combat_damage_to_players => Edge(EdgeKind::Answers),
    source_power => Program,
    paid_amount => Program,
    mana_spent => Program,
    ability_resolutions => Term(TextTerm::AbilityResolved),
    description => Derived("stacked spell or ability instructions and their bindings"),
    stack_object_id => Node,
    kind => Derived("stacked Object or Effect node and its instructions"),
    controller_id => Column("viewer_controls"),
    source_card_registry_key => Definition,
    source_permanent_id => Edge(EdgeKind::Source),
    chosen_mode => Derived("the chosen mode's instructions on the stack"),
    ability_index => Derived("the chosen ability's instructions on the stack"),
    targets => Edge(EdgeKind::Answers),
    x => Column("x"),
    granted_keywords => Term(TextTerm::EffectiveCharacteristics),
    kicked => Column("kicked"),
    cast_with => Term(TextTerm::CastWith),
    additional_cost_count => Program,
    phyrexian_paid_with_life => Term(TextTerm::PhyrexianPaidWithLife),
    spliced_cards => Program,
    sneak_defender => Edge(EdgeKind::Attacks),
    gift_recipient => Edge(EdgeKind::Affects),
    buyback => Term(TextTerm::CastWith),
    evidence_collected => Term(TextTerm::CastWith),
    cast_condition_met => Term(TextTerm::CastConditionMet),
    from_prepared => Column("from_prepared"),
    flash_cleanup_sacrifice => Term(TextTerm::CastWith),
    flashback => Program,
    chosen_creature_type => Program,
    colors => Term(TextTerm::EffectiveColors),
    color_sources => Omitted("Inspect labels for the effective colors already encoded"),
    spell => Derived("SpellData coverage below for stacked Object nodes"),
});

coverage!(SPELL, SpellData {
    object_id => Node,
    owner_id => Column("viewer_owns"),
    registry_key => Definition,
    is_copy => Column("is_copy"),
    has_announced_x => Derived("printed and chosen costs or replicate ability"),
    cast_from_graveyard => Term(TextTerm::CastFrom),
    effective_mana_value => Column("mana_value"),
    characteristics => Derived("CharacteristicsData coverage above"),
});

// Keep type checking the declarations in production builds.
const _: () = {
    let _ = (
        PENDING,
        CONTROL,
        TURN,
        PLAYER,
        PERMANENT,
        CHARACTERISTICS,
        CARD,
        STACK_OBJECT,
        SPELL,
    );
};

#[cfg(test)]
#[test]
fn input_coverage_columns_and_gap_count() {
    use super::nodes::NodeKind;

    let columns: std::collections::HashMap<_, _> =
        super::nodes::columns(true).into_iter().collect();
    let words = super::vocabulary_words();
    let mut omissions = Vec::new();
    for (record, kind, fields) in [
        ("PendingPrograms", NodeKind::Turn, PENDING),
        ("PlayerControl", NodeKind::Effect, CONTROL),
        ("TurnData", NodeKind::Turn, TURN),
        ("PlayerData", NodeKind::Player, PLAYER),
        ("PermanentData", NodeKind::Object, PERMANENT),
        ("CharacteristicsData", NodeKind::Object, CHARACTERISTICS),
        ("CardData", NodeKind::Object, CARD),
        ("StackObjectData", NodeKind::Object, STACK_OBJECT),
        ("SpellData", NodeKind::Object, SPELL),
    ] {
        for &(field, projection) in fields {
            match projection {
                Column(name) => assert!(
                    columns[&kind.word()].iter().any(|column| column.0 == name),
                    "{record}.{field} uses missing policy input column {name}"
                ),
                Term(term) => assert!(words.contains(&term.word())),
                Edge(kind) => assert!(words.contains(&kind.word())),
                Derived(reason) => assert!(!reason.is_empty(), "{record}.{field}"),
                Omitted(reason) => {
                    assert!(!reason.is_empty(), "{record}.{field}");
                    omissions.push((record, field));
                }
                Program | EffectNode | Node | Definition => {}
            }
        }
    }
    for name in ["viewer_controls", "x"] {
        assert!(
            columns[&NodeKind::Effect.word()]
                .iter()
                .any(|column| column.0 == name),
            "StackObjectData uses missing Effect column {name}"
        );
    }
    assert_eq!(omissions.len(), 8, "Policy input omissions: {omissions:?}");
}

#[cfg(test)]
#[test]
fn every_object_history_bit_maps_to_a_input_fact() {
    use super::{admit_words, program, AnswerLabel};
    use crate::{
        agent::effect_execution::ManaSpent,
        flow::history_reads::{HistoryMask, PlayerHistoryFact},
        state::{ability::HistoryTurn, card::Keyword},
    };

    let mut covered = HistoryMask::EMPTY;
    for &(name, bit) in HistoryMask::OBJECT_FACTS {
        use TextTerm::*;
        let words = match bit {
            HistoryMask::FIRST_TAP => vec![TappedThisTurn.word()],
            HistoryMask::DAMAGE_TAKEN => vec![DealtDamageThisTurn.word()],
            HistoryMask::DAMAGE_DEALT => vec![HasDealtDamageThisTurn.word()],
            HistoryMask::DAMAGE_DEALT_LOG => vec![DamageDealtThisTurn.word()],
            HistoryMask::DAMAGE_SOURCES => vec![DamageSourcesThisTurn.word()],
            HistoryMask::DAMAGE_RECEIVED_AMOUNT => vec![DamageReceivedThisTurn.word()],
            HistoryMask::COUNTERS_PUT | HistoryMask::SOURCE_COUNTERS_PUT => {
                vec![CounterPutThisTurn.word()]
            }
            HistoryMask::ATTACKS => vec![AttackedThisTurn.word()],
            HistoryMask::TARGETED_THIS_TURN => vec![TargetedThisTurn.word()],
            HistoryMask::ENTRY | HistoryMask::ENTERED_PERMANENTS => {
                vec![EnteredThisTurn.word()]
            }
            HistoryMask::DAMAGE_PAIRS => vec![AnswerLabel::Damaged.word()],
            HistoryMask::DAMAGE_CONTROLLERS => vec![AnswerLabel::DamagedByController.word()],
            HistoryMask::COMBAT_HITS => {
                vec![
                    AnswerLabel::DealtCombatDamageTo.word(),
                    CombatDamageSource.word(),
                ]
            }
            HistoryMask::CREWED => vec![AnswerLabel::Crewed.word(), CrewersThisTurn.word()],
            HistoryMask::SADDLED => vec![AnswerLabel::Saddled.word()],
            HistoryMask::GRAVEYARD_ARRIVAL => {
                vec![
                    PutIntoGraveyardThisTurn.word(),
                    FromBattlefieldThisTurn.word(),
                ]
            }
            HistoryMask::SOURCE_COMBAT_DAMAGE => vec![DealtCombatDamage.word()],
            HistoryMask::SOURCE_DAMAGE => vec![HasDealtDamage.word()],
            HistoryMask::DISCARDED => vec![DiscardedThisTurn.word()],
            HistoryMask::DRAWN => vec![DrawnThisTurn.word()],
            HistoryMask::DIED_THIS_TURN => vec![CreaturesDiedThisTurn.word()],
            HistoryMask::GRAVEYARD_ORDER => vec![AnswerLabel::Order.word()],
            HistoryMask::MANA_SOURCES => vec![AnswerLabel::Context.word()],
            HistoryMask::MANA_SPENT => program(&ManaSpent {
                amounts: [1, 0, 0, 0, 0, 0],
                entry_counters: 1,
                gains: vec![Keyword::Haste],
                copies: 1,
                cant_be_countered: true,
            })
            .unwrap(),
            _ => panic!("unmapped object history bit {name}"),
        };
        assert!(!covered.reads(bit), "{name}");
        assert!(!words.is_empty(), "{name}");
        admit_words(words).unwrap_or_else(|error| panic!("{name}: {error}"));
        covered = covered.union(bit);
    }
    assert_eq!(covered, HistoryMask::OBJECT_MASK);
    assert_eq!(
        HistoryMask::OBJECT_COUNT,
        PlayerHistoryFact::offset(HistoryTurn::ThisTurn) as usize
    );
}
