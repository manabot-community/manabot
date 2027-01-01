// combat_actions.rs
// Combat declaration and resolution methods on Game.

use crate::state::ability::Program;
use crate::{
    agent::action::AgentError,
    flow::{
        combat::{AttackTarget, CombatState, DeclarationKind},
        decision::{Decision, Frame, RootCompletion},
        event::{BlockAssignment, BlockerStatus, GameEvent},
        functioning_abilities::StaticSource,
        game::{CombatDamagePass, Game},
        proposed_event::{EventBinding, ProposedDamageTarget, ProposedEvent},
        statics::{Asker, BoardFeature, Characteristics, LayerBoard},
        turn::StepKind,
    },
    state::{
        card::{CreatureRule, Keyword, Restriction, StaticAbility},
        game_object::{ObjectId, PermanentId, PlayerId},
        mana::ManaCost,
    },
};

/// The declarations checked on a fork, in the order they must be made.
pub(super) type AttackCompletion = std::collections::VecDeque<(PermanentId, Option<AttackTarget>)>;

/// The next combat damage choice, before or during assignment to blockers.
#[derive(Debug, PartialEq, Eq)]
pub(crate) struct CombatDamageSplit {
    pub attacker: ObjectId,
    pub blocker: Option<ObjectId>,
    pub minimum: i32,
    pub remaining: i32,
    pub last: bool,
}

/// What one creature may answer in the sequential attack declaration.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum AttackObligation {
    Free,
    MustAttack,
    MustAttackTarget(AttackTarget),
    CantAttack,
}

impl AttackObligation {
    pub(crate) fn must_attack(self) -> bool {
        matches!(self, Self::MustAttack | Self::MustAttackTarget(_))
    }

    pub(crate) fn allows_target(self, target: AttackTarget) -> bool {
        match self {
            Self::Free | Self::MustAttack => true,
            Self::MustAttackTarget(required) => required == target,
            Self::CantAttack => false,
        }
    }
}

impl Game {
    fn creature_rule(
        &self,
        id: PermanentId,
        view: &Characteristics,
        controller: PlayerId,
        wanted: CreatureRule,
    ) -> bool {
        self.player_has(
            controller,
            &crate::state::effect::Modification::CreatureRule(wanted),
        ) || self.effects_on(id).any(|effect| {
            matches!(&effect.modification,
                crate::state::effect::Modification::CreatureRule(rule) if *rule == wanted)
        }) || self
            .try_creature_rules(id, view, controller, |rule| {
                if rule == wanted {
                    std::ops::ControlFlow::Break(())
                } else {
                    std::ops::ControlFlow::Continue(())
                }
            })
            .is_break()
    }

    /// Visits every functioning static creature rule that applies to `id`.
    fn try_creature_rules(
        &self,
        id: PermanentId,
        view: &Characteristics,
        controller: PlayerId,
        mut visit: impl FnMut(CreatureRule) -> std::ops::ControlFlow<()>,
    ) -> std::ops::ControlFlow<()> {
        let board = self.layer_board();
        let mut visit_rule = |source: StaticSource, ability: &StaticAbility| {
            if let StaticAbility::CreatureRule {
                scope,
                rule,
                condition,
            } = ability
            {
                if self.matches_static_scope(
                    scope,
                    source.permanent,
                    source.controller,
                    id,
                    controller,
                    |predicate| super::layers::matches_view(self, id, predicate, view, None),
                ) && condition.as_ref().is_none_or(|condition| {
                    // "As long as this creature has three or more
                    // judgment counters on it" reads its own source.
                    self.condition_holds(
                        condition,
                        source.controller,
                        None,
                        Some(source.object),
                        None,
                    )
                }) {
                    return visit(*rule);
                }
            }
            std::ops::ControlFlow::Continue(())
        };
        if board.has_feature(BoardFeature::SharedCreatureRules) {
            return self.try_for_each_functioning_static(None, visit_rule);
        }
        if !board.has_feature(BoardFeature::SelfCreatureRules) {
            return std::ops::ControlFlow::Continue(());
        }
        // Only "this creature" rules function, and those reach only their
        // own source: read `id`'s statics instead of every source's.
        let (Some(permanent), Some(own)) = (self.state.permanents[id].as_ref(), board.get(id))
        else {
            return std::ops::ControlFlow::Continue(());
        };
        for (index, ability) in
            self.functioning_battlefield_statics(permanent.object, &own.static_abilities)
        {
            let source = StaticSource {
                object: permanent.object,
                permanent: Some(id),
                controller: permanent.controller,
                index,
            };
            visit_rule(source, ability)?;
        }
        std::ops::ControlFlow::Continue(())
    }

    /// What tapping `id` contributes to a crew or saddle cost (CR 702.122a,
    /// 702.171a): power, or toughness and a bonus when static rules say so.
    /// Teamwork and every other tap cost read plain power.
    pub(crate) fn crew_saddle_contribution(
        &self,
        id: PermanentId,
        view: &Characteristics,
        toward: crate::state::payment::Toward,
    ) -> i64 {
        use crate::state::payment::Toward;
        if !matches!(toward, Toward::Crew | Toward::Saddle) {
            return i64::from(view.power);
        }
        let controller = self.live_permanent(id).controller;
        let mut toughness = false;
        let mut bonus = 0i64;
        let _ = self.try_creature_rules(id, view, controller, |rule| {
            match rule {
                CreatureRule::CrewSaddleWithToughness => toughness = true,
                CreatureRule::CrewSaddlePowerBonus(more) => bonus += i64::from(more),
                CreatureRule::CrewPowerBonus(more) if toward == Toward::Crew => {
                    bonus += i64::from(more);
                }
                _ => {}
            }
            std::ops::ControlFlow::Continue(())
        });
        let base = if toughness {
            view.toughness
        } else {
            view.power
        };
        i64::from(base) + bonus
    }

    pub(crate) fn attacks_despite_defender(
        &self,
        id: PermanentId,
        view: &Characteristics,
        controller: PlayerId,
    ) -> bool {
        view.keywords.has(Keyword::Defender)
            && self.creature_rule(id, view, controller, CreatureRule::AttacksDespiteDefender)
    }

    /// The amount assigned in combat (CR 510.1a), keeping the creature's power signed.
    fn combat_damage_amount(&self, id: PermanentId, view: &Characteristics) -> i32 {
        let controller = self.live_permanent(id).controller;
        if self.creature_rule(
            id,
            view,
            controller,
            CreatureRule::AssignDamageWithToughness,
        ) {
            view.toughness.max(0)
        } else if view.toughness > view.power
            && self.creature_rule(
                id,
                view,
                controller,
                CreatureRule::AssignDamageWithToughnessWhenGreater,
            )
        {
            view.toughness.max(0)
        } else if view.power < 0
            && self.creature_rule(
                id,
                view,
                controller,
                CreatureRule::AssignDamageWithAbsolutePower,
            )
        {
            view.power.saturating_abs()
        } else {
            view.power.max(0)
        }
    }

    /// Whether `attacker` is attacking `player` itself, not a planeswalker
    /// or battle they control or protect (CR 506.2, 508.1b).
    pub(crate) fn attacking_player(&self, attacker: PermanentId, player: PlayerId) -> bool {
        self.state.combat.as_ref().is_some_and(|combat| {
            combat.defender(attacker) == Some(AttackTarget::Player(player))
                && self.state.permanents[attacker]
                    .as_ref()
                    .is_some_and(|permanent| permanent.attacking)
                && !self.is_phased_out(attacker)
        })
    }

    /// Defenders a creature can attack in a two-player game (CR 508.1b, 508.4).
    pub(crate) fn attack_targets(
        &self,
        player: PlayerId,
    ) -> impl Iterator<Item = AttackTarget> + '_ {
        let opponent = self.next_player(player);
        let board = self.layer_board();
        let battles = board
            .has_battles
            .then(|| self.iter_battlefield_permanents(player));
        let targets = self
            .iter_battlefield_permanents(opponent)
            .chain(battles.into_iter().flatten());
        std::iter::once(AttackTarget::Player(opponent)).chain(targets.filter_map(move |id| {
            let types = &board.view(id).types;
            let permanent = self.live_permanent(id);
            let attackable = if types.is_battle() {
                permanent.controller == player
            } else {
                types.is_planeswalker() && permanent.controller == opponent
            };
            attackable.then_some(AttackTarget::Permanent(permanent.object))
        }))
    }

    /// The player protecting this battle (CR 310.8). Gaining control of a
    /// battle you protect makes you its controller and protector at once, so
    /// the state-based action picks a new one (CR 704.5w); a two-seat game
    /// leaves only the controller's opponent.
    pub(crate) fn protector(&self, id: PermanentId) -> Option<PlayerId> {
        let permanent = self.state.permanents.get(id.0)?.as_ref()?;
        self.characteristics(id)
            .types
            .is_battle()
            .then(|| self.next_player(permanent.controller))
    }

    /// The defending player of a permanent being attacked (CR 506.3d): a
    /// planeswalker's controller, a battle's protector.
    fn permanent_defending_player(&self, id: PermanentId) -> Option<PlayerId> {
        self.protector(id).or_else(|| {
            self.characteristics(id)
                .types
                .is_planeswalker()
                .then(|| self.state.permanents[id].as_ref().unwrap().controller)
        })
    }

    pub(crate) fn declaration_targets(
        &self,
        player: PlayerId,
    ) -> impl Iterator<Item = AttackTarget> + '_ {
        self.attack_targets(player).filter(|&target| {
            let AttackTarget::Permanent(object) = target else {
                return true;
            };
            let id = self.state.permanent_of(object).expect("offered defender");
            !self.has_restriction(id, Restriction::CantBeAttacked)
                && (!self.has_restriction(id, Restriction::CantBeAttackedByMoreThanOne)
                    || !self.state.combat.iter().any(|c| {
                        c.attack_targets[c.already_attacking..]
                            .iter()
                            .any(|(_, d)| *d == Some(target))
                    }))
        })
    }

    pub(crate) fn attack_target_subject(
        &self,
        defender: AttackTarget,
    ) -> Option<crate::state::target::Target> {
        use crate::state::target::Target;
        match defender {
            AttackTarget::Player(player) => Some(Target::Player(player)),
            AttackTarget::Permanent(object) => {
                self.state.permanent_of(object).map(Target::Permanent)
            }
        }
    }

    /// What the declaration in progress lets `attacker` do, given the
    /// creatures already declared this step and those still to answer
    /// (CR 508.1c-d). Each prefix the offers allow extends to a legal
    /// declaration that obeys every requirement it still can.
    ///
    /// A creature that can't attack alone needs a partner declared in this
    /// step (CR 506.5): it can't attack when none is declared and none is
    /// left to answer, and the last creature left to answer must join one
    /// declared alone.
    pub(crate) fn attack_obligation(&self, attacker: PermanentId) -> AttackObligation {
        self.declaration_obligation(attacker, None)
    }

    // Grouped plans can name either copy. Only a sequential decline rules
    // out every interchangeable copy still in the queue.
    pub(crate) fn declaration_obligation(
        &self,
        attacker: PermanentId,
        grouped: Option<&[PermanentId]>,
    ) -> AttackObligation {
        if !self.has_permitted_attack(attacker) {
            return AttackObligation::CantAttack;
        }
        let requirement = self.attack_requirement(attacker);
        if let Some(combat) = self
            .state
            .combat
            .as_deref()
            .filter(|_| self.may_have_restriction(Restriction::CantAttackAlone))
        {
            let declared = &combat.attack_targets[combat.already_attacking..];
            let needs_partner = |id| self.has_restriction(id, Restriction::CantAttackAlone);
            let mut partners = grouped
                .unwrap_or(&combat.attackers_to_declare)
                .iter()
                .copied()
                .filter(|&id| {
                    id != attacker
                        && self.has_permitted_attack(id)
                        && (grouped.is_some() || !self.declined_interchangeable_attacker(id))
                })
                .peekable();
            if declared.is_empty() && needs_partner(attacker) && partners.peek().is_none() {
                return AttackObligation::CantAttack;
            }

            if requirement.must_attack() {
                return requirement;
            }
            let mut remaining = partners
                .filter(|&id| grouped.is_some() || !self.interchangeable_permanents(id, attacker));
            match declared {
                [] => {
                    if remaining.next().is_some_and(|waiting| {
                        needs_partner(waiting)
                            && remaining.next().is_none()
                            && self.attack_requirement(waiting).must_attack()
                    }) {
                        return AttackObligation::MustAttack;
                    }
                }
                [(partner, _)] if needs_partner(*partner) && remaining.next().is_none() => {
                    return AttackObligation::MustAttack;
                }
                _ => {}
            }
        }
        requirement
    }

    fn has_permitted_attack(&self, attacker: PermanentId) -> bool {
        // The opposing player is always among the declaration targets.
        !self.may_have_attack_you_restriction()
            || self
                .declaration_targets(self.active_player())
                .any(|target| self.attack_permitted(attacker, target))
    }

    /// Whether a permanent's static or a player effect may tax attacks.
    fn may_have_attack_tax(&self) -> bool {
        self.may_have_board_feature(BoardFeature::AttackTax) || self.state.effects.has_attack_tax()
    }

    /// The mana that must be paid for one creature to attack `target`: the
    /// sum of the attack taxes the defending player's permanents and player
    /// effects impose (CR 508.1d), `None` when attacking it is free.
    /// Planeswalkers are taxed only by a static that names them
    /// (`include_planeswalkers`); battles never are (CR 506.2).
    pub(crate) fn attack_tax(&self, target: AttackTarget) -> Option<ManaCost> {
        if !self.may_have_attack_tax() {
            return None;
        }
        let (defender, planeswalker) = match target {
            AttackTarget::Player(defender) => (defender, false),
            AttackTarget::Permanent(object) => {
                let id = self.state.permanent_of(object)?;
                if !self.characteristics(id).types.is_planeswalker() {
                    return None;
                }
                (self.live_permanent(id).controller, true)
            }
        };
        let mut total: Option<ManaCost> = None;
        if !planeswalker && self.state.effects.has_attack_tax() {
            for effect in self.player_effects(defender) {
                if let crate::state::effect::Modification::AttackTax(cost) = &effect.modification {
                    total = Some(
                        total
                            .as_ref()
                            .map_or_else(|| cost.clone(), |t| t.plus(cost)),
                    );
                }
            }
        }
        let _ = self.try_for_each_functioning_static(Some(defender), |source, ability| {
            if let StaticAbility::AttackTax {
                cost,
                condition,
                include_planeswalkers,
            } = ability
            {
                if (!planeswalker || *include_planeswalkers)
                    && condition.as_ref().is_none_or(|condition| {
                        self.condition_holds(
                            condition,
                            source.controller,
                            None,
                            Some(source.object),
                            None,
                        )
                    })
                {
                    total = Some(
                        total
                            .as_ref()
                            .map_or_else(|| cost.clone(), |t| t.plus(cost)),
                    );
                }
            }
            std::ops::ControlFlow::Continue(())
        });
        total
    }

    /// CR 508.1d: a requirement never obliges paying a cost to attack, so
    /// "attacks each combat if able" binds only while a defender can be
    /// attacked for free.
    fn untaxed_attack_exists(&self) -> bool {
        let active = self.active_player();
        !self.may_have_attack_tax()
            || self
                .declaration_targets(active)
                .any(|target| self.attack_tax(target).is_none())
    }

    /// The total attack tax owed by the creatures declared in this
    /// declaration so far (CR 508.1h), `None` when it is free.
    pub(crate) fn declared_attack_tax(&self) -> Option<ManaCost> {
        let combat = self.state.combat.as_ref()?;
        let declared = &combat.attack_targets[combat.already_attacking..];
        if declared.is_empty() || !self.may_have_attack_tax() {
            return None;
        }
        declared
            .iter()
            .filter_map(|&(_, target)| self.attack_tax(target?))
            .reduce(|total, cost| total.plus(&cost))
    }

    fn may_have_attack_you_restriction(&self) -> bool {
        self.may_have_restriction(Restriction::CantAttackYou)
            || self.may_have_restriction(Restriction::CantAttackYouOrPlaneswalkers)
    }

    /// Whether no "can't attack you" effect bars `attacker` from `target`
    /// (CR 508.1c). `CantAttackYou` bars only the player; a planeswalker or
    /// battle that player controls stays attackable (CR 506.3).
    /// `CantAttackYouOrPlaneswalkers` also bars their planeswalkers.
    pub(super) fn attack_permitted(&self, attacker: PermanentId, target: AttackTarget) -> bool {
        if !self.may_have_attack_you_restriction() {
            return true;
        }
        let (defender, planeswalker) = match target {
            AttackTarget::Player(defender) => (defender, false),
            AttackTarget::Permanent(object) => {
                let Some(id) = self.state.permanent_of(object) else {
                    return true;
                };
                if !self.characteristics(id).types.is_planeswalker() {
                    return true;
                }
                (self.live_permanent(id).controller, true)
            }
        };
        let board = self.layer_board();
        // A player-scoped record (a resolved ability's "can't attack you or
        // planeswalkers you control this turn") outlives its source and also
        // reaches creatures that enter later (CR 611.2c).
        let player_bars = self
            .player_effects(self.live_permanent(attacker).controller)
            .any(|record| {
                record.controller == defender
                    && record.modification
                        == crate::state::effect::Modification::Restriction(
                            Restriction::CantAttackYouOrPlaneswalkers,
                        )
            });
        let bars = |restriction| {
            self.restriction_sources(&board, attacker, restriction)
                .any(|source| self.live_permanent(source).controller == defender)
        };
        !(player_bars
            || bars(Restriction::CantAttackYouOrPlaneswalkers)
            || !planeswalker && bars(Restriction::CantAttackYou))
    }

    /// Whether the active player could still pay every attack tax if
    /// `attacker` also attacked `target` (CR 508.1h). A creature without
    /// vigilance taps as it attacks (CR 508.1f), before costs are paid, so it
    /// can't tap for mana toward the declaration's taxes.
    pub(crate) fn attack_affordable(&self, attacker: PermanentId, target: AttackTarget) -> bool {
        if !self.attack_permitted(attacker, target) {
            return false;
        }
        if !self.may_have_attack_tax() {
            return true;
        }
        let owed = match (self.declared_attack_tax(), self.attack_tax(target)) {
            (Some(declared), Some(tax)) => declared.plus(&tax),
            (Some(cost), None) | (None, Some(cost)) => cost,
            (None, None) => return true,
        };
        let player = self.live_permanent(attacker).controller;
        let taps = !self
            .characteristics(attacker)
            .keywords
            .has(Keyword::Vigilance);
        let permissions =
            crate::flow::payment::CostPermissionContext::from_help(Default::default())
                .with_reserved_tap(taps.then_some(attacker));
        self.payable_with_help(player, &self.pooled_mana(player), &owed, permissions)
    }

    /// A tax can make a required future attack or a lone attacker's partner
    /// unpayable. Test the remaining declaration on a fork before allowing
    /// a choice that could leave no legal way to finish.
    pub(super) fn attack_completion(
        &self,
        attacker: PermanentId,
        target: Option<AttackTarget>,
    ) -> Option<AttackCompletion> {
        if self.attack_needs_completion(attacker, target) {
            self.fork_unobserved()
                .complete_attack_declaration(attacker, target)
        } else {
            Some(AttackCompletion::new())
        }
    }

    fn attack_needs_completion(&self, attacker: PermanentId, target: Option<AttackTarget>) -> bool {
        let Some(combat) = &self.state.combat else {
            return false;
        };
        if combat.attackers_to_declare.is_empty() || !self.may_have_attack_tax() {
            return false;
        }
        let declared = &combat.attack_targets[combat.already_attacking..];
        let lone = match (declared, target) {
            ([], Some(_)) => Some(attacker),
            ([(partner, _)], None) => Some(*partner),
            _ => None,
        };
        let needs_partner =
            lone.is_some_and(|id| self.has_restriction(id, Restriction::CantAttackAlone));
        let owes_tax = target.is_some_and(|t| self.attack_tax(t).is_some())
            || declared
                .iter()
                .any(|&(_, t)| t.is_some_and(|t| self.attack_tax(t).is_some()));
        let needs_untaxed_attack = owes_tax
            && combat
                .attackers_to_declare
                .iter()
                .any(|&id| self.must_attack(id))
            && self.untaxed_attack_exists();
        (needs_partner
            && self
                .declaration_targets(self.active_player())
                .any(|target| self.attack_tax(target).is_some()))
            || needs_untaxed_attack
    }

    // Each candidate already meets its obligation and can pay at this prefix.
    // Keep the prefix for alternatives; advance the final (often only) choice in place.
    fn complete_attack_declaration(
        &mut self,
        mut attacker: PermanentId,
        mut target: Option<AttackTarget>,
    ) -> Option<AttackCompletion> {
        let mut prefix = AttackCompletion::new();
        loop {
            prefix.push_back((attacker, target));
            if let Some(defender) = target {
                if !self.permanent_can_attack(attacker) {
                    return None;
                }
                self.record_attacker(attacker, defender);
            } else {
                self.state
                    .decline_declarer(DeclarationKind::Attackers, attacker);
            }
            let next = self
                .state
                .next_declarer(DeclarationKind::Attackers)
                .expect("attack_needs_completion requires a remaining attacker");
            let obligation = self.attack_obligation(next);
            let targets = self
                .declaration_targets(self.active_player())
                .filter(|&defender| {
                    obligation.allows_target(defender) && self.attack_affordable(next, defender)
                });
            let mut choices = (!obligation.must_attack())
                .then_some(None)
                .into_iter()
                .chain(targets.map(Some));
            let mut choice = choices.next()?;
            for alternative in choices {
                if let Some(mut suffix) = self.attack_completion(next, choice) {
                    prefix.append(&mut suffix);
                    return Some(prefix);
                }
                choice = alternative;
            }
            if !self.attack_needs_completion(next, choice) {
                return Some(prefix);
            }
            attacker = next;
            target = choice;
        }
    }

    /// CR 508.1h, 509.1d: each declaration was offered only while payable.
    /// Commit the total once, before suspending for mana choices.
    pub(super) fn charge_declaration_tax(&mut self, kind: DeclarationKind) -> bool {
        let (player, owed) = match kind {
            DeclarationKind::Attackers => (self.active_player(), self.declared_attack_tax()),
            DeclarationKind::Blockers => (self.non_active_player(), self.declared_block_tax()),
        };
        let Some(owed) = owed else {
            return false;
        };
        self.state.mark_tax_charged(kind);
        let mut payment = crate::flow::payment::PaymentProgress::new(
            player,
            vec![crate::flow::payment::CostComponent::mana(owed)],
            Vec::new(),
            Vec::new(),
        );
        payment.committed = true;
        self.suspend_rule_decision(payment.decision());
        true
    }

    /// Sum of all functioning taxes on one blocker (CR 509.1c).
    fn block_tax(&self) -> Option<ManaCost> {
        if !self.may_have_board_feature(BoardFeature::BlockTax) {
            return None;
        }
        let mut total: Option<ManaCost> = None;
        let _ = self.try_for_each_functioning_static(None, |source, ability| {
            if let StaticAbility::BlockTax { cost, condition } = ability {
                if condition.as_ref().is_none_or(|condition| {
                    self.condition_holds(
                        condition,
                        source.controller,
                        None,
                        Some(source.object),
                        None,
                    )
                }) {
                    total = Some(
                        total
                            .as_ref()
                            .map_or_else(|| cost.clone(), |t| t.plus(cost)),
                    );
                }
            }
            std::ops::ControlFlow::Continue(())
        });
        total
    }

    /// The blockers declared so far this step, each counted once however many
    /// attackers it blocks (CR 509.1d).
    fn declared_blocker_count(&self) -> usize {
        let Some(combat) = self.state.combat.as_ref() else {
            return 0;
        };
        let mut seen: Vec<PermanentId> = Vec::new();
        for &blocker in combat.attacker_to_blockers.values().flatten() {
            if !seen.contains(&blocker) {
                seen.push(blocker);
            }
        }
        seen.len()
    }

    /// The total block tax owed by the creatures declared so far, `None`
    /// when blocking is free.
    fn declared_block_tax(&self) -> Option<ManaCost> {
        let per = self.block_tax()?;
        let count = self.declared_blocker_count();
        (count > 0).then(|| (1..count).fold(per.clone(), |total, _| total.plus(&per)))
    }

    /// Additional affordable blockers, or None when blocking is free.
    /// A blocking mana creature can pay its own tax.
    pub(super) fn block_budget(&self, remaining: usize) -> Option<usize> {
        let per = self.block_tax()?;
        let declared = self.declared_blocker_count();
        let defender = self.non_active_player();
        let pool = self.pooled_mana(defender);
        let permissions =
            crate::flow::payment::CostPermissionContext::from_help(Default::default());
        let mut owed = (0..declared).fold(per.clone(), |total, _| total.plus(&per));
        for additional in 0..remaining {
            if !self.payable_with_help(defender, &pool, &owed, permissions) {
                return Some(additional);
            }
            owed = owed.plus(&per);
        }
        Some(remaining)
    }

    /// CR 702.154a, 508.1g: once every attacker is declared, the active
    /// player may pay each Enlist instance's optional cost, before attack
    /// costs are paid. Suspends on the first offer that has a candidate.
    pub(crate) fn offer_enlist(&mut self, active: PlayerId) -> bool {
        let Some(combat) = self.state.combat.as_ref() else {
            return false;
        };
        // Each attacker occurs once. Only earlier calls can have asked
        // about an attacker we haven't reached yet.
        let prior = combat.enlist_asked.len();
        let mut no_helpers = false;
        let mut index = combat.already_attacking;
        while let Some(combat) = self.state.combat.as_ref() {
            let Some(&(attacker, _)) = combat.attack_targets.get(index) else {
                break;
            };
            index += 1;
            let instances = self.enlist_instances(attacker);
            if instances == 0 {
                continue;
            }
            let asked = combat.enlist_asked[..prior]
                .iter()
                .filter(|&&a| a == attacker)
                .count();
            let remaining = instances.saturating_sub(asked);
            if remaining == 0 {
                continue;
            }
            if no_helpers {
                self.state.record_enlist_questions(attacker, remaining);
                continue;
            }
            let Some(object) = self.permanent_object(attacker) else {
                self.state.record_enlist_questions(attacker, remaining);
                continue;
            };
            let mut frame = Frame::new(active, Vec::new());
            frame.bind_source(Some(object), Some(object));
            let frame = frame.with_root(RootCompletion::Continue);
            let decision = Decision::ChooseObject {
                player: active,
                clause: crate::state::ability::ObjectClause::creature_you_control(),
                excluded: vec![attacker],
                optional: true,
                effect: Box::new(crate::state::ability::Effect::Enlist),
            };
            if self
                .choice_candidates(&decision, Asker::Frame(&frame))
                .is_empty()
            {
                // Every attacker is already excluded by the nonattacking
                // requirement. Control, tap eligibility and tax are identical
                // until a choice resumes the declaration.
                no_helpers = true;
                self.state.record_enlist_questions(attacker, remaining);
                continue;
            }
            self.state.record_enlist_questions(attacker, 1);
            self.suspend_resolution(frame, decision);
            return true;
        }
        false
    }

    fn enlist_instances(&self, id: PermanentId) -> usize {
        let Some(permanent) = self.state.permanents[id].as_ref() else {
            return 0;
        };
        self.with_layer_board(|board| {
            board.get(id).map_or(0, |own| {
                self.functioning_battlefield_statics(permanent.object, &own.static_abilities)
                    .filter(|(_, ability)| matches!(ability, StaticAbility::Enlist))
                    .count()
            })
        })
    }

    /// CR 702.154a–b: `attacker` taps `enlisted`; the "when you do" trigger
    /// adds the enlisted creature's power as it resolves (CR 608.2h).
    pub(crate) fn enlist(&mut self, attacker: PermanentId, enlisted: PermanentId) {
        use crate::state::{
            ability::{
                Aggregate, Effect, InlineTrigger, ObjectProperty, ObjectSelector, TriggerCarrier,
            },
            effect::Modification,
        };
        self.break_simultaneous_batch();
        let tapper = self.state.permanents[attacker]
            .as_ref()
            .map(|p| p.controller);
        self.tap_in_batch(enlisted, false, tapper);
        self.emit(GameEvent::CreatureEnlisted { attacker, enlisted });
        let (Some(object), Some(controller)) = (
            self.permanent_object(attacker),
            self.state.permanents[attacker]
                .as_ref()
                .map(|p| p.controller),
        ) else {
            return;
        };
        let pump = Effect::until_end_of_turn(
            ObjectSelector::This,
            Modification::ModifyPt {
                // CR 107.1b: a negative power adds 0.
                power: crate::state::ability::EffectValue::Arithmetic {
                    op: crate::state::ability::ArithmeticOp::Max,
                    left: Box::new(crate::state::ability::EffectValue::Fixed(0)),
                    right: Box::new(
                        ObjectSelector::Triggering.property(ObjectProperty::Power, Aggregate::Sum),
                    ),
                },
                toughness: crate::state::ability::EffectValue::Fixed(0),
            },
        );
        let inline = InlineTrigger::new(TriggerCarrier::Reflexive, vec![pump]);
        self.enqueue_inline_trigger(
            crate::state::game_object::AbilitySource::exact(object),
            controller,
            inline,
            Some(crate::state::game_object::Target::Permanent(enlisted)),
        );
    }

    pub(crate) fn declare_attacker(
        &mut self,
        permanent_id: PermanentId,
        attack: Option<AttackTarget>,
        exert: bool,
    ) -> Result<(), AgentError> {
        let obligation = self.attack_obligation(permanent_id);
        let Some(target) = attack else {
            if obligation.must_attack() && self.permanent_can_attack(permanent_id) {
                return Err(AgentError(
                    "creature must attack to obey the attack requirements".to_string(),
                ));
            }
            self.state
                .decline_declarer(DeclarationKind::Attackers, permanent_id);
            return Ok(());
        };

        if self.state.permanents[permanent_id].is_none() {
            return Err(AgentError("attacker permanent not found".to_string()));
        }
        if !self.permanent_can_attack(permanent_id) {
            return Err(AgentError("permanent cannot attack".to_string()));
        }
        if !obligation.allows_target(target) {
            return Err(AgentError(
                "creature cannot attack that defender".to_string(),
            ));
        }
        if !self.attack_affordable(permanent_id, target) {
            return Err(AgentError("can't pay the cost to attack".to_string()));
        }
        let exerted = if exert {
            Some(
                self.with_layer_board(|board| {
                    self.attack_exert_program(board, permanent_id).cloned()
                })
                .ok_or_else(|| AgentError("creature can't be exerted as it attacks".to_string()))?,
            )
        } else {
            None
        };
        self.record_attacker(permanent_id, target);
        if let Some(when_you_do) = exerted {
            self.exert_attacker(permanent_id, when_you_do)?;
        }
        Ok(())
    }

    pub(crate) fn any_can_exert_as_attacks(
        &self,
        mut attackers: impl Iterator<Item = PermanentId>,
    ) -> bool {
        self.may_have_board_feature(BoardFeature::MayExertAsAttacks)
            && self.with_layer_board(|board| {
                attackers.any(|id| self.attack_exert_program(board, id).is_some())
            })
    }

    /// CR 701.43a: only a committed attack needs to own the reflexive program.
    fn attack_exert_program<'a>(
        &self,
        board: &'a LayerBoard,
        id: PermanentId,
    ) -> Option<&'a Option<Program>> {
        let permanent = self.state.permanents[id].as_ref()?;
        let own = board.get(id)?;
        self.functioning_battlefield_statics(permanent.object, &own.static_abilities)
            .find_map(|(_, ability)| match ability {
                StaticAbility::MayExertAsAttacks { when_you_do } => Some(when_you_do),
                _ => None,
            })
    }

    /// CR 701.43a, 603.12: exerting happens as the attack is declared; the
    /// "when you do" trigger waits for the declaration to finish. A creature
    /// that enters attacking is never declared, so is never offered this.
    fn exert_attacker(
        &mut self,
        id: PermanentId,
        when_you_do: Option<Program>,
    ) -> Result<(), AgentError> {
        let object = self
            .permanent_object(id)
            .ok_or_else(|| AgentError("exerted attacker not found".to_string()))?;
        let controller = self.live_permanent(id).controller;
        self.exert_permanent(object, controller);
        if let Some(program) = when_you_do {
            let inline = crate::state::ability::InlineTrigger::new(
                crate::state::ability::TriggerCarrier::Reflexive,
                program.selected(&[]).into_owned(),
            );
            self.enqueue_inline_trigger(
                crate::state::game_object::AbilitySource::exact(object),
                controller,
                inline,
                None,
            );
        }
        Ok(())
    }

    fn record_attacker(&mut self, permanent_id: PermanentId, target: AttackTarget) {
        let has_vigilance = self
            .characteristics(permanent_id)
            .keywords
            .has(Keyword::Vigilance);
        self.state.set_attacking(permanent_id, true);
        if !has_vigilance {
            // CR 508.1f — Attackers without vigilance become tapped, which
            // fires "becomes tapped" triggers.
            let attacker = self.state.permanents[permanent_id]
                .as_ref()
                .map(|p| p.controller);
            self.tap_in_batch(permanent_id, false, attacker);
        }
        if let Some(combat) = self.state.combat_mut() {
            combat.attack_targets.push((permanent_id, Some(target)));
            combat.attacker_to_blockers.entry(permanent_id).or_default();
            if let Some(exposure) = self.exposure_mut() {
                exposure.combat.attackers.push(permanent_id);
            }
        }
    }

    pub(crate) fn declare_blocker(
        &mut self,
        blocker: PermanentId,
        attacker: Option<PermanentId>,
    ) -> Result<(), AgentError> {
        if let Some(attacker_id) = attacker {
            if !self.blocker_can_block_attacker(&self.layer_board(), blocker, attacker_id) {
                return Err(AgentError(
                    "block declaration is illegal for this attacker/blocker pair".to_string(),
                ));
            }
            if let Some(combat) = self.state.combat_mut() {
                combat.assign_blocker(blocker, attacker_id);
                if let Some(exposure) = self.exposure_mut() {
                    exposure.combat.blocks.push((blocker, attacker_id));
                }
            }
        } else {
            self.state
                .decline_declarer(DeclarationKind::Blockers, blocker);
        }
        Ok(())
    }

    fn combat_after_block_declaration(&self) -> Option<&CombatState> {
        let turn = &self.state.turn;
        match turn.current_step_kind() {
            StepKind::DeclareBlockers if !turn.turn_based_actions_complete => None,
            StepKind::DeclareBlockers | StepKind::CombatDamage | StepKind::EndOfCombat => {
                self.state.combat.as_deref()
            }
            _ => None,
        }
    }

    fn defending_player_of(&self, attacker: PermanentId) -> Option<PlayerId> {
        let defender = self.combat_after_block_declaration()?.defender(attacker)?;
        if !self.still_in_combat(attacker) {
            return None;
        }
        match defender {
            AttackTarget::Player(player) => Some(player),
            AttackTarget::Permanent(object) if self.is_valid_permanent_defender(object) => self
                .state
                .permanent_of(object)
                .and_then(|id| self.permanent_defending_player(id)),
            AttackTarget::Permanent(_) => None,
        }
    }

    fn assign_effect_blocker(
        &mut self,
        blocker: PermanentId,
        attacker: PermanentId,
        status: BlockerStatus,
    ) -> Option<BlockAssignment> {
        let defender = self.defending_player_of(attacker)?;
        let permanent = self.state.permanents.get(blocker.0)?.as_ref()?;
        if permanent.controller != defender
            || self.is_phased_out(blocker)
            || !self.with_layer_view(blocker, |view| {
                view.is_creature() && !view.types.is_battle()
            })
        {
            return None;
        }
        let combat = self.state.combat.as_mut()?;
        Some(BlockAssignment {
            attacker,
            became_blocked: combat.assign_blocker(blocker, attacker),
            blocker: Some((blocker, status)),
        })
    }

    /// Make a battlefield creature block after the blocker declaration (CR 509.3a–d).
    /// Returns whether it began blocking this attacker.
    /// A creature can block at most one attacker that is still in combat.
    pub fn make_creature_block(&mut self, blocker: PermanentId, attacker: PermanentId) -> bool {
        let Some(combat) = self.state.combat.as_ref() else {
            return false;
        };
        if self.attacker_blocked_by(blocker).is_some() {
            return false;
        }
        let status = if combat.is_blocking(blocker) {
            BlockerStatus::AlreadyBlocking
        } else {
            BlockerStatus::NewlyBlocking
        };
        let Some(assignment) = self.assign_effect_blocker(blocker, attacker, status) else {
            return false;
        };
        self.emit_trigger_event(GameEvent::BlocksAssigned(vec![assignment]));
        self.process_game_events();
        true
    }

    /// Make an attacker become blocked without adding a blocker (CR 509.3c).
    pub fn make_attacker_blocked(&mut self, attacker: PermanentId) -> bool {
        let Some(combat) = self.combat_after_block_declaration() else {
            return false;
        };
        if !combat.attackers().any(|id| id == attacker) || !self.still_in_combat(attacker) {
            return false;
        }
        if !self
            .state
            .combat
            .as_mut()
            .expect("attacking")
            .mark_blocked(attacker)
        {
            return false;
        }
        self.emit_trigger_event(GameEvent::BlocksAssigned(vec![BlockAssignment {
            attacker,
            became_blocked: true,
            blocker: None,
        }]));
        self.process_game_events();
        true
    }

    pub(super) fn record_entering_blockers(&mut self, entries: Vec<(ObjectId, ObjectId)>) {
        let assignments: Vec<_> = entries
            .into_iter()
            .filter_map(|(attacker, entrant)| {
                let attacker = self.state.permanent_of(attacker)?;
                let blocker = self.state.permanent_of(entrant)?;
                self.assign_effect_blocker(blocker, attacker, BlockerStatus::EnteredBlocking)
            })
            .collect();
        if !assignments.is_empty() {
            self.emit_trigger_event(GameEvent::BlocksAssigned(assignments));
        }
    }

    pub(super) fn first_strikers(&self) -> impl Iterator<Item = PermanentId> + '_ {
        self.state
            .combat
            .iter()
            .flat_map(|combat| {
                combat
                    .attackers()
                    .chain(combat.attacker_to_blockers.values().flatten().copied())
            })
            .filter(|id| {
                self.still_in_combat(*id)
                    && self.creature_deals_damage_in_pass(*id, CombatDamagePass::FirstStrike)
            })
    }

    pub(crate) fn resolve_combat_damage(&mut self) -> Result<(), AgentError> {
        let Some(combat) = &self.state.combat else {
            return Ok(());
        };
        let pass = if combat.regular_damage_step {
            CombatDamagePass::NormalWithFirstStrike
        } else {
            let first_strikers: Vec<_> = self.first_strikers().collect();
            if first_strikers.is_empty() {
                CombatDamagePass::Normal
            } else {
                self.state.set_first_strikers(first_strikers);
                CombatDamagePass::FirstStrike
            }
        };
        let frame =
            Frame::new(self.active_player(), Vec::new()).with_root(RootCompletion::Continue);
        self.assign_combat_damage(frame, pass, Vec::new(), None)
    }

    pub(crate) fn assign_combat_damage(
        &mut self,
        mut frame: super::decision::Execution,
        pass: CombatDamagePass,
        assigned: Vec<i32>,
        unblocked_answer: Option<ObjectId>,
    ) -> Result<(), AgentError> {
        // The binary choice is always this attacker's first assignment. A
        // decline can still prompt for a split on the very same attacker.
        let start = unblocked_answer.and_then(|attacker| {
            let permanent = self.state.permanent_of(attacker)?;
            self.state
                .combat
                .as_ref()?
                .attackers()
                .position(|id| id == permanent)
        });
        if let (Some(start), Some(answer)) = (start, assigned.last()) {
            let next = self.visit_combat_damage_from(
                start,
                pass,
                std::slice::from_ref(answer),
                |_, _, _| {},
            );
            debug_assert_eq!(
                next,
                self.visit_combat_damage(pass, &assigned, |_, _, _| {})
            );
            if let Some(split) = next {
                self.suspend_combat_damage(frame, pass, assigned, split);
                return Ok(());
            }
        }

        // CR 510.2 deals all assignments together, including earlier attackers.
        let mut events = Vec::new();
        let result = self.visit_combat_damage(pass, &assigned, |source, target, amount| {
            events.push(ProposedEvent::Damage {
                source: Some(source),
                target,
                amount,
                combat: true,
                cant_be_prevented: false,
            });
        });
        match result {
            None => {
                frame.batch = Some(self.event_batch(EventBinding::Combat, events));
                self.run_execution(frame)?;
            }
            Some(split) => self.suspend_combat_damage(frame, pass, assigned, split),
        }
        Ok(())
    }

    fn suspend_combat_damage(
        &mut self,
        frame: super::decision::Execution,
        pass: CombatDamagePass,
        assigned: Vec<i32>,
        split: CombatDamageSplit,
    ) {
        self.suspend_resolution(
            frame,
            Decision::AssignCombatDamage {
                player: self.active_player(),
                attacker: split.attacker,
                blocker: split.blocker,
                minimum: split.minimum,
                remaining: split.remaining,
                last: split.last,
                pass,
                assigned,
            },
        );
    }

    /// Whether a creature recorded in combat still takes part: one that
    /// left the battlefield or phased out is removed from combat, and an
    /// attacker it blocked stays blocked (CR 506.4).
    pub(crate) fn still_in_combat(&self, permanent_id: PermanentId) -> bool {
        self.state.permanents[permanent_id].is_some() && !self.is_phased_out(permanent_id)
    }

    /// Whether an attack at `target` is at `controller` or a planeswalker they
    /// control; a Battle or another player's planeswalker is not (CR 506.2).
    pub(crate) fn attack_target_is_player_or_planeswalker(
        &self,
        target: AttackTarget,
        controller: PlayerId,
    ) -> bool {
        match target {
            AttackTarget::Player(player) => player == controller,
            AttackTarget::Permanent(object) => {
                self.lookup_current_permanent(object).is_ok_and(|id| {
                    self.live_permanent(id).controller == controller
                        && self.characteristics(id).types.is_planeswalker()
                })
            }
        }
    }

    /// The attacker this creature blocks, if the attacker is still in combat.
    pub(crate) fn attacker_blocked_by(&self, blocker: PermanentId) -> Option<PermanentId> {
        self.state
            .combat
            .as_ref()?
            .attacker_to_blockers
            .iter()
            .find_map(|(&attacker, blockers)| {
                (blockers.contains(&blocker) && self.still_in_combat(attacker)).then_some(attacker)
            })
    }

    fn is_valid_permanent_defender(&self, object: crate::state::game_object::ObjectId) -> bool {
        self.state.permanent_of(object).is_some_and(|id| {
            self.still_in_combat(id)
                && self.permanent_defending_player(id) == Some(self.non_active_player())
        })
    }

    pub(crate) fn remove_invalid_defenders(&mut self) {
        let Some(combat) = &self.state.combat else {
            return;
        };
        let mut removed = Vec::new();
        for &(_, target) in &combat.attack_targets {
            if let Some(AttackTarget::Permanent(object)) = target {
                if !self.is_valid_permanent_defender(object) {
                    removed.push(object);
                }
            }
        }
        if removed.is_empty() {
            return;
        }
        // Only borrow tracked state mutably when a defender actually leaves so
        // no-op checks preserve layer caches.
        let combat = self.state.combat.as_mut().expect("checked above");
        for object in removed {
            combat.remove_defender(object);
        }
    }

    /// Visit the assignments already determined for this damage step, stopping at
    /// the first unanswered split. Only discretionary splits consume a choice.
    /// The policy reads the same source, recipient and amount that CR 510.2 will deal.
    pub(crate) fn visit_combat_damage(
        &self,
        pass: CombatDamagePass,
        assignments: &[i32],
        assign: impl FnMut(ObjectId, ProposedDamageTarget, i32),
    ) -> Option<CombatDamageSplit> {
        self.visit_combat_damage_from(0, pass, assignments, assign)
    }

    fn visit_combat_damage_from(
        &self,
        start: usize,
        pass: CombatDamagePass,
        assignments: &[i32],
        mut assign: impl FnMut(ObjectId, ProposedDamageTarget, i32),
    ) -> Option<CombatDamageSplit> {
        let combat = self.state.combat.as_ref().expect("combat damage step");
        let board = self.layer_board();
        let mut choices = assignments.iter().copied();

        for &(attacker_id, target) in &combat.attack_targets[start..] {
            let defender = match target {
                Some(AttackTarget::Player(player)) => Some(ProposedDamageTarget::Player(player)),
                Some(AttackTarget::Permanent(object))
                    if self.is_valid_permanent_defender(object) =>
                {
                    Some(ProposedDamageTarget::Object(object))
                }
                _ => None,
            };
            if !self.still_in_combat(attacker_id) {
                continue;
            }
            let attacker_ref = self.live_permanent(attacker_id).object;
            let attacker_deals = self.creature_deals_damage_in_pass(attacker_id, pass);

            let attacker_damage = self.combat_damage_amount(attacker_id, board.view(attacker_id));
            let attacker_keywords = board.view(attacker_id).keywords;
            let attacker_has_trample = attacker_keywords.has(Keyword::Trample);
            let attacker_has_deathtouch = attacker_keywords.has(Keyword::Deathtouch);

            let declared_blockers = combat
                .attacker_to_blockers
                .get(&attacker_id)
                .map(Vec::as_slice)
                .unwrap_or_default();
            let blockers: Vec<PermanentId> = declared_blockers
                .iter()
                .copied()
                .filter(|blocker_id| self.still_in_combat(*blocker_id))
                .collect();

            for blocker_id in &blockers {
                let blocker_ref = self.live_permanent(*blocker_id).object;
                if !self.creature_deals_damage_in_pass(*blocker_id, pass) {
                    continue;
                }
                let blocker_damage =
                    self.combat_damage_amount(*blocker_id, board.view(*blocker_id));
                assign(
                    blocker_ref,
                    ProposedDamageTarget::Object(attacker_ref),
                    blocker_damage,
                );
            }

            if !attacker_deals {
                continue;
            }
            // CR 510.1c: a blocked creature that may assign as though
            // unblocked chooses once per damage step, all or nothing. The
            // choice is skipped when both answers deal the same damage.
            if combat.is_blocked(attacker_id)
                && attacker_damage > 0
                && (!blockers.is_empty() || (!attacker_has_trample && defender.is_some()))
                && self.creature_rule(
                    attacker_id,
                    board.view(attacker_id),
                    self.live_permanent(attacker_id).controller,
                    CreatureRule::AssignDamageAsUnblocked,
                )
            {
                let Some(answer) = choices.next() else {
                    return Some(CombatDamageSplit {
                        attacker: attacker_ref,
                        blocker: None,
                        minimum: 0,
                        remaining: attacker_damage,
                        last: false,
                    });
                };
                if answer == 1 {
                    if let Some(target) = defender {
                        assign(attacker_ref, target, attacker_damage);
                    }
                    continue;
                }
            }
            let mut remaining_damage = attacker_damage;
            let mut can_trample = attacker_has_trample && defender.is_some();
            for (index, &blocker_id) in blockers.iter().enumerate() {
                if remaining_damage <= 0 {
                    break;
                }
                let Some(blocker) = self.state.permanents[blocker_id].as_ref() else {
                    continue;
                };
                let blocker_toughness = self.characteristics(blocker_id).toughness;
                let needed_damage = (blocker_toughness - blocker.damage).max(0);
                let lethal = if needed_damage == 0 {
                    0
                } else if attacker_has_deathtouch {
                    1
                } else {
                    needed_damage
                };
                // CR 510.1c and 702.19b: damage can be divided freely among
                // blockers. Only assigning damage to the defender requires lethal.
                let last = index + 1 == blockers.len();
                let minimum = if !last {
                    0
                } else if can_trample {
                    lethal.min(remaining_damage)
                } else {
                    remaining_damage
                };
                let assigned = if minimum == remaining_damage {
                    minimum
                } else if let Some(amount) = choices.next() {
                    amount
                } else {
                    return Some(CombatDamageSplit {
                        attacker: attacker_ref,
                        blocker: Some(blocker.object),
                        minimum,
                        remaining: remaining_damage,
                        last,
                    });
                };
                can_trample &= assigned >= lethal;
                assign(
                    attacker_ref,
                    ProposedDamageTarget::Object(blocker.object),
                    assigned,
                );
                remaining_damage -= assigned;
            }

            if let Some(target) = defender.filter(|_| {
                !combat.is_blocked(attacker_id) || (can_trample && remaining_damage > 0)
            }) {
                assign(attacker_ref, target, remaining_damage);
            }
        }
        None
    }

    fn creature_deals_damage_in_pass(
        &self,
        permanent_id: PermanentId,
        pass: CombatDamagePass,
    ) -> bool {
        let keywords = self.characteristics(permanent_id).keywords;
        let has_first = keywords.has(Keyword::FirstStrike);
        let has_double = keywords.has(Keyword::DoubleStrike);
        match pass {
            CombatDamagePass::FirstStrike => has_first || has_double,
            CombatDamagePass::NormalWithFirstStrike => {
                has_double
                    || !self
                        .state
                        .combat
                        .as_ref()
                        .unwrap()
                        .first_strikers
                        .contains(&permanent_id)
            }
            CombatDamagePass::Normal => true,
        }
    }

    pub(crate) fn eligible_attackers(&self, player: PlayerId) -> Vec<PermanentId> {
        if !self.player_can_attack(player) {
            return Vec::new();
        }
        self.iter_battlefield_permanents(player)
            .filter(|&id| self.creature_can_attack(id))
            .collect()
    }

    fn player_can_attack(&self, player: PlayerId) -> bool {
        !self.player_has(
            player,
            &crate::state::effect::Modification::Restriction(Restriction::CantAttack),
        )
    }

    fn player_can_block(&self, player: PlayerId) -> bool {
        !self.player_has(
            player,
            &crate::state::effect::Modification::Restriction(Restriction::CantBlock),
        )
    }

    fn permanent_can_attack(&self, id: PermanentId) -> bool {
        self.state.permanents[id].as_ref().is_some_and(|permanent| {
            self.creature_can_attack(id) && self.player_can_attack(permanent.controller)
        })
    }

    /// Whether a permanent can be declared as an attacker (CR 508.1a):
    /// a creature that can tap, without defender unless an effect lets it
    /// attack as though it didn't have defender (Platypus-Bear).
    fn creature_can_attack(&self, permanent_id: PermanentId) -> bool {
        let Some(permanent) = self.state.permanents[permanent_id].as_ref() else {
            return false;
        };
        let view = self.characteristics(permanent_id);
        let defender_applies = view.keywords.has(Keyword::Defender)
            && !self.attacks_despite_defender(permanent_id, &view, permanent.controller);
        // CR 310.10: a battle that is also a creature can't attack.
        view.is_creature()
            && !view.types.is_battle()
            && self.permanent_can_tap(permanent_id)
            && !defender_applies
            && !self.has_restriction(permanent_id, Restriction::CantAttackOrBlock)
            && !self.has_restriction(permanent_id, Restriction::CantAttack)
            && self
                .state
                .turn
                .combat_attackers
                .as_ref()
                .is_none_or(|attackers| {
                    self.permanent_matches_predicate(permanent_id, attackers, Asker::SourceNotKept)
                })
    }

    pub(crate) fn eligible_blockers(&self, player: PlayerId) -> Vec<PermanentId> {
        if !self.player_can_block(player) {
            return Vec::new();
        }
        let board = self.layer_board();
        self.iter_battlefield_permanents(player)
            .filter(|&permanent_id| self.creature_can_block(&board, permanent_id))
            .collect()
    }

    /// Whether the permanent may be declared as a blocker at all (CR
    /// 509.1a-b): an untapped creature that no prohibition keeps from
    /// blocking every attacker. Pairwise restrictions are
    /// [`Self::blocker_can_block_attacker`]'s.
    fn creature_can_block(&self, board: &LayerBoard, id: PermanentId) -> bool {
        let Some(permanent) = self.state.permanents[id].as_ref() else {
            return false;
        };
        let view = board.view(id);
        !permanent.tapped
            && view.is_creature()
            // CR 310.10: a battle that is also a creature can't block.
            && !view.types.is_battle()
            && !self.has_restriction_on(board, id, Restriction::CantAttackOrBlock)
            && !self.has_restriction_on(board, id, Restriction::CantBlock)
            // CR 702.147a.
            && !view.keywords.has(Keyword::Decayed)
    }

    pub(super) fn blocker_can_block_attacker(
        &self,
        board: &LayerBoard,
        blocker_id: PermanentId,
        attacker_id: PermanentId,
    ) -> bool {
        let Some(attacker) = self.state.permanents[attacker_id].as_ref() else {
            return false;
        };
        if !self.creature_can_block(board, blocker_id) {
            return false;
        }
        // CR 611.2c also binds creatures that arrived after the restriction.
        let controller = self.live_permanent(blocker_id).controller;
        if !self.player_can_block(controller) {
            return false;
        }
        let blocker_view = board.view(blocker_id);
        let attacker_view = board.view(attacker_id);
        let blocker_source = super::resolution::TargetingSource::layered(controller, blocker_view);

        if blocker_view.static_abilities.iter().any(|ability| {
            matches!(ability, StaticAbility::BlockRestriction(rule)
                if rule.scope.is_this() && self.restriction_forbids_block(&rule.restriction, blocker_id, attacker_id, blocker_id))
        }) {
            return false;
        }
        if attacker_view
            .static_abilities
            .iter()
            .any(|ability| match ability {
                StaticAbility::BlockRestriction(rule) if rule.scope.is_this() => self
                    .restriction_forbids_block(
                        &rule.restriction,
                        attacker_id,
                        attacker_id,
                        blocker_id,
                    ),
                StaticAbility::Landwalk(quality) => self
                    .iter_battlefield_permanents(blocker_source.controller)
                    .any(|land| {
                        board.view(land).types.is_land()
                            && self.permanent_matches_predicate_on_board(
                                land,
                                quality,
                                Asker::Rules,
                                board,
                            )
                    }),
                _ => blocker_source.is_warded_off_by(ability, attacker.controller),
            })
        {
            return false;
        }
        if self
            .restriction_sources(board, blocker_id, Restriction::CantBlockYourCreatures)
            .any(|source| self.live_permanent(source).controller == attacker.controller)
        {
            return false;
        }
        for rule in &board.scoped_block_restrictions {
            let holder = match &rule.restriction {
                crate::state::card::BlockRestriction::CantBeBlockedBy(_) => attacker_id,
                crate::state::card::BlockRestriction::CantBlock(_) => blocker_id,
            };
            if self.matches_static_scope(
                &rule.scope,
                self.state.permanent_of(rule.source),
                rule.controller,
                holder,
                self.live_permanent(holder).controller,
                |predicate| {
                    self.permanent_matches_predicate_on_board(
                        holder,
                        predicate,
                        Asker::Source(rule.source),
                        board,
                    )
                },
            ) && self.restriction_forbids_block(
                &rule.restriction,
                holder,
                attacker_id,
                blocker_id,
            ) {
                return false;
            }
        }
        if self.effect_forbids_block(attacker_id, blocker_id) {
            return false;
        }
        if self.has_restriction_on(board, attacker_id, Restriction::CantBeBlocked) {
            return false;
        }
        // Blockers are declared one at a time; a second blocker is refused.
        if self
            .restriction_sources(board, attacker_id, Restriction::CantBeBlockedByMoreThanOne)
            .next()
            .is_some()
            && self
                .state
                .combat
                .as_ref()
                .and_then(|combat| combat.attacker_to_blockers.get(&attacker_id))
                .is_some_and(|blockers| blockers.iter().any(|&other| other != blocker_id))
        {
            return false;
        }

        let attacker_keywords = attacker_view.keywords;
        let blocker_keywords = blocker_view.keywords;
        if attacker_keywords.has(Keyword::Flying)
            && !(blocker_keywords.has(Keyword::Flying) || blocker_keywords.has(Keyword::Reach))
        {
            return false;
        }
        // CR 702.28b: shadow blocks and is blocked only across shadow.
        if attacker_keywords.has(Keyword::Shadow) != blocker_keywords.has(Keyword::Shadow) {
            return false;
        }
        // CR 702.118b: skulk can't be blocked by creatures with greater power.
        if attacker_keywords.has(Keyword::Skulk) && blocker_view.power > attacker_view.power {
            return false;
        }
        // CR 702.36b.
        if attacker_keywords.has(Keyword::Fear)
            && !(blocker_view.types.is_artifact()
                || blocker_view
                    .colors
                    .contains(&managym_state::mana::Color::Black))
        {
            return false;
        }
        true
    }
}
