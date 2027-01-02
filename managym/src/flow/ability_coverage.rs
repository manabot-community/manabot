//! Catalog attribution for the bounded conformance runner. No rules state owns
//! these counters, and search clones run with the sink disabled.

use std::collections::BTreeMap;

use serde::Serialize;

use super::{
    cast_permission::PlayRoute,
    decision::{Execution, RootCompletion},
    game::Game,
    proposed_event::{ProposedEvent, ReplacementId},
};
use crate::{
    agent::action::Action,
    cards::content_pack::default_content_pack,
    state::{
        ability::{Effect, EffectValue, GrantKey},
        card::{
            AbilityRating, ActivatedAbilityDefinition, CardDefId, EffectiveActivation,
            PrintedCharacteristics, SpellProfile,
        },
        game_object::{ObjectId, PermanentId, PublicId},
        permission::PlayKeyword,
        stack_object::StackObject,
        zone::ZoneType,
    },
};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum AbilityKind {
    Spell,
    Adventure,
    Omen,
    Prepared,
    Activated,
    Triggered,
    Mana,
    TriggeredMana,
    Replacement,
    Static,
    Keyword,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct CoverageKey(pub CardDefId, pub AbilityKind, pub usize);

pub(crate) fn has_spell_program(id: CardDefId) -> bool {
    let pack = default_content_pack();
    let front = pack.card_of_face(id);
    pack.definition(id).is_some_and(|face| {
        (!face.spell_effects.is_empty() || face.types.is_instant_or_sorcery())
            && (id == front
                || pack
                    .definition(front)
                    .is_some_and(|card| card.casts_back_face()))
    })
}

fn spell_key(
    definition: CardDefId,
    profile: SpellProfile,
    from_prepared: bool,
) -> Option<CoverageKey> {
    let kind = match profile {
        SpellProfile::Adventure => AbilityKind::Adventure,
        SpellProfile::Omen => AbilityKind::Omen,
        _ if from_prepared => AbilityKind::Prepared,
        _ => AbilityKind::Spell,
    };
    if kind == AbilityKind::Spell && !has_spell_program(definition) {
        return None;
    }
    Some(CoverageKey(definition, kind, 0))
}

pub(crate) fn keyword_trigger_slots(
    face: &PrintedCharacteristics,
) -> impl DoubleEndedIterator<Item = usize> + '_ {
    // ContentPack::register appends these rules in static-slot order.
    face.statics
        .iter()
        .enumerate()
        .flat_map(|(slot, ability)| std::iter::repeat_n(slot, ability.keyword_triggers().len()))
}

fn printed_trigger_key(definition: CardDefId, index: usize) -> CoverageKey {
    default_content_pack()
        .definition(definition)
        .and_then(|face| {
            let from_end = face.abilities.len().checked_sub(index + 1)?;
            keyword_trigger_slots(face).rev().nth(from_end)
        })
        .map_or(
            CoverageKey(definition, AbilityKind::Triggered, index),
            |slot| CoverageKey(definition, AbilityKind::Static, slot),
        )
}

#[derive(Clone, Copy, Debug, Default, Serialize)]
pub(crate) struct AbilityCounts {
    pub stacked: u64,
    pub resolved: u64,
    pub applied: u64,
}

impl AbilityCounts {
    pub(crate) fn accumulate(&mut self, other: Self) {
        self.stacked += other.stacked;
        self.resolved += other.resolved;
        self.applied += other.applied;
    }
}

#[derive(Clone, Debug, Default)]
pub(crate) struct AbilityCoverageSink {
    pub counts: BTreeMap<CoverageKey, AbilityCounts>,
    pub abilities: BTreeMap<PublicId, CoverageKey>,
    spells: BTreeMap<ObjectId, CoverageKey>,
    pub mana_bonus: Option<CoverageKey>,
    pub mana_activations: BTreeMap<(PermanentId, usize), CoverageKey>,
    pub mana_output: BTreeMap<ObjectId, CoverageKey>,
}

impl AbilityCoverageSink {
    pub(crate) fn stacked_key(&self, stack: &StackObject) -> Option<CoverageKey> {
        match stack {
            StackObject::Spell(spell) => self.spells.get(&spell.object),
            _ => self.abilities.get(&stack.id()),
        }
        .copied()
    }

    pub(crate) fn count(&mut self, key: CoverageKey) -> &mut AbilityCounts {
        self.counts.entry(key).or_default()
    }

    pub(crate) fn mana(&mut self, key: CoverageKey) {
        let counts = self.count(key);
        counts.stacked += 1;
        counts.resolved += 1;
    }

    pub(crate) fn resolve(&mut self, frame: &Execution) {
        let key = match frame.current().resolution_root() {
            Some(RootCompletion::Ability(id)) => self.abilities.remove(id),
            Some(RootCompletion::Spell { object, .. }) => self.spells.remove(object),
            _ => None,
        };
        if let Some(key) = key {
            self.count(key).resolved += 1;
        }
    }
}

impl Game {
    /// Printed mana programs that will count when this fixed source taps.
    pub(super) fn coverage_fixed_mana(&self, permanent: PermanentId) -> Vec<CoverageKey> {
        let Some(source) = self.permanent_object(permanent) else {
            return Vec::new();
        };
        let Some(tap) = self.fixed_tap(permanent) else {
            return Vec::new();
        };
        let view = self.layer_view(permanent);
        if let Some(index) = tap.activation {
            return self
                .coverage_activation(source, index, &view.activated_abilities[index])
                .into_iter()
                .collect();
        }
        let Some(face) = self.coverage_face(source) else {
            return Vec::new();
        };
        let printed = default_content_pack().definition(face).unwrap();
        printed
            .mana_abilities
            .iter()
            .enumerate()
            .filter(|(_, ability)| view.mana_abilities.contains(ability))
            .map(|(index, _)| CoverageKey(face, AbilityKind::Mana, index))
            .collect()
    }

    /// Whether an offered action directly calls a printed program of interest.
    /// Events that the action only causes indirectly still belong to trigger matching.
    pub(crate) fn coverage_offer_matches(
        &self,
        action: &Action,
        mut wanted: impl FnMut(CoverageKey) -> bool,
    ) -> bool {
        let key = match *action {
            Action::CastSpell {
                object, profile, ..
            } => {
                let pack = default_content_pack();
                let Some((face, _)) = pack.spell_printing(&self.state[object], profile) else {
                    return false;
                };
                let prepared = self.preparation_source(object).is_some()
                    && matches!(
                        self.resolved_play_route(action),
                        Some(PlayRoute::Grant(key)) if self.grant_by_key(object, key)
                            .is_some_and(|grant| grant.is_keyword(PlayKeyword::Prepared))
                    );
                spell_key(face, profile, prepared)
            }
            Action::ActivateAbility {
                permanent,
                ability_index,
                ..
            } => {
                let view = self.layer_view(permanent);
                let Some(ability) = view.activated_abilities.get(ability_index) else {
                    return false;
                };
                self.permanent_object(permanent)
                    .and_then(|source| self.coverage_activation(source, ability_index, ability))
            }
            Action::ActivateCardAbility {
                object,
                ability_index,
                ..
            } => self.state[object]
                .activated_abilities
                .get(ability_index)
                .and_then(|ability| {
                    let ability = EffectiveActivation::printed(ability_index, ability.clone());
                    self.coverage_activation(object, ability_index, &ability)
                }),
            Action::TapForMana { permanent, .. } => {
                return self.coverage_fixed_mana(permanent).into_iter().any(wanted);
            }
            _ => None,
        };
        key.is_some_and(&mut wanted)
    }

    /// The sink of a game that has coverage on; callers check first.
    pub(super) fn coverage_sink(&mut self) -> &mut AbilityCoverageSink {
        self.ability_coverage
            .as_deref_mut()
            .expect("ability coverage is on")
    }

    pub(super) fn coverage_face(&self, object: ObjectId) -> Option<CardDefId> {
        let face = match self.state.object(object) {
            Ok(object_row) => {
                if object_row.is_face_down() {
                    return None;
                }
                self.copiable_object(object).definition_id
            }
            Err(_) => self.object_lki(object).map_or_else(
                || {
                    self.state
                        .objects
                        .retained_base(object)
                        .map(|(base, _)| base)
                },
                |lki| {
                    Some(
                        lki.copiable
                            .as_ref()
                            .and_then(|value| value.definition_id)
                            .unwrap_or(lki.definition_id),
                    )
                },
            )?,
        };
        default_content_pack().definition(face).map(|_| face)
    }

    pub(super) fn coverage_grant(&self, grant: GrantKey) -> Option<CoverageKey> {
        let index = grant.static_slot()?;
        let permanent = grant.grantor()?;
        let source = self
            .permanent_object(permanent)
            .or_else(|| self.departed_permanent_lki(permanent).map(|lki| lki.object))?;
        let face = self.coverage_face(source)?;
        Some(CoverageKey(face, AbilityKind::Static, index))
    }

    pub(super) fn coverage_activation(
        &self,
        source: ObjectId,
        index: usize,
        ability: &EffectiveActivation,
    ) -> Option<CoverageKey> {
        if let Some(grant) = ability.acquired {
            return self.coverage_grant(grant.key);
        }
        let face = self.coverage_face(source)?;
        let printed = default_content_pack().definition(face)?;
        // The viewed index is primary when it identifies the printed program.
        // Layers specialize fixed mana outputs using the permanent's entry
        // choice. Compare the same specialization, not just the raw effects.
        let same_program = |entry: &ActivatedAbilityDefinition| {
            if entry.costs != ability.costs {
                return false;
            }
            if entry.effects == ability.effects {
                return true;
            }
            if !matches!(
                entry.effects.in_modes(&[]).next(),
                Some(Effect::AddOneColorManaValue {
                    amount: EffectValue::Fixed(_),
                    ..
                })
            ) {
                return false;
            }
            let Some(permanent) = self.state.permanent_of(source) else {
                return false;
            };
            let mut specialized = entry.clone();
            specialized.resolve_fixed_entry_mana(
                self.state.permanents[permanent]
                    .as_ref()
                    .and_then(|row| row.chosen.as_deref()),
            );
            specialized.effects == ability.effects
        };
        let index = if printed
            .activated_abilities
            .get(index)
            .is_some_and(same_program)
        {
            index
        } else {
            printed.activated_abilities.iter().position(same_program)?
        };
        Some(CoverageKey(face, AbilityKind::Activated, index))
    }

    /// Remember which printed ability a new activation on the stack came from.
    pub(super) fn coverage_activated(
        &mut self,
        id: PublicId,
        source: ObjectId,
        index: usize,
        ability: &EffectiveActivation,
    ) {
        if self.ability_coverage.is_none() {
            return;
        }
        if let Some(key) = self.coverage_activation(source, index, ability) {
            self.coverage_sink().abilities.insert(id, key);
        }
    }

    /// The printed ability a printed replacement or prevention counts against.
    pub(super) fn coverage_replacement(
        &self,
        identity: ReplacementId,
        event: &ProposedEvent,
    ) -> Option<CoverageKey> {
        if !identity.static_ability {
            let face = match event {
                ProposedEvent::ZoneMove {
                    object_id,
                    from,
                    to: ZoneType::Battlefield,
                    entry,
                } if *object_id == identity.source => {
                    let entrant = entry.prospective_object(self, *object_id, *from)?;
                    if entrant.is_face_down() {
                        return None;
                    }
                    entrant.definition_id
                }
                _ => identity
                    .copy_definition
                    .or_else(|| self.coverage_face(identity.source))?,
            };
            return Some(CoverageKey(
                face,
                AbilityKind::Replacement,
                identity.definition_index,
            ));
        }
        let (source, slot) =
            self.coverage_static_source(identity.source, identity.definition_index)?;
        let face = self.coverage_face(source)?;
        let printed = default_content_pack().definition(face)?.statics.get(slot)?;
        (printed.coverage_rating() == AbilityRating::Application).then_some(CoverageKey(
            face,
            AbilityKind::Static,
            slot,
        ))
    }

    /// Count a spell or ability put on the stack; the caller checks coverage is on.
    pub(super) fn coverage_stack(&mut self, stack: &StackObject) {
        let key = match stack {
            StackObject::Spell(spell) => {
                let Some(key) = spell_key(
                    spell.source_definition_id,
                    spell.profile,
                    spell.from_prepared,
                ) else {
                    return;
                };
                let sink = self.coverage_sink();
                sink.spells.insert(spell.object, key);
                sink.count(key).stacked += 1;
                return;
            }
            StackObject::TriggeredAbility(ability) => match ability.acquired {
                Some(grant) => self.coverage_grant(grant),
                None if ability.inline.is_none() => ability
                    .source_definition_id
                    .map(|id| printed_trigger_key(id, ability.ability_index)),
                None => None,
            },
            StackObject::ActivatedAbility(_) => self.coverage_sink().stacked_key(stack),
        };
        if let Some(key) = key {
            let sink = self.coverage_sink();
            sink.abilities.insert(stack.id(), key);
            sink.count(key).stacked += 1;
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::flow::decision::{Frame, ReturnAction};
    use std::sync::Arc;

    use super::*;
    use crate::state::{
        ability::{Actor, Condition, Effect, TriggerCondition, TriggeredAbility, TurnStep},
        game_object::{AbilitySource, PlayerId},
        player::PlayerConfig,
        stack_object::{TriggerOccurrence, TriggeredAbilityOnStack},
        zone::ZoneType,
    };

    #[test]
    fn event_completion_credits_the_parent_once() {
        let mut sink = AbilityCoverageSink::default();
        let key = CoverageKey(CardDefId(1), AbilityKind::Triggered, 0);
        sink.abilities.insert(PublicId(7), key);
        let player = PlayerId(0);
        let mut frame = Frame::new(player, vec![]).with_root(RootCompletion::Ability(PublicId(7)));
        let parent = frame.clone();
        frame.complete_with_event(crate::flow::event::GameEvent::Connived { player });
        let mut payment = frame.clone();
        payment.push(Frame::new(player, vec![]), ReturnAction::ResolutionPayment);
        payment.complete_with_event(crate::flow::event::GameEvent::Scried { player, bottom: 0 });
        sink.resolve(&payment);
        assert!(sink.abilities.contains_key(&PublicId(7)));
        sink.resolve(&frame);
        assert_eq!(sink.counts[&key].resolved, 1);
        sink.resolve(&parent);
        assert_eq!(sink.counts[&key].resolved, 1);
    }

    #[test]
    fn transforming_aura_only_has_a_spell_on_the_front() {
        let pack = default_content_pack();
        let front = pack.definition_id("Radiant Grace").unwrap();
        assert!(has_spell_program(front));
        assert!(!has_spell_program(pack.back_face_row(front).unwrap().0));
    }

    #[test]
    fn static_markers_without_resolution_programs_are_listed() {
        use crate::state::card::StaticAbility;
        for ability in [
            StaticAbility::Toxic(1),
            StaticAbility::Reconfigure,
            StaticAbility::Splice {
                onto: Box::default(),
                cost: Box::new(crate::state::ability::PaymentCost::Life(1)),
            },
        ] {
            assert_eq!(ability.coverage_rating(), AbilityRating::Listed);
        }
    }

    #[test]
    fn keyword_triggers_keep_their_printed_static_slot() {
        use crate::state::card::{AbilityRating, StaticAbility};

        let pack = default_content_pack();
        let koma = pack.definition_id("Koma, World-Eater").unwrap();
        assert_eq!(
            printed_trigger_key(koma, 0),
            CoverageKey(koma, AbilityKind::Triggered, 0)
        );
        assert_eq!(
            printed_trigger_key(koma, 1),
            CoverageKey(koma, AbilityKind::Static, 1)
        );

        let vanishing = StaticAbility::Vanishing(3);
        assert_eq!(vanishing.coverage_rating(), AbilityRating::Resolution);
        let mut face = PrintedCharacteristics::default();
        face.add_static(StaticAbility::CantBeCountered);
        face.add_static(vanishing);
        assert_eq!(keyword_trigger_slots(&face).collect::<Vec<_>>(), [1, 1]);
    }

    #[test]
    fn only_basic_land_subtypes_grant_intrinsic_mana() {
        use crate::state::{
            card::{AbilityRating, StaticAbility, StaticScope, StaticTypeGrant},
            effect::Modification,
        };
        for (name, rating) in [
            ("Island", AbilityRating::Resolution),
            ("Elf", AbilityRating::Listed),
        ] {
            for ability in [
                StaticAbility::continuous(
                    StaticScope::This,
                    None,
                    vec![Modification::AddSubtypes(vec![name.into()])],
                ),
                StaticAbility::TypeGrant(StaticTypeGrant {
                    scope: StaticScope::This,
                    types: vec![],
                    subtypes: vec![name.into()],
                    condition: None,
                }),
            ] {
                assert_eq!(ability.coverage_rating(), rating);
                assert_eq!(
                    ability.grants_mana_ability(),
                    rating == AbilityRating::Resolution
                );
            }
        }
    }

    #[test]
    fn spell_copy_grants_rate_the_printed_static_for_resolution() {
        use crate::state::card::AbilityRating;
        let pack = default_content_pack();
        for name in ["Silverquill, the Disputant", "Raiding Schemes"] {
            let card = pack.definition(pack.definition_id(name).unwrap()).unwrap();
            assert_eq!(
                card.statics[0].coverage_rating(),
                AbilityRating::Resolution,
                "{name}"
            );
        }
    }

    #[test]
    fn copied_attached_activation_keeps_the_grantors_printed_slot() {
        use crate::state::game_object::{AttachmentTarget, Target};

        let player = PlayerId(0);
        let deck = [
            ("Gray Ogre".into(), 4),
            ("Splinter Twin".into(), 4),
            ("Forest".into(), 32),
        ]
        .into();
        let mut game = Game::new(
            vec![
                PlayerConfig::new("one", deck),
                PlayerConfig::new("two", [("Forest".into(), 40)].into()),
            ],
            24301,
            true,
        );
        let ogre = game
            .scenario_force_battlefield(player, "Gray Ogre", true)
            .unwrap();
        let aura = game
            .scenario_force_battlefield(player, "Splinter Twin", true)
            .unwrap();
        let source = game.permanent_object(ogre).unwrap();
        let grantor = game.permanent_object(aura).unwrap();
        game.state.permanents[aura].as_mut().unwrap().attached_to =
            Some(AttachmentTarget::Permanent(source));
        game.ability_coverage = Some(Box::default());
        let ability = game.characteristics(ogre).activated_abilities[0].clone();
        let bound =
            crate::state::bound_program::BoundProgram::captured(ability.effects.clone(), &[])
                .unwrap();
        let stacked = game
            .prepare_activated_ability(player, ogre, 0, ability, bound, 0, false)
            .unwrap();
        let original = Target::StackAbility(stacked.id);
        game.push_to_stack(StackObject::ActivatedAbility(stacked));
        game.copy_stack_object(original, player, &[], None).unwrap();
        let key = CoverageKey(game.state[grantor].definition_id, AbilityKind::Static, 0);
        let counts = &game.ability_coverage.as_ref().unwrap().counts;
        assert_eq!(counts.len(), 1);
        assert_eq!(counts[&key].stacked, 2);
    }

    #[test]
    fn a_game_ending_instruction_counts_as_a_resolution() {
        let decks = ["one", "two"]
            .into_iter()
            .map(|name| PlayerConfig::new(name, [("Forest".into(), 24)].into()))
            .collect::<Vec<_>>();
        let mut game = Game::new(decks, 24301, true);
        game.ability_coverage = Some(Box::default());
        let player = PlayerId(0);
        let source = game.state.zones.zone_objects(ZoneType::Hand, player)[0];
        let face = game.state[source].definition_id;
        let key = CoverageKey(face, AbilityKind::Triggered, 0);
        let mut printing = default_content_pack()
            .definition(face)
            .unwrap()
            .printed
            .as_ref()
            .clone();
        printing.abilities.push(TriggeredAbility {
            condition: TriggerCondition::beginning_of(TurnStep::Upkeep, Actor::You),
            intervening_if: None,
            program: vec![Effect::WinGame].into(),
        });
        let id = game.state.id_gen_mut().next_id();
        let printing = Arc::new(printing);
        game.push_to_stack(StackObject::TriggeredAbility(TriggeredAbilityOnStack {
            bound: crate::state::bound_program::BoundProgram::printed_trigger(
                &printing,
                0,
                &[],
                None,
            )
            .unwrap(),
            source_face: Some(printing),
            source_transforms: 0,
            id,
            source_definition_id: Some(face),
            answers: Default::default(),
            occurrence: TriggerOccurrence {
                program: true,
                ..TriggerOccurrence::new(player, Some(AbilitySource::exact(source)), 0)
            },
        }));
        game.resolve_top_of_stack().unwrap();
        assert!(game.is_game_over());
        let counts = game.ability_coverage.as_ref().unwrap().counts[&key];
        assert_eq!((counts.stacked, counts.resolved), (1, 1));
    }

    #[test]
    fn an_intervening_if_can_stack_without_resolving() {
        let decks = ["one", "two"]
            .into_iter()
            .map(|name| PlayerConfig::new(name, [("Forest".into(), 24)].into()))
            .collect::<Vec<_>>();
        let mut game = Game::new(decks, 24301, true);
        game.ability_coverage = Some(Box::default());
        let player = PlayerId(0);
        let source = game.state.zones.zone_objects(ZoneType::Hand, player)[0];
        let face = game.state[source].definition_id;
        let key = CoverageKey(face, AbilityKind::Triggered, 0);
        for condition in [
            Condition::AnyGraveyardAtLeast { count: 1 },
            Condition::Always,
        ] {
            let mut printing = default_content_pack()
                .definition(face)
                .unwrap()
                .printed
                .as_ref()
                .clone();
            printing.abilities.push(TriggeredAbility {
                condition: TriggerCondition::beginning_of(TurnStep::End, Actor::You),
                intervening_if: Some(condition),
                program: vec![Effect::gain_life(1)].into(),
            });
            let id = game.state.id_gen_mut().next_id();
            let printing = Arc::new(printing);
            game.push_to_stack(StackObject::TriggeredAbility(TriggeredAbilityOnStack {
                bound: crate::state::bound_program::BoundProgram::printed_trigger(
                    &printing,
                    0,
                    &[],
                    None,
                )
                .unwrap(),
                source_face: Some(printing),
                source_transforms: 0,
                id,
                source_definition_id: Some(face),
                answers: Default::default(),
                occurrence: TriggerOccurrence {
                    program: true,
                    ..TriggerOccurrence::new(player, Some(AbilitySource::exact(source)), 0)
                },
            }));
            game.resolve_top_of_stack().unwrap();
            let counts = game.ability_coverage.as_ref().unwrap().counts[&key];
            assert_eq!(counts.resolved, counts.stacked - 1);
        }
    }
}
