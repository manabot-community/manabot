//! Sparse facts read from the live game.
use super::{
    answer, fact, field, number, program, variant, AnswerLabel, PolicyInputError, Program,
    Projection, TextTerm, TokenKind,
};
use crate::state::stack_object::AdditionalCostKind;
use crate::{
    agent::effect_execution::ManaSpent,
    cards::tokens::public_activation,
    flow::{
        cast_permission::PlayRoute,
        history_reads::{HistoryMask, PlayerHistoryFact},
        statics::Characteristics,
        turn::{AdditionalPhase, Bending, TurnState},
    },
    state::{
        ability::{
            AbilitySet, AbilitySlot, Aggregate, ContextMask, DamageKind, EffectValue, HistoryTurn,
            ObjectProperty, ObjectSelector, TurnCount,
        },
        card::{CardDefId, CardType},
        game_object::{ObjectId, PermanentId, PlayerId, PublicId, Target},
        permanent::{ActivationLimits, PermanentHistoryFlag},
        stack_object::StackObject,
        zone::ZoneType,
    },
    Game,
};
use std::{
    cell::OnceCell,
    collections::{BTreeSet, HashMap},
};

fn flag(programs: &mut Vec<Program>, enabled: bool, term: TextTerm) {
    if enabled {
        programs.push(vec![term.word()]);
    }
}

pub(super) fn graveyard_card_programs(
    turn: &TurnState,
    object: ObjectId,
    reads: HistoryMask,
    programs: &mut Vec<Program>,
) {
    let (arrived, from_battlefield, discarded) = reads.visible_arrival(turn, object);
    flag(programs, arrived, TextTerm::PutIntoGraveyardThisTurn);
    flag(
        programs,
        from_battlefield,
        TextTerm::FromBattlefieldThisTurn,
    );
    flag(programs, discarded, TextTerm::DiscardedThisTurn);
}

pub(super) fn source_power_program(
    evaluate: impl FnOnce(&EffectValue) -> i32,
) -> Result<Program, PolicyInputError> {
    let value = ObjectSelector::This.property(ObjectProperty::Power, Aggregate::Sum);
    program(&(&value, evaluate(&value)))
}

pub(super) fn stack_object_programs(
    game: &Game,
    item: &StackObject,
    reads: HistoryMask,
    programs: &mut Vec<Program>,
) -> Result<(), PolicyInputError> {
    match item {
        StackObject::Spell(spell) => {
            if let Some(zone) = spell.cast_from.filter(|&zone| zone != ZoneType::Hand) {
                programs.push(fact(TextTerm::CastFrom, program(&zone)?));
            }
            let spent = &spell.spent;
            if let Some(keyword) = spent.cast_keyword() {
                programs.push(fact(TextTerm::CastWith, program(&keyword)?));
            }
            let paid = game.stack_compleated_payment(item);
            if paid > 0 {
                programs.push(fact(
                    TextTerm::PhyrexianPaidWithLife,
                    number(i32::from(paid)),
                ));
            }
            let units = spent.mana();
            if !units.is_empty()
                && (reads.reads(HistoryMask::MANA_SPENT)
                    || units.iter().any(|unit| unit.effect.is_some()))
            {
                programs.push(program(&ManaSpent::of(spent))?);
            }
        }
        StackObject::ActivatedAbility(ability) => {
            if let Some(paid) = game.stack_paid_amount(item) {
                programs.push(program(&paid)?);
            }
            departed_source_programs(
                game,
                item,
                ability.source_object(),
                ability.ability_key(),
                programs,
            )?;
        }
        StackObject::TriggeredAbility(trigger) => {
            if let Some(source) = trigger.source_object() {
                departed_source_programs(game, item, source, trigger.ability_key(), programs)?;
            }
        }
    }
    if let Some((value, count)) = game.stack_additional_count(item) {
        if count > 1 || value == EffectValue::TimesAdditionalCostPaid(AdditionalCostKind::Squad) {
            programs.push(program(&(value, count))?);
        }
    }
    if let Some(power) = game.stack_source_power(item) {
        programs.push(source_power_program(|_| power)?);
    }
    Ok(())
}

pub(super) fn player_programs(
    game: &Game,
    seat: PlayerId,
    reads: HistoryMask,
    programs: &mut Vec<Program>,
) -> Result<(), PolicyInputError> {
    let turn = &game.state.turn;
    let player = &game.state.players[seat.0];
    for counter in player.counters.iter() {
        programs.push(program(&counter)?);
    }
    if let Some(companion) = player.companion {
        programs.push(vec![
            TextTerm::RevealedCompanion.word(),
            (
                TokenKind::DefinitionRef as u16,
                companion.definition.0 as i32,
            ),
        ]);
    }
    flag(programs, player.enduring_story, TextTerm::EnduringStory);
    flag(programs, player.citys_blessing, TextTerm::CitysBlessing);
    flag(
        programs,
        game.state.monarch == Some(seat),
        TextTerm::Monarch,
    );
    if player.ring_temptations > 0 {
        programs.push(fact(
            TextTerm::RingTemptations,
            number(player.ring_temptations as i32),
        ));
    }
    if player.speed > 0 {
        programs.push(fact(TextTerm::Speed, number(i32::from(player.speed))));
    }
    if let Some((dungeon, room)) = player.dungeon.current {
        let mut marker = number(dungeon as i32);
        marker.extend(number(i32::from(room)));
        programs.push(fact(TextTerm::VentureMarker, marker));
    }
    if player.dungeon.completed != 0 {
        programs.push(fact(
            TextTerm::CompletedDungeons,
            number(i32::from(player.dungeon.completed)),
        ));
    }
    flag(
        programs,
        turn.history[seat.0].speed_trigger_fired,
        TextTerm::SpeedTriggerFired,
    );
    flag(
        programs,
        turn.last_turn_player() == Some(seat),
        TextTerm::WasActiveLastTurn,
    );
    for which_turn in [HistoryTurn::ThisTurn, HistoryTurn::LastTurn] {
        if !reads.reads_player_history(which_turn) {
            continue;
        }
        player_history(programs, reads, turn, which_turn, seat)?;
    }
    if reads.reads(HistoryMask::COMBAT_HITS) {
        let mut hits = BTreeSet::new();
        for hit in turn
            .combat_hit_sources
            .iter()
            .filter(|hit| hit.player == seat)
        {
            let facts = &hit.source.battlefield;
            let mut text = fact(TextTerm::CombatDamageSource, program(&facts.is_legendary)?);
            text.extend(program(&(
                &facts.types.types,
                &facts.colors,
                &hit.source.creature_types,
            ))?);
            hits.insert(text);
        }
        programs.extend(hits);
    }
    if reads.reads(HistoryMask::DIED_THIS_TURN) {
        // Each death contributes once, including tokens. Use the creature
        // types it showed on the battlefield, without exposing its identity.
        for death in turn
            .died_this_turn()
            .iter()
            .filter(|death| death.controller == seat)
        {
            programs.push(fact(
                TextTerm::CreaturesDiedThisTurn,
                program(&death.creature_types)?,
            ));
        }
    }
    if reads.reads(HistoryMask::DAMAGE_DEALT_LOG) {
        for (combat, colors, amount) in turn.damage_totals(seat) {
            let colors: crate::state::mana::Colors = crate::state::mana::Color::COLORS
                .iter()
                .copied()
                .filter(|color| colors & color.bit() != 0)
                .collect();
            let kind = if combat {
                DamageKind::Combat
            } else {
                DamageKind::Noncombat
            };
            let mut text = fact(TextTerm::DamageDealtThisTurn, number(amount as i32));
            text.extend(program(&(kind, &colors))?);
            programs.push(text);
        }
    }
    if reads.reads(HistoryMask::DAMAGE_SOURCES) {
        let sources = turn.damage_sources(&[seat]);
        if sources > 0 {
            programs.push(fact(
                TextTerm::DamageSourcesThisTurn,
                number(sources as i32),
            ));
        }
    }
    if turn.extra_turns_begun[seat.0] > 0 {
        programs.push(fact(
            TextTerm::ExtraTurnsBegun,
            number(i32::from(turn.extra_turns_begun[seat.0])),
        ));
    }
    flag(
        programs,
        turn.casts.cast_in_earlier_turn[seat.0],
        TextTerm::CastInEarlierTurn,
    );
    // CR 601.2i: "another spell named X" asks the whole game's casts. A name
    // with no catalog row (an inset Adventure half) has no token to show.
    let pack = crate::cards::content_pack::default_content_pack();
    // A name cast twice appears twice (as in `Observation`), so a second
    // cast of the same name differs from the first.
    for (name, times) in &turn.casts.names_cast[seat.0] {
        if let Some(definition) = pack.definition_id(name) {
            for _ in 0..*times {
                programs.push(vec![
                    TextTerm::CastNamed.word(),
                    (TokenKind::DefinitionRef as u16, definition.0 as i32),
                ]);
            }
        }
    }
    for extra in turn
        .extra_turns
        .iter()
        .rev()
        .filter(|extra| extra.player == seat)
    {
        scheduled_program(
            programs,
            TextTerm::ExtraTurn,
            (!extra.during.is_empty()).then_some(&extra.during),
        )?;
    }
    if seat == game.active_player() {
        let phase_start = programs.len();
        let mut has_upkeep_phase = turn.upkeep_only_after.is_some();
        let steps = |term, count: u32| fact(term, number(count.min(i32::MAX as u32) as i32));
        for phase in turn.additional_phases.iter().rev() {
            match phase {
                AdditionalPhase::Combat(combat) => scheduled_program(
                    programs,
                    TextTerm::AdditionalCombat,
                    (combat.attackers.is_some() || combat.follows_main()).then_some(combat),
                )?,
                AdditionalPhase::UpkeepOnly { upkeep_only } => {
                    has_upkeep_phase = true;
                    programs.push(steps(TextTerm::AdditionalUpkeepSteps, *upkeep_only));
                }
            }
        }
        if turn.additional_upkeep_steps > 0 {
            // Keep the old combat-before-repeat order outside CR 500.10.
            let index = if has_upkeep_phase {
                phase_start
            } else {
                programs.len()
            };
            programs.insert(
                index,
                steps(
                    TextTerm::AdditionalUpkeepSteps,
                    turn.additional_upkeep_steps,
                ),
            );
        }
        if turn.additional_end_steps > 0 {
            programs.push(steps(
                TextTerm::AdditionalEndSteps,
                turn.additional_end_steps,
            ));
        }
    }
    Ok(())
}

/// Consecutive turns or combats with identical instructions share one count.
fn scheduled_program<T: serde::Serialize>(
    programs: &mut Vec<Program>,
    term: TextTerm,
    instructions: Option<&T>,
) -> Result<(), PolicyInputError> {
    let tail = instructions.map(program).transpose()?.unwrap_or_default();
    if let Some([previous, (_, count), rest @ ..]) = programs.last_mut().map(Vec::as_mut_slice) {
        if *previous == term.word() && rest == tail {
            *count = count.saturating_add(1);
            return Ok(());
        }
    }
    let mut entry = fact(term, number(1));
    entry.extend(tail);
    programs.push(entry);
    Ok(())
}

fn player_history(
    programs: &mut Vec<Program>,
    reads: HistoryMask,
    turn: &TurnState,
    when: HistoryTurn,
    seat: PlayerId,
) -> Result<(), PolicyInputError> {
    use PlayerHistoryFact::*;
    let Some(histories) = turn.histories(when) else {
        return Ok(());
    };
    let history = &histories[seat.0];
    let mut emit = |mut text: Program, count: Option<u32>| {
        if when == HistoryTurn::LastTurn {
            text.push(variant("HistoryTurn::LastTurn"));
        }
        if let Some(count) = count {
            text.extend(number(count as i32));
        }
        programs.push(text);
    };

    // Counted rules use the same query and token as the card that reads them.
    macro_rules! count {
        ($kind:ident) => {
            if reads.reads_player($kind, when) {
                let value = turn.count(seat, when, TurnCount::$kind);
                if value > 0 {
                    emit(program(&TurnCount::$kind)?, Some(value));
                }
            }
        };
        ($kind:ident, $member:ident) => {
            if history.$member > 0 && reads.reads_player($kind, when) {
                emit(
                    vec![field(stringify!($member))],
                    Some(u32::from(history.$member)),
                );
            }
        };
    }
    count!(PermanentsSacrificed);
    count!(CardsDrawn);
    count!(LifeLost);
    count!(LifeGains, life_gains);
    count!(ManaSpentCasting, mana_spent_casting);
    count!(LifeGained);
    count!(CreaturesDied);
    count!(NontokenCreaturesDied);
    count!(PermanentsLeft, permanents_left);
    count!(NonlandPermanentsLeft, nonland_permanents_left);
    count!(LoyaltyActivations);
    count!(ExhaustActivations, exhaust_abilities_activated);
    count!(CardsDiscarded);
    count!(CardsFromLibraryToGraveyard);
    count!(NoncombatDamageTaken);
    count!(PlusOneCountersPutOnCreatures);
    count!(CountersPutOnCreatures);
    count!(CombatDamageTaken);
    count!(EquipActivations);
    count!(MaxAttackBatchPower, max_attack_batch_power);
    count!(CombatPhases, combat_phases);
    count!(EndSteps, end_steps);
    count!(PostcombatMains, postcombat_mains);
    count!(PlaysOutsideHand);
    count!(PlaysFromExile);
    count!(CardsLeftGraveyard);
    count!(CardsPutIntoExile);
    count!(TokensCreated);
    count!(DilemmasFaced);
    count!(PermanentsReturnedToHand);
    count!(CreaturesLeft);
    count!(CreaturesExiled);
    count!(FoodsSacrificed);
    count!(ArtifactsSacrificed);
    count!(Descended);
    count!(FaceDownPermanentsEntered);
    count!(PermanentsTurnedFaceUp);
    count!(ArtifactsDied);
    count!(CreatureCardsPutIntoGraveyard);
    count!(CrimesCommitted);
    count!(SpellsCast);
    count!(SpellsCastFromHand);

    for (fact, enabled, spelling) in [
        (Attacked, history.attacked, "attacked"),
        (
            AttackedPlayerOrPlaneswalker,
            history.attacked_player_or_planeswalker,
            "attacked_player_or_planeswalker",
        ),
        (LandEntered, history.land_entered, "land_entered"),
        (Warped, history.warped_this_turn, "warped_this_turn"),
    ] {
        if enabled && reads.reads_player(fact, when) {
            emit(vec![field(spelling)], None);
        }
    }
    use crate::state::ability::KeywordAction;
    for (fact, action) in [
        (Scried, KeywordAction::Scry),
        (Surveilled, KeywordAction::Surveil),
        (SearchedLibrary, KeywordAction::Search),
        (Proliferated, KeywordAction::Proliferate),
    ] {
        if history.performed(action) && reads.reads_player(fact, when) {
            emit(program(&action)?, None);
        }
    }
    if history.flipped_coin && reads.reads_player(FlippedCoin, when) {
        emit(vec![field("flipped_coin")], None);
    }
    if history.bent != 0 && reads.reads_player(Bent, when) {
        for kind in Bending::ALL {
            if history.bent & kind as u8 != 0 {
                emit(program(&kind)?, None);
            }
        }
    }
    Ok(())
}

pub(super) fn spent_graveyard_types(game: &Game) -> HashMap<PublicId, Vec<(PlayerId, CardType)>> {
    let mut spent_types: HashMap<_, Vec<_>> = HashMap::new();
    for &(spender, route) in &game.state.cast_permissions.spent_types {
        if let PlayRoute::Static {
            permanent_id,
            kind: Some(kind),
            ..
        } = route
        {
            let kinds = spent_types.entry(permanent_id).or_default();
            if !kinds.contains(&(spender, kind)) {
                kinds.push((spender, kind));
            }
        }
    }
    spent_types
}

#[allow(clippy::too_many_arguments)]
pub(super) fn permanent_programs(
    game: &Game,
    id: PermanentId,
    view: &Characteristics,
    reads: HistoryMask,
    crewers: u32,
    spent_types: &[(PlayerId, CardType)],
    activation_limits: &[OnceCell<ActivationLimits>; 2],
    programs: &mut Vec<Program>,
) -> Result<(), PolicyInputError> {
    let turn = &game.state.turn;
    let permanent = game.state.permanents[id].as_ref().unwrap();
    for (index, action) in turn.skipped_turn_actions().iter().enumerate() {
        if action.source == permanent.object {
            let mut entry = fact(TextTerm::SkippedTurnAction, number(index as i32));
            entry.extend(program(&action.effects)?);
            programs.push(entry);
        }
    }
    if permanent.transforms > 0 {
        programs.push(fact(
            TextTerm::Transforms,
            number(permanent.transforms as i32),
        ));
    }
    flag(
        programs,
        game.state
            .combat
            .as_ref()
            .is_some_and(|combat| combat.first_strikers.contains(&id)),
        TextTerm::FirstStrikeParticipant,
    );
    flag(
        programs,
        permanent.loyalty_activated_this_turn,
        TextTerm::LoyaltyActivatedThisTurn,
    );
    if permanent.further_loyalty_activations_this_turn > 0 {
        programs.push(fact(
            TextTerm::FurtherLoyaltyActivations,
            number(permanent.further_loyalty_activations_this_turn.into()),
        ));
    }
    let damage_history = permanent.history;
    if damage_history != Default::default() {
        for history in damage_history.differences(Default::default()) {
            if reads.reads_permanent(history) || view.source_history_reads.reads_permanent(history)
            {
                let term = match history {
                    PermanentHistoryFlag::TakenThisTurn => TextTerm::DealtDamageThisTurn,
                    PermanentHistoryFlag::DealtCombat => TextTerm::DealtCombatDamage,
                    PermanentHistoryFlag::DealtThisTurn => TextTerm::HasDealtDamageThisTurn,
                    PermanentHistoryFlag::TappedThisTurn => TextTerm::TappedThisTurn,
                    PermanentHistoryFlag::DealtDamage => TextTerm::HasDealtDamage,
                };
                programs.push(vec![term.word()]);
            }
        }
    }
    if reads.reads(HistoryMask::DAMAGE_RECEIVED_AMOUNT) {
        let received = turn.damage_received_by(permanent.object);
        if received > 0 {
            programs.push(fact(
                TextTerm::DamageReceivedThisTurn,
                number(i32::try_from(received).unwrap_or(i32::MAX)),
            ));
        }
    }
    if crewers > 0 {
        programs.push(fact(
            TextTerm::CrewersThisTurn,
            number(i32::try_from(crewers).unwrap_or(i32::MAX)),
        ));
    }
    flag(
        programs,
        reads.reads(HistoryMask::ATTACKS) && turn.attack_count(permanent.object) > 0,
        TextTerm::AttackedThisTurn,
    );
    for &(spender, kind) in spent_types {
        let mut text = fact(TextTerm::SpentGraveyardType, program(&kind)?);
        if spender != permanent.controller {
            text.extend(program(&false)?);
        }
        programs.push(text);
    }
    if !permanent.spent_abilities().is_empty()
        || permanent.loyalty_activated_this_turn
        || view
            .activated_abilities
            .iter()
            .any(|ability| ability.restrictions.power_up || ability.restrictions.once_each_turn)
    {
        let limits = *activation_limits[permanent.controller.0]
            .get_or_init(|| game.activation_limits(permanent.controller));
        for ability in view.activated_abilities.iter() {
            if game.activation_used(permanent, ability, limits) {
                let key = game.activation_key(permanent, ability);
                let spent = permanent
                    .spent_abilities()
                    .iter()
                    .filter(|&&used| used == (key.set, key.slot))
                    .count();
                let used_this_turn = usize::from(
                    ability.restrictions.once_each_turn && game.once_each_turn_spent(key),
                );
                let count = spent.max(used_this_turn);
                ability_use(
                    programs,
                    TextTerm::UsedAbility,
                    count as i32,
                    &public_activation(ability),
                )?;
            }
        }
    }
    for &(set, slot) in permanent.spent_triggers() {
        if let Some(ability) = triggered_ability(game, permanent, view, set, slot.index()) {
            ability_use(programs, TextTerm::SpentTrigger, 1, ability)?;
        }
    }
    for (term, counts) in [
        (
            TextTerm::AbilityResolved,
            &turn.ability_resolutions_this_turn,
        ),
        (TextTerm::AbilityTriggered, &turn.ability_uses_this_turn),
    ] {
        if counts.is_empty() {
            continue;
        }
        let start = crate::state::ability::AbilityKey::printed(permanent.object, CardDefId(0), 0);
        for (key, count) in counts
            .range(start..)
            .take_while(|(key, _)| key.source == permanent.object)
        {
            if let AbilitySlot::Activated(index) = key.slot {
                // A spent activation already reads as `UsedAbility` above.
                let current = key.set
                    == AbilitySet::Printed(game.state[permanent.object].definition_id)
                    && !game.state[permanent.object].is_face_down();
                if let Some(ability) = view
                    .activated_abilities
                    .get(index)
                    .filter(|_| current && term == TextTerm::AbilityResolved)
                {
                    ability_use(programs, term, count as i32, &public_activation(ability))?;
                }
                continue;
            }
            if let AbilitySlot::Static(index) = key.slot {
                let current = key.set
                    == AbilitySet::Printed(game.state[permanent.object].definition_id)
                    && !game.state[permanent.object].is_face_down();
                if let Some(ability) = view.static_abilities.get(index).filter(|_| current) {
                    ability_use(programs, term, count as i32, ability)?;
                }
                continue;
            }
            let index = key.slot.index();
            let ability = triggered_ability(game, permanent, view, key.set, index);
            if let Some(ability) = ability {
                ability_use(programs, term, count as i32, ability)?;
            }
        }
    }
    Ok(())
}

fn departed_source_programs(
    game: &Game,
    item: &StackObject,
    source: ObjectId,
    key: Option<crate::state::ability::AbilityKey>,
    programs: &mut Vec<Program>,
) -> Result<(), PolicyInputError> {
    if game.state.permanent_of(source).is_some() {
        return Ok(());
    }
    let count = key
        .and_then(|key| game.state.turn.ability_resolutions_this_turn.get(&key))
        .unwrap_or(0);
    if count > 0 {
        programs.push(fact(TextTerm::AbilityResolved, number(count as i32)));
    }
    // CR 608.2h. Without a live source edge, the effect carries the
    // counters from the appearance it will consult on resolution.
    if let Some(lki) = game.object_lki(source) {
        if !lki.counters.is_empty() && game.stack_object_reads(item).reads(ContextMask::SOURCE_LKI)
        {
            for counter in lki.counters.iter() {
                programs.push(program(&counter)?);
            }
        }
    }
    Ok(())
}

fn triggered_ability<'a>(
    game: &'a Game,
    permanent: &crate::state::permanent::Permanent,
    view: &'a Characteristics,
    set: AbilitySet,
    index: usize,
) -> Option<&'a impl serde::Serialize> {
    match set {
        AbilitySet::Printed(face) if !game.state[permanent.object].is_face_down() => game
            .source_face(permanent.object, face)
            .and_then(|printed| printed.abilities.get(index)),
        AbilitySet::Printed(_) => None,
        AbilitySet::Acquired(grant) => view
            .triggered_abilities
            .iter()
            .find(|trigger| {
                trigger.acquired.is_some_and(|held| held.key == grant) && trigger.slot == index
            })
            .map(|trigger| &trigger.ability),
    }
}

fn ability_use(
    programs: &mut Vec<Program>,
    term: TextTerm,
    count: i32,
    ability: &impl serde::Serialize,
) -> Result<(), PolicyInputError> {
    let mut text = fact(term, number(count));
    text.extend(program(ability)?);
    programs.push(text);
    Ok(())
}

impl Projection<'_> {
    pub(super) fn combat_history_edges(&mut self) {
        let game = self.view.game;
        let turn = &game.state.turn;
        let mut hits = BTreeSet::new();
        if self.reads.reads(HistoryMask::COMBAT_HITS) {
            for hit in &turn.combat_hit_sources {
                if let Some(&node) = self.cards.get(&hit.source.object) {
                    hits.insert((node, hit.player));
                }
            }
        }
        for (node, seat) in hits {
            self.edge(
                node,
                self.targets[&Target::Player(seat)],
                answer(AnswerLabel::DealtCombatDamageTo),
            );
        }
    }

    pub(super) fn permanent_edges(
        &mut self,
        source: usize,
        objects: impl Iterator<Item = ObjectId>,
        label: AnswerLabel,
    ) {
        let mut targets: Vec<_> = objects
            .filter_map(|object| {
                let id = self.view.game.state.permanent_of(object)?;
                let permanent = self.view.game.state.permanents[id].as_ref()?;
                let &node = self.cards.get(&object)?;
                Some((permanent.id, node))
            })
            .collect();
        targets.sort_unstable();
        for (_, target) in targets {
            self.edge(source, target, answer(label));
        }
    }
}
