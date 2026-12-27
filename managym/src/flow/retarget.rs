//! Copying spells and abilities on the stack (CR 707.10) and changing their
//! targets (CR 115.7).
//!
//! A copy is a new stack object with the original's choices; a copied spell
//! is a new `ObjectKind::Copy` object that ceases to exist off the
//! stack (CR 704.5e), or becomes a token as a permanent spell resolves.
//!
//! New targets are chosen through `Decision::Retarget`, one slot at a time,
//! from the stack object's controller's perspective, but judged as one
//! assignment (CR 115.7e): an unchanged target may stay even if illegal,
//! and every change must be legal and leave each target that was legal
//! still legal. A slot offers a change, or keeping its target, only when
//! some choice for the later slots completes a legal assignment, so swaps
//! and coupled changes are reachable. The stack object keeps its original
//! targets until the last slot is decided; a pending copy joins the stack only then.
//! The final assignment and its targeting events are published together.

use std::sync::Arc;

use crate::{
    cards::content_pack::default_content_pack,
    flow::{
        decision::{Decision, EffectFrame},
        game::Game,
    },
    state::{
        ability::{BoundClause, TargetClauses},
        card::StaticAbility,
        effect::CopyException,
        game_object::{Object, PlayerId, Target},
        stack_object::{Departed, StackObject},
    },
};

/// A live stack object or a copy whose final targets have yet to be chosen.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(untagged)]
pub enum Retargeted {
    Stack(Target),
    Copy(Box<PendingCopy>),
}

/// The original stack choices and the copy's face with exceptions applied.
/// The copy receives its identity when its final targets go on the stack.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct PendingCopy {
    pub(crate) stacked: StackObject,
    #[serde(serialize_with = "serialize_copy_face")]
    pub(crate) face: Option<Object>,
}

impl PendingCopy {
    pub(crate) fn original(&self) -> Target {
        self.stacked.as_target()
    }
}

fn serialize_copy_face<S: serde::Serializer>(
    face: &Option<Object>,
    serializer: S,
) -> Result<S::Ok, S::Error> {
    serde::Serialize::serialize(
        &face
            .as_ref()
            .map(|object| default_content_pack().copiable_values(object)),
        serializer,
    )
}

/// A stack object's targets as a change of targets sees them.
struct TargetChange<'a> {
    stacked: &'a StackObject,
    requirements: TargetClauses<'a>,
    /// Ordered candidates shared by all slots of each used clause.
    candidates: Vec<Option<Vec<Target>>>,
    /// Whether each original target was legal in the original assignment.
    originally_legal: Vec<bool>,
}

impl TargetChange<'_> {
    fn changes(&self, slot: usize) -> impl Iterator<Item = Target> + '_ {
        let inherited = self.stacked.targets()[slot];
        self.stacked
            .target_index(slot)
            .and_then(|i| self.candidates.get(i))
            .and_then(Option::as_deref)
            .unwrap_or_default()
            .iter()
            .copied()
            .filter(move |&target| target != inherited)
    }
}

impl Game {
    pub(crate) fn retargeted_stack_object<'a>(
        &'a self,
        object: &'a Retargeted,
    ) -> Option<&'a StackObject> {
        match object {
            Retargeted::Stack(target) => {
                Some(&self.state.stack_objects[self.stack_index_of(*target)?])
            }
            Retargeted::Copy(copy) => Some(&copy.stacked),
        }
    }

    pub(crate) fn inherited_target(&self, object: &Retargeted, slot: usize) -> Option<Target> {
        self.retargeted_stack_object(object)?
            .targets()
            .get(slot)
            .copied()
    }

    fn target_change<'a>(
        &'a self,
        object: &'a Retargeted,
        first_open: usize,
        replacement: Option<(usize, Target)>,
    ) -> Option<TargetChange<'a>> {
        let stacked = self.retargeted_stack_object(object)?;
        let (face, live) = match object {
            Retargeted::Stack(target) => (None, Some(*target)),
            Retargeted::Copy(copy) => (copy.face.as_ref(), None),
        };
        let requirements = stacked.bound().clauses();
        let controller = stacked.controller();
        // A retargetable object always has a source; only an inherent player ability lacks one.
        let source = stacked.effect_source()?;
        let targeting = self.stack_targeting_source(stacked, face);
        let fits = |target, requirement: BoundClause<'_>| match face {
            Some(face) => self.target_fits_pending_spell_clause(
                target,
                requirement,
                &targeting,
                face,
                stacked.x(),
            ),
            None => self.target_fits_clause(
                target,
                requirement,
                &targeting,
                Some(source),
                stacked.linked_set(),
                stacked.x(),
                stacked.spent(),
                stacked.follows_departure(),
                stacked.context(),
                stacked.triggering_player(),
                stacked.remembered(),
            ),
        };
        let original = stacked.targets();
        // A submitted change needs only its own legality check. Enumerate
        // alternatives for the still undecided suffix only.
        if let Some((slot, target)) = replacement {
            let requirement = requirements.get(stacked.target_index(slot)?).copied()?;
            if target == original[slot]
                || Some(target) == live
                || matches!(target, Target::Player(PlayerId(id)) if id >= self.state.players.len())
                || !fits(target, requirement)
            {
                return None;
            }
        }
        let mut candidates = Vec::new();
        if first_open < original.len() {
            candidates.resize_with(requirements.len(), || None);
        }
        for slot in first_open..original.len() {
            let clause = stacked.target_index(slot)?;
            let Some(&requirement) = requirements.get(clause) else {
                continue;
            };
            candidates[clause].get_or_insert_with(|| {
                self.target_candidates(
                    requirement.spec,
                    controller,
                    Some(self.linked_with(source.object(), stacked.linked_set())),
                )
                // Another slot can take this slot's inherited target (CR 115.7e).
                .filter(|&target| {
                    Some(target) != live && original != [target] && fits(target, requirement)
                })
                .collect()
            });
        }
        let originally_legal = original
            .iter()
            .enumerate()
            .map(|(slot, &target)| {
                stacked
                    .target_index(slot)
                    .and_then(|index| requirements.get(index))
                    .copied()
                    .is_some_and(|requirement| {
                        fits(target, requirement)
                            && self.slot_rules_hold(stacked, requirement, original, slot)
                    })
            })
            .collect();
        Some(TargetChange {
            stacked,
            requirements,
            candidates,
            originally_legal,
        })
    }

    /// Check a slot against the targets already assigned to this and the other clauses.
    fn slot_rules_hold(
        &self,
        stacked: &StackObject,
        requirement: BoundClause<'_>,
        assignment: &[Target],
        slot: usize,
    ) -> bool {
        let clause = requirement.id;
        let target = assignment[slot];
        let others = || {
            stacked
                .answers()
                .clauses
                .iter()
                .copied()
                .zip(assignment.iter().copied())
                .enumerate()
                .filter(move |(other, _)| *other != slot)
                .map(|(_, pair)| pair)
        };
        let mates = others()
            .filter(|(other, _)| *other == clause)
            .map(|(_, target)| target);
        let can_replace =
            self.clause_target_filter(requirement, stacked.controller(), stacked.x(), mates);
        can_replace(target) && self.relation_admits(requirement, target, others())
    }

    /// Whether `slot` of `assignment` is acceptable: a change obeys every
    /// rule, and an unchanged target that was legal stays legal.
    fn slot_acceptable(
        &self,
        change: &TargetChange<'_>,
        assignment: &[Target],
        slot: usize,
    ) -> bool {
        (assignment[slot] == change.stacked.targets()[slot] && !change.originally_legal[slot])
            || change
                .stacked
                .target_index(slot)
                .and_then(|index| change.requirements.get(index))
                .copied()
                .is_some_and(|requirement| {
                    self.slot_rules_hold(change.stacked, requirement, assignment, slot)
                })
    }

    fn assignment_acceptable(&self, change: &TargetChange<'_>, assignment: &[Target]) -> bool {
        (0..assignment.len()).all(|slot| self.slot_acceptable(change, assignment, slot))
    }

    /// Whether some choice for the remaining slots completes `assignment`.
    /// Keeping is tried first, so the usual answer is found at once; each
    /// prefix is pruned by its last slot, as every rule is pairwise or
    /// grows with the clause.
    fn completes(&self, change: &TargetChange<'_>, assignment: &mut Vec<Target>) -> bool {
        let slot = assignment.len();
        if slot == change.stacked.targets().len() {
            // The caller checked the last slot against this full assignment.
            return (0..slot - 1).all(|i| self.slot_acceptable(change, assignment, i));
        }
        for option in std::iter::once(change.stacked.targets()[slot]).chain(change.changes(slot)) {
            assignment.push(option);
            let found = self.slot_acceptable(change, assignment, slot)
                && self.completes(change, assignment);
            assignment.pop();
            if found {
                return true;
            }
        }
        false
    }

    fn candidate_admits_completion(
        &self,
        change: &TargetChange<'_>,
        assignment: &mut Vec<Target>,
        candidate: Target,
        may_keep: bool,
    ) -> bool {
        let slot = assignment.len();
        assignment.push(candidate);
        let valid = if may_keep {
            self.slot_acceptable(change, assignment, slot) && self.completes(change, assignment)
        } else {
            assignment.extend_from_slice(&change.stacked.targets()[slot + 1..]);
            self.assignment_acceptable(change, assignment)
        };
        assignment.truncate(slot);
        valid
    }

    pub(crate) fn retarget_offer(
        &self,
        object: &Retargeted,
        chosen: &[Target],
        may_keep: bool,
    ) -> (Vec<Target>, bool) {
        let Some(change) = self.target_change(object, chosen.len(), None) else {
            return (Vec::new(), false);
        };
        let Some(&inherited) = change.stacked.targets().get(chosen.len()) else {
            return (Vec::new(), false);
        };
        let mut assignment = Vec::with_capacity(change.stacked.targets().len());
        assignment.extend_from_slice(chosen);
        let mut admits =
            |target| self.candidate_admits_completion(&change, &mut assignment, target, may_keep);
        let keep = may_keep && admits(inherited);
        let changes = change
            .changes(chosen.len())
            .filter(|&target| admits(target))
            .collect();
        (changes, keep)
    }

    fn skip_forced_targets(
        &self,
        change: &TargetChange<'_>,
        chosen: &mut Vec<Target>,
        may_keep: bool,
    ) {
        while let Some(&inherited) = change.stacked.targets().get(chosen.len()) {
            if change
                .changes(chosen.len())
                .any(|target| self.candidate_admits_completion(change, chosen, target, may_keep))
            {
                break;
            }
            chosen.push(inherited);
        }
    }

    /// Validate a change (or a decline) and advance past forced slots while
    /// the same board and clause candidates are still available.
    pub(super) fn advance_retarget(
        &self,
        object: &Retargeted,
        chosen: &[Target],
        replacement: Option<Target>,
        may_keep: bool,
    ) -> Option<Vec<Target>> {
        let slot = chosen.len();
        let original = self.retargeted_stack_object(object)?.targets();
        let inherited = *original.get(slot)?;
        let candidate = match replacement {
            Some(target) => target,
            None if may_keep => inherited,
            None => return None,
        };
        let first_open = if may_keep { slot + 1 } else { original.len() };
        let change =
            self.target_change(object, first_open, replacement.map(|target| (slot, target)))?;
        let mut assignment = Vec::with_capacity(original.len());
        assignment.extend_from_slice(chosen);
        if !self.candidate_admits_completion(&change, &mut assignment, candidate, may_keep) {
            return None;
        }
        assignment.push(candidate);
        if may_keep {
            self.skip_forced_targets(&change, &mut assignment, true);
        } else {
            assignment.extend_from_slice(&original[slot + 1..]);
        }
        Some(assignment)
    }

    pub(super) fn start_retarget(
        &mut self,
        player: PlayerId,
        object: Retargeted,
        may_keep: bool,
    ) -> Option<Decision> {
        let mut chosen = Vec::new();
        if !self.retargeted_stack_object(&object)?.targets().is_empty() {
            let change = self.target_change(&object, 0, None)?;
            self.skip_forced_targets(&change, &mut chosen, may_keep);
        }
        self.finish_retarget(player, object, chosen, may_keep)
    }

    pub(super) fn finish_retarget(
        &mut self,
        player: PlayerId,
        object: Retargeted,
        chosen: Vec<Target>,
        may_keep: bool,
    ) -> Option<Decision> {
        let original = self.retargeted_stack_object(&object)?.targets();
        if chosen.len() < original.len() {
            return Some(Decision::Retarget {
                player,
                object,
                chosen,
                may_keep,
            });
        }
        match object {
            Retargeted::Copy(copy) => {
                self.publish_copy(*copy, chosen);
            }
            Retargeted::Stack(target) if may_keep || chosen != original => {
                self.publish_targets(target, chosen)
            }
            Retargeted::Stack(_) => {}
        }
        None
    }

    pub(super) fn choose_copy_targets(
        &mut self,
        object: Target,
        controller: PlayerId,
        exceptions: &[CopyException],
        departed: Option<&Departed>,
    ) -> Option<Decision> {
        let copy = self.prepare_copy(object, controller, exceptions, departed)?;
        self.start_retarget(controller, Retargeted::Copy(Box::new(copy)), true)
    }

    /// Write the final targets of a live object and emit events for its changes.
    fn publish_targets(&mut self, object: Target, targets: Vec<Target>) {
        let index = self
            .stack_index_of(object)
            .expect("retargeted stack object");
        let controller = self.state.stack_objects[index].controller();
        let slots = self.state.stack_objects_mut()[index].targets_mut();
        let targeted: Vec<Target> = targets
            .iter()
            .copied()
            .filter(|target| {
                matches!(target, Target::Permanent(_) | Target::Player(_))
                    && !slots.contains(target)
            })
            .collect();
        slots.copy_from_slice(&targets);
        self.emit_targeted(&targeted, object, controller);
    }

    /// Copy a stack object, keeping its targets (CR 707.10).
    pub(crate) fn copy_stack_object(
        &mut self,
        object: Target,
        controller: PlayerId,
        exceptions: &[CopyException],
        departed: Option<&Departed>,
    ) -> Option<Target> {
        let copy = self.prepare_copy(object, controller, exceptions, departed)?;
        let targets = copy.stacked.targets().to_vec();
        Some(self.publish_copy(copy, targets))
    }

    pub(crate) fn frame_departed(&self, frame: &EffectFrame) -> Option<&Arc<Departed>> {
        let context = frame.context?;
        let id = frame.completion.resolving_ability()?;
        let index = self.stack_index_of(Target::StackAbility(id))?;
        let StackObject::TriggeredAbility(trigger) = &self.state.stack_objects[index] else {
            return None;
        };
        if trigger.context != Some(context) {
            return None;
        }
        trigger.departed.as_ref()
    }

    fn prepare_copy(
        &self,
        original: Target,
        controller: PlayerId,
        exceptions: &[CopyException],
        departed: Option<&Departed>,
    ) -> Option<PendingCopy> {
        let (mut stacked, mut face) = match self.stack_index_of(original) {
            Some(index) => {
                let stacked = &self.state.stack_objects[index];
                let source = match stacked {
                    StackObject::Spell(spell) => Some(self.state[spell.object].clone()),
                    _ => None,
                };
                (stacked.clone(), source)
            }
            None => match (original, departed?) {
                (Target::StackSpell(object), Departed::Spell(saved))
                    if saved.spell.object == object =>
                {
                    let source = Object::from_copiable_values(
                        saved.spell.id,
                        saved.spell.controller,
                        &saved.values,
                    );
                    (StackObject::Spell(saved.spell.clone()), Some(source))
                }
                (Target::StackAbility(_), Departed::Ability(ability))
                    if ability.as_target() == original =>
                {
                    (ability.clone(), None)
                }
                _ => return None,
            },
        };
        // CR 101.2, 707.10: "can't be copied" beats the copying effect.
        if face
            .as_ref()
            .is_some_and(|face| face.statics.contains(&StaticAbility::CantBeCopied))
        {
            return None;
        }
        match &mut stacked {
            StackObject::ActivatedAbility(ability) if ability.cant_be_copied => return None,
            StackObject::Spell(spell) => {
                if !exceptions.is_empty() {
                    let copy = face.as_mut()?;
                    copy.apply_copy_exceptions(exceptions);
                    spell.bound = super::spell_program::bind_spell(
                        copy.definition_id,
                        copy.front_or_inset(Default::default())?,
                        &spell.bound.chosen_modes(),
                        &spell.announced_costs,
                    )?;
                }
                // A copy retains prepare-spell identity (CR 723.3d), but
                // it was never cast (CR 707.10) and does not inherit flashback's
                // exit replacement (CR 702.34a) or spell-bound entry counters.
                spell.cast_from = None;
                spell.announced_costs = spell.announced_costs.for_copy();
                spell.bound.cast_conditions = Default::default();
                spell.spent = spell.spent.without_mana();
                spell
                    .spent
                    .clear_cast_keyword(crate::state::permission::PlayKeyword::Warp);
                spell
                    .spent
                    .clear_cast_keyword(crate::state::permission::PlayKeyword::Dash);
                spell.extra_entry_counters = None;
                // CR 707.10: the copy did not use a casting permission.
                spell.flash_cleanup_sacrifice = false;
                spell.leave_stack = crate::state::permission::LeaveStack::Normal;
                spell.controller = controller;
            }
            StackObject::ActivatedAbility(ability) => ability.controller = controller,
            StackObject::TriggeredAbility(triggered) => triggered.controller = controller,
        }
        Some(PendingCopy { stacked, face })
    }

    fn publish_copy(&mut self, copy: PendingCopy, targets: Vec<Target>) -> Target {
        let PendingCopy { mut stacked, face } = copy;
        let controller = stacked.controller();
        let id = self.state.id_gen_mut().next_id();
        match &mut stacked {
            StackObject::Spell(spell) => {
                spell.object = self.create_spell_copy(
                    face.expect("copiable spell has a face"),
                    id,
                    controller,
                    crate::state::zone::ZoneType::Stack,
                );
                spell.id = id;
            }
            StackObject::ActivatedAbility(ability) => {
                if let Some(sink) = &mut self.ability_coverage {
                    if let Some(key) = sink.abilities.get(&ability.id).copied() {
                        sink.abilities.insert(id, key);
                    }
                }
                ability.id = id;
            }
            StackObject::TriggeredAbility(triggered) => triggered.id = id,
        }
        stacked.targets_mut().copy_from_slice(&targets);
        let target = stacked.as_target();
        self.push_to_stack(stacked);
        self.emit_targeted(&targets, target, controller);
        if let Target::StackSpell(object_id) = target {
            // Only triggers hear it: the stack entry is what everyone sees.
            self.emit_trigger_event(crate::flow::event::GameEvent::SpellCopied {
                object_id,
                controller,
            });
        }
        target
    }

    /// Put each prescribed-target copy on the stack, bottom first.
    pub(super) fn publish_spell_copies(
        &mut self,
        spell: Target,
        controller: PlayerId,
        exceptions: &[CopyException],
        targets: impl IntoIterator<Item = Target>,
        departed: Option<&Departed>,
    ) {
        for target in targets {
            let Some(copy) = self.prepare_copy(spell, controller, exceptions, departed) else {
                break;
            };
            let count = copy.stacked.targets().len();
            self.publish_copy(copy, vec![target; count]);
        }
    }

    /// A prescribed target must fit every announced slot under the
    /// copy's controller and characteristics, even for a departed spell.
    pub(super) fn legal_spell_copy_targets(
        &self,
        spell: Target,
        controller: PlayerId,
        exceptions: &[CopyException],
        candidates: impl IntoIterator<Item = Target>,
        departed: Option<&Departed>,
    ) -> Vec<Target> {
        let Some(PendingCopy {
            stacked,
            face: Some(face),
        }) = self.prepare_copy(spell, controller, exceptions, departed)
        else {
            return Vec::new();
        };
        let slots = stacked.targets().len();
        if slots == 0 {
            return Vec::new();
        }
        let requirements = stacked.bound().clauses();
        let targeting = self.spell_targeting_source(controller, &face);
        candidates
            .into_iter()
            .filter(|&target| {
                let assignment = vec![target; slots];
                (0..slots).all(|slot| {
                    stacked
                        .target_index(slot)
                        .and_then(|index| requirements.get(index))
                        .copied()
                        .is_some_and(|requirement| {
                            self.target_fits_pending_spell_clause(
                                target,
                                requirement,
                                &targeting,
                                &face,
                                stacked.x(),
                            ) && self.slot_rules_hold(&stacked, requirement, &assignment, slot)
                        })
                })
            })
            .collect()
    }
}
