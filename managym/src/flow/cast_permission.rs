// cast_permission.rs
// Permissions to cast exact cards outside their owner's hand, and the
// prohibitions that override them.
//
// `CastPermissions` lives on `GameState`. A grant names the exact zone
// object (CR 400.7): once that card changes zones it is a new object and the
// grant is stale, so lookups compare the current incarnation instead of
// pruning on every zone move. Airbend (CR 701.65) is the first producer.
// A card exiled face down (CR 406.3) has a `FaceDownExile` record for that
// exact appearance, independent of any permission to play it. Its `viewer`
// may look at it ("you may look at that card for as long as it remains
// exiled"; a foretold card's owner, CR 702.143), while the record's
// `condition` holds for them (Flameshape: "if you control a Wizard").
// Hideaway adds each controller of the exiling permanent while the card
// stays in exile (CR 702.75a, 406.3). A play grant never grants visibility.

use std::{collections::BTreeSet, sync::Arc};

use crate::{
    agent::action::AgentError,
    cards::content_pack::spell_face,
    flow::{
        decision::{EffectFrame, SpendCompletion},
        game::{CastChoices, Game},
        knowledge::Announcement,
        proposed_event::ZoneEntry,
        statics::{Asker, PlayerPlayRules},
    },
    state::{
        ability::LookDuration,
        card::{CardType, PrintedCharacteristics, SpellProfile},
        game_object::{CardId, ObjectId, PlayerId, PublicId},
        mana::ManaCost,
        permanent::CounterKind,
        permission::{
            LeaveStack, PlayCost, PlayDuration, PlayFace, PlayKeyword, PlayLimit, PlayScope,
            PlayTerms, StaticPlay,
        },
        zone::ZoneType,
    },
};

/// The rule chosen to play one exact object. A grant keeps its key when other grants expire.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, serde::Serialize)]
pub enum PlayRoute {
    Hand,
    Grant(usize),
    Static {
        #[serde(serialize_with = "crate::state::game_object::exact")]
        source: ObjectId,
        #[serde(skip)]
        permanent_id: PublicId,
        slot: u8,
        kind: Option<CardType>,
    },
    SelfCard(u8),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct StaticPlaySource {
    pub source: ObjectId,
    pub permanent_id: PublicId,
    pub controller: PlayerId,
    pub slot: u8,
    pub ability: Arc<StaticPlay>,
}

impl StaticPlaySource {
    pub(super) fn route(&self, kind: Option<CardType>) -> PlayRoute {
        PlayRoute::Static {
            source: self.source,
            permanent_id: self.permanent_id,
            slot: self.slot,
            kind,
        }
    }
}

/// Permission to play one exact zone appearance (CR 400.7).
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct PlayGrant {
    #[serde(skip_serializing_if = "crate::state::is_zero")]
    pub key: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub origin: Option<crate::state::card::CardDefId>,
    #[serde(serialize_with = "crate::state::game_object::exact")]
    pub object: ObjectId,
    pub player: PlayerId,
    pub until: PlayDuration,
    pub terms: PlayTerms,
    #[serde(skip_serializing_if = "Option::is_none")]
    #[serde(serialize_with = "crate::state::game_object::exact")]
    pub source: Option<ObjectId>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub granted_turn: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fixed_cost: Option<ManaCost>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub keyword: Option<PlayKeyword>,
    /// Grants issued by one `one_of` instruction; playing a card through
    /// one ends the rest of its group.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group: Option<u32>,
    /// For `UntilYourNextTurn`: the player whose next turn ends the grant.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_on_turn_of: Option<PlayerId>,
}

impl PlayGrant {
    pub fn new(object: ObjectId, player: PlayerId, until: PlayDuration, terms: PlayTerms) -> Self {
        Self {
            key: 0,
            origin: None,
            object,
            player,
            until,
            terms,
            source: None,
            granted_turn: None,
            fixed_cost: None,
            keyword: None,
            group: None,
            expires_on_turn_of: None,
        }
    }

    /// Cost shown for an exact grant, including its spending permission.
    pub(crate) fn cast_cost(&self, face: &PrintedCharacteristics) -> Option<ManaCost> {
        if face.types.is_land() {
            return None;
        }
        let cost = PlayPermission::Grant(self).mana_cost(face)?;
        Some(match self.terms.spending {
            Some(spending) => cost.spent_as(spending),
            None => cost,
        })
    }

    pub(crate) fn is_keyword(&self, keyword: PlayKeyword) -> bool {
        self.keyword == Some(keyword)
    }

    pub(crate) fn follows_source_controller(&self) -> bool {
        matches!(
            self.until,
            PlayDuration::WhileSourceOnBattlefield | PlayDuration::WhileSourceFunctions
        )
    }

    pub(crate) fn after_turn(&self) -> Option<u32> {
        self.granted_turn.filter(|_| {
            self.is_keyword(PlayKeyword::Foretold)
                || self.until == PlayDuration::WhileInExileAfterThisTurn
        })
    }
}

pub(super) enum PlayPermission<'a> {
    Grant(&'a PlayGrant),
    Printed(&'a StaticPlay),
    Static(StaticPlaySource),
}

impl PlayPermission<'_> {
    pub(super) fn static_play(&self) -> Option<&StaticPlay> {
        match self {
            Self::Grant(_) => None,
            Self::Printed(play) => Some(play),
            Self::Static(entry) => Some(&entry.ability),
        }
    }

    pub(super) fn terms(&self) -> &PlayTerms {
        match self {
            Self::Grant(grant) => &grant.terms,
            Self::Printed(play) => &play.terms,
            Self::Static(entry) => &entry.ability.terms,
        }
    }

    pub(super) fn keyword(&self) -> Option<PlayKeyword> {
        match self {
            Self::Grant(grant) => grant.keyword,
            Self::Printed(play) => play.keyword,
            Self::Static(entry) => entry.ability.keyword,
        }
    }

    pub(super) fn mana_cost(&self, spell: &PrintedCharacteristics) -> Option<ManaCost> {
        match &self.terms().cost {
            PlayCost::Normal | PlayCost::OwnManaCost | PlayCost::GrantedBeamMeUp => {
                spell.mana_cost.clone()
            }
            PlayCost::WithoutPayingManaCost
            | PlayCost::PayLifeManaValue
            | PlayCost::PayCountersManaValue(_) => Some(ManaCost::default()),
            PlayCost::Mana(cost)
            | PlayCost::Miracle(cost)
            | PlayCost::Sneak(Some(cost))
            | PlayCost::BeamMeUp(cost) => Some(cost.clone()),
            PlayCost::Sneak(None) => spell.sneak_cost().cloned(),
            PlayCost::WaterbendManaValue => {
                if let Self::Grant(grant) = self {
                    if let Some(cost) = &grant.fixed_cost {
                        return Some(cost.clone());
                    }
                }
                Some(
                    ManaCost::default()
                        .with_generic(spell.mana_cost.as_ref().map_or(0, |cost| cost.mana_value)),
                )
            }
            PlayCost::Foretell => spell.foretell().cloned(),
        }
    }

    pub(super) fn mana_value_payment(
        &self,
        spell: &PrintedCharacteristics,
    ) -> Option<crate::state::ability::PaymentCost> {
        self.terms()
            .cost
            .mana_value_payment(spell.mana_cost.as_ref().map_or(0, |cost| cost.mana_value))
    }
}

fn static_play_code(play: &StaticPlay) -> u8 {
    match play.from {
        PlayScope::ThisCard(_) => match play.keyword {
            Some(PlayKeyword::Flashback) => 4,
            Some(PlayKeyword::Disturb) => 10,
            _ => 9,
        },
        PlayScope::Zone {
            zone: ZoneType::Hand,
            ..
        } => 2,
        PlayScope::LibraryTop { .. } if play.limit == PlayLimit::OnceEachTurn => 11,
        PlayScope::LibraryTop { .. } => 3,
        PlayScope::Zone {
            zone: ZoneType::Graveyard,
            ..
        } => {
            if play.terms.leave_stack == LeaveStack::Exile {
                5
            } else {
                7
            }
        }
        PlayScope::ExiledWithCounter { .. } => 8,
        PlayScope::ExiledWithSource { .. }
        | PlayScope::ExiledWithChosen
        | PlayScope::Zone { .. }
        | PlayScope::OutsideGame
        | PlayScope::AnyOf(_) => 12,
    }
}

/// An exact appearance exiled face down (CR 406.3) and its look-at permission.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct FaceDownExile {
    #[serde(serialize_with = "crate::state::game_object::exact")]
    pub object: ObjectId,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub viewer: Option<FaceDownViewer>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub condition: Option<crate::state::ability::Condition>,
    /// The permission ends at cleanup (CR 514.2) and the card stays face
    /// down, hidden from every player.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub ends_this_turn: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
#[serde(untagged)]
pub enum FaceDownViewer {
    Player(PlayerId),
    /// Authorized seats retain permission even after this source leaves.
    Source {
        #[serde(serialize_with = "crate::state::game_object::exact")]
        source: ObjectId,
        viewers: BTreeSet<PlayerId>,
    },
}

impl FaceDownExile {
    pub(crate) fn hidden_from(&self, game: &Game, viewer: PlayerId) -> bool {
        let permitted = |player| {
            game.shares_information(viewer, player)
                && self
                    .condition
                    .as_ref()
                    .is_none_or(|condition| game.check_static_condition(condition, player))
        };
        !match &self.viewer {
            None => false,
            Some(FaceDownViewer::Player(player)) => permitted(*player),
            Some(FaceDownViewer::Source { viewers, .. }) => viewers.iter().copied().any(permitted),
        }
    }

    pub fn new(object: ObjectId) -> Self {
        Self {
            object,
            viewer: None,
            condition: None,
            ends_this_turn: false,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct CastPermissions {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    #[serde(rename = "exile_grants")] // Retained state digest field.
    pub grants: Vec<PlayGrant>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub spent_types: Vec<(PlayerId, PlayRoute)>,
    /// Face-down exiled appearances; an entry for a card that has left
    /// exile is stale and pruned at cleanup.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub face_down: Vec<FaceDownExile>,
}

impl CastPermissions {
    /// Keep one copy of identical terms and give distinct terms a stable
    /// key within this exact appearance. Cleanup may compact the grant list.
    pub fn grant(&mut self, mut grant: PlayGrant) {
        if grant.until == PlayDuration::UntilAnotherExiledWithSource {
            self.grants.retain(|other| {
                other.until != grant.until
                    || other.origin != grant.origin
                    || other.object == grant.object
            });
        }
        let mut next = 0;
        for existing in self
            .grants
            .iter()
            .filter(|other| other.object == grant.object)
        {
            grant.key = existing.key;
            if *existing == grant {
                return;
            }
            next = next.max(existing.key + 1);
        }
        grant.key = next;
        self.grants.push(grant);
    }

    /// A group number no live grant uses.
    pub fn next_group(&self) -> u32 {
        self.grants
            .iter()
            .filter_map(|grant| grant.group)
            .max()
            .map_or(0, |group| group + 1)
    }

    /// Playing `object` through grant `key` ends the other grants issued by
    /// the same instruction.
    pub fn end_group_of(&mut self, object: ObjectId, key: usize) {
        let group = self
            .grants
            .iter()
            .find(|grant| grant.object == object && grant.key == key)
            .and_then(|grant| grant.group);
        if let Some(group) = group {
            self.grants
                .retain(|grant| grant.group != Some(group) || grant.object == object);
        }
    }

    pub fn is_empty(&self) -> bool {
        self.grants.is_empty() && self.spent_types.is_empty() && self.face_down.is_empty()
    }
}

/// Airbend's alternative cost (CR 701.65a).
const AIRBEND_COST: &str = "{2}";

/// The cost of the foretell special action (CR 702.143a).
pub(crate) const FORETELL_ACTION_COST: &str = "{2}";

impl Game {
    /// Each surviving card of an airbent object can be cast independently.
    pub(super) fn grant_airbend_cast(&mut self, object_id: ObjectId) {
        let owner = self.state[object_id].owner;
        self.grant_if_exiled(object_id, |object| {
            PlayGrant::new(
                object,
                owner,
                PlayDuration::WhileInZone,
                PlayTerms {
                    cost: PlayCost::Mana(ManaCost::parse(AIRBEND_COST)),
                    ..PlayTerms::default()
                },
            )
        });
    }

    /// Foretell costs {2} during the player's turn (CR 702.143a).
    pub(super) fn can_foretell_from_hand(&self, player: PlayerId, object: ObjectId) -> bool {
        self.is_active_player(player)
            && self.state[object].foretell().is_some()
            && self.can_pay_mana_cost(player, &ManaCost::parse(FORETELL_ACTION_COST))
    }

    /// The foretell special action: pay {2} and exile `card` face down
    /// without using the stack. Its owner may cast it on a later turn for
    /// its foretell cost.
    pub(crate) fn foretell(&mut self, player: PlayerId, card: CardId) -> Result<(), AgentError> {
        let object = self.state.object_of(card);
        if !self.state.zones.contains(object, ZoneType::Hand, player)
            || !self.can_foretell_from_hand(player, object)
        {
            return Err(AgentError("card cannot be foretold now".into()));
        }
        let cost = ManaCost::parse(FORETELL_ACTION_COST);
        self.announce(Announcement::Foretell, |game| {
            game.produce_mana(player, &cost)?;
            game.begin_mana_spend(
                player,
                cost,
                SpendCompletion::Foretell(card),
                EffectFrame::new(player, Vec::new()),
            )
        })
    }

    pub(crate) fn complete_foretell(&mut self, player: PlayerId, card: CardId) {
        let turn = self.state.turn.turn_number;
        let face_down = ZoneEntry {
            face_down: true,
            ..ZoneEntry::default()
        };
        let object = self.state.object_of(card);
        let owner = self.state[object].owner;
        if let Some(exiled) = self.latest_appearance(object).and_then(|appearance| {
            self.move_object_with_entry(appearance, ZoneType::Exile, face_down)
        }) {
            let exiled = exiled.arrival.into_id();
            self.grant_if_exiled(exiled, |object| PlayGrant {
                granted_turn: Some(turn),
                keyword: Some(PlayKeyword::Foretold),
                ..PlayGrant::new(
                    object,
                    player,
                    PlayDuration::WhileInZone,
                    PlayTerms {
                        face: PlayFace::FrontOnly,
                        cost: PlayCost::Foretell,
                        ..PlayTerms::default()
                    },
                )
            });
            self.let_look_at_face_down(
                exiled,
                FaceDownViewer::Player(owner),
                None,
                LookDuration::WhileExiled,
            );
        }
        self.complete_announcement(Announcement::Foretell);
        self.state.priority_mut().on_non_pass_action();
    }

    /// CR 702.170a: priority during the caster's main phase, with an empty stack.
    pub(super) fn plot(&mut self, player: PlayerId, object: ObjectId) -> Result<(), AgentError> {
        let cost = self
            .plot_cost(player, object)
            .filter(|cost| {
                self.state.priority.holder == player
                    && self.can_cast_sorceries(player)
                    && self.state.zones.contains(object, ZoneType::Hand, player)
                    && self.can_pay_mana_cost(player, cost)
            })
            .ok_or_else(|| AgentError("card cannot be plotted now".into()))?;
        let card = self
            .state
            .card_of(object)
            .ok_or_else(|| AgentError("plot must name a card".into()))?;
        self.announce(Announcement::Plot, |game| {
            game.produce_mana(player, &cost)?;
            game.begin_mana_spend(
                player,
                cost,
                SpendCompletion::Plot(card),
                EffectFrame::new(player, Vec::new()),
            )
        })
    }

    pub(super) fn complete_plot(&mut self, card: CardId) {
        let object = self.state.object_of(card);
        if let Some(exiled) = self.latest_appearance(object).and_then(|appearance| {
            self.move_object_with_entry(appearance, ZoneType::Exile, ZoneEntry::default())
        }) {
            self.become_plotted(exiled.arrival.into_id());
        }
        self.complete_announcement(Announcement::Plot);
        self.state.priority_mut().on_non_pass_action();
    }

    /// CR 702.170c–d: the owner can cast this exact exiled card at sorcery
    /// timing on a later turn, without paying its mana cost.
    pub(super) fn become_plotted(&mut self, object: ObjectId) {
        let grant = self.bind_play_grant(
            object,
            self.state[object].owner,
            PlayDuration::WhileInExileAfterThisTurn,
            PlayTerms {
                cost: PlayCost::WithoutPayingManaCost,
                sorcery_only: true,
                ..PlayTerms::default()
            },
        );
        self.grant_if_exiled(object, |_| PlayGrant {
            keyword: Some(PlayKeyword::Plot),
            ..grant
        });
    }

    /// Whether `player` may suspend `card` now (CR 702.62a, 116.2f): a card
    /// with suspend in their hand that they could begin to cast, with its
    /// suspend cost available. Mana cost and targets don't matter.
    /// `locked` is `nonmana_priority_locked(player)`.
    pub(crate) fn can_suspend(&self, player: PlayerId, card: CardId, locked: bool) -> bool {
        let object = self.state.object_of(card);
        let Some((_, cost)) = self.state[object].suspend() else {
            return false;
        };
        let cast = CastChoices::default();
        !locked
            && self.state.zones.contains(object, ZoneType::Hand, player)
            && (self.can_cast_sorceries(player) || self.has_instant_timing(player, object, &cast))
            && !self.cast_source_prohibited(player, object)
            && self.with_layer_board(|board| {
                let prohibitions = &board.play_rules[player.0].cast_prohibitions;
                prohibitions.is_empty()
                    || self
                        .check_cast_prohibitions(player, object, &cast, prohibitions)
                        .is_ok()
            })
            && self.can_pay_mana_cost(player, cost)
    }

    /// The suspend special action: pay the suspend cost and exile `card`
    /// face up with its time counters, without using the stack.
    pub(crate) fn suspend(&mut self, player: PlayerId, card: CardId) -> Result<(), AgentError> {
        if !self.can_suspend(player, card, self.nonmana_priority_locked(player)) {
            return Err(AgentError("card cannot be suspended now".into()));
        }
        let object = self.state.object_of(card);
        let Some((_, cost)) = self.state[object].suspend() else {
            return Err(AgentError("card has no suspend".into()));
        };
        let cost = cost.clone();
        self.announce(Announcement::Suspend, |game| {
            game.produce_mana(player, &cost)?;
            game.begin_mana_spend(
                player,
                cost,
                SpendCompletion::Suspend(card),
                EffectFrame::new(player, Vec::new()),
            )
        })
    }

    pub(crate) fn complete_suspend(&mut self, card: CardId) {
        let object = self.state.object_of(card);
        if let Some((time, _)) = self.state[object].suspend() {
            let mut entry = ZoneEntry::default();
            entry.counters.change(CounterKind::Time, i32::from(time));
            if let Some(appearance) = self.latest_appearance(object) {
                let _ = self.move_object_with_entry(appearance, ZoneType::Exile, entry);
            }
        }
        self.complete_announcement(Announcement::Suspend);
        self.state.priority_mut().on_non_pass_action();
    }

    /// Whether `object` is a foretold card: cast for its foretell cost, and
    /// fillable only by a foretell-bearing card when determinized.
    pub(crate) fn is_foretold(&self, object: ObjectId) -> bool {
        self.grants_naming(object)
            .any(|grant| grant.is_keyword(PlayKeyword::Foretold))
    }

    /// Whether `object` is a warped card in exile (CR 702.185b).
    pub(crate) fn is_warped(&self, object: ObjectId) -> bool {
        self.state.zones.zone_of(object) == Some(ZoneType::Exile)
            && self.grants_naming(object).any(|grant| grant.terms.warped)
    }

    fn face_down_record(&self, object: ObjectId) -> Option<&FaceDownExile> {
        if self.state.zones.zone_of(object) != Some(ZoneType::Exile) {
            return None;
        }
        self.state
            .cast_permissions
            .face_down
            .iter()
            .find(|record| record.object == object)
    }

    /// Whether `object` lies face down in exile (CR 406.3).
    pub(crate) fn is_face_down_in_exile(&self, object: ObjectId) -> bool {
        self.face_down_record(object).is_some()
    }

    /// Grant permission to look at this exact exiled appearance, subject to
    /// `condition` when present.
    pub(crate) fn let_look_at_face_down(
        &mut self,
        object: ObjectId,
        viewer: FaceDownViewer,
        condition: Option<crate::state::ability::Condition>,
        until: LookDuration,
    ) {
        if self.state.zones.zone_of(object) != Some(ZoneType::Exile) {
            return;
        }
        if let Some(record) = self
            .state
            .cast_permissions_mut()
            .face_down
            .iter_mut()
            .find(|record| record.object == object)
        {
            record.viewer = Some(viewer);
            record.condition = condition;
            record.ends_this_turn = until == LookDuration::ThisTurn;
        }
    }

    /// A face-down card is hidden unless the viewer shares a permitted
    /// player's information and that player's permission condition holds.
    pub(crate) fn hides_face_down_exile(&self, object: ObjectId, viewer: PlayerId) -> bool {
        self.face_down_record(object)
            .is_some_and(|record| record.hidden_from(self, viewer))
    }

    /// `owner`'s face-down exiled cards hidden from `viewer`, in exile
    /// order. The sampler further excludes exact captured subjects.
    pub(crate) fn hidden_face_down_exile(
        &self,
        owner: PlayerId,
        viewer: PlayerId,
    ) -> Vec<ObjectId> {
        self.state
            .zones
            .zone_objects(ZoneType::Exile, owner)
            .iter()
            .copied()
            .filter(|object| self.hides_face_down_exile(*object, viewer))
            .collect()
    }

    /// Bind any cost and duration that are measured when the grant is created.
    pub(super) fn bind_play_grant(
        &self,
        object: ObjectId,
        player: PlayerId,
        until: PlayDuration,
        terms: PlayTerms,
    ) -> PlayGrant {
        PlayGrant {
            fixed_cost: (terms.cost == PlayCost::WaterbendManaValue)
                .then(|| ManaCost::default().with_generic(self.object_mana_value(object))),
            granted_turn: matches!(
                until,
                PlayDuration::ThroughYourNextTurn | PlayDuration::WhileInExileAfterThisTurn
            )
            .then_some(self.state.turn.turn_number),
            ..PlayGrant::new(object, player, until, terms)
        }
    }

    /// Link the exiled arrival `exiled` to `source`: while `player` controls
    /// `source`, they may cast it during their turn as `linked` allows (Hama,
    /// Azula). Each arrival of a melded pair costs its own mana value.
    pub(crate) fn grant_exile_linked(
        &mut self,
        exiled: ObjectId,
        player: PlayerId,
        source: ObjectId,
        until: PlayDuration,
        terms: PlayTerms,
    ) {
        let grant = self.bind_play_grant(exiled, player, until, terms);
        self.grant_if_exiled(exiled, |_| PlayGrant {
            source: Some(source),
            ..grant
        });
    }

    /// Add the grant `grant` builds for the exiled `object_id`. A token, or a
    /// card a replacement kept out of exile, receives no grant.
    fn grant_if_exiled(&mut self, object_id: ObjectId, grant: impl FnOnce(ObjectId) -> PlayGrant) {
        if self.state.zones.zone_of(object_id) != Some(ZoneType::Exile)
            || !self.state[object_id].is_card()
        {
            return;
        }
        self.state.cast_permissions_mut().grant(grant(object_id));
    }

    /// "This turn" grants end in the cleanup step (CR 514.2), and "until the
    /// end of your next turn" ones in that of the permitted player's next
    /// turn.
    pub(crate) fn expire_turn_cast_grants(&mut self) {
        let (active, turn) = (self.active_player(), self.state.turn.turn_number);
        let keeps = |grant: &PlayGrant| match grant.until {
            PlayDuration::ThisTurn => false,
            PlayDuration::ThroughYourNextTurn => !grant
                .granted_turn
                .is_some_and(|granted| grant.player == active && turn > granted),
            _ => true,
        };
        let stale = |game: &Self, record: &FaceDownExile| {
            game.state.zones.zone_of(record.object) != Some(ZoneType::Exile)
        };
        let permissions = &self.state.cast_permissions;
        // Cleanup with nothing to expire writes nothing, so warmed caches
        // survive every ordinary turn boundary.
        if permissions.spent_types.is_empty()
            && permissions.grants.iter().all(keeps)
            && !permissions
                .face_down
                .iter()
                .any(|record| record.ends_this_turn || stale(self, record))
        {
            return;
        }
        let live: Vec<bool> = permissions
            .face_down
            .iter()
            .map(|record| !stale(self, record))
            .collect();
        let permissions = self.state.cast_permissions_mut();
        permissions.spent_types.clear();
        let mut live = live.into_iter();
        permissions.face_down.retain_mut(|record| {
            if record.ends_this_turn {
                *record = FaceDownExile::new(record.object);
            }
            live.next().unwrap_or(true)
        });
        permissions.grants.retain(keeps);
    }

    /// "For as long as you control [source]" ends the moment that stops being
    /// true, and regaining control does not restore it (CR 611.2b).
    pub(crate) fn prune_lost_control_play_grants(&mut self) {
        let lost = |game: &Self, grant: &PlayGrant| {
            grant.until == PlayDuration::WhileControllingSource
                && game.grant_player(grant).is_none()
        };
        if self
            .state
            .cast_permissions
            .grants
            .iter()
            .any(|grant| lost(self, grant))
        {
            let kept: Vec<_> = self
                .state
                .cast_permissions
                .grants
                .iter()
                .map(|grant| !lost(self, grant))
                .collect();
            let mut kept = kept.into_iter();
            self.state
                .cast_permissions_mut()
                .grants
                .retain(|_| kept.next().unwrap_or(true));
        }
    }

    /// "Until your next end step" grants end as the permitted player's end
    /// step begins (CR 513.1), before its triggers. A grant made during that
    /// step was not yet present, so it lasts until the player's next one,
    /// including an additional end step. Checked before writing, since a
    /// write advances every state revision.
    pub(crate) fn expire_end_step_cast_grants(&mut self, active: PlayerId) {
        let expires = |grant: &PlayGrant| {
            grant.until == PlayDuration::UntilYourNextEndStep && grant.player == active
        };
        if self.state.cast_permissions.grants.iter().any(expires) {
            self.state
                .cast_permissions_mut()
                .grants
                .retain(|grant| !expires(grant));
        }
    }

    /// `UntilYourNextTurn` grants end as their effect controller's turn
    /// begins (CR 502.1). Checked before writing, like the end-step sweep.
    pub(crate) fn expire_next_turn_cast_grants(&mut self, active: PlayerId) {
        let expires = |grant: &PlayGrant| {
            grant.until == PlayDuration::UntilYourNextTurn
                && grant.expires_on_turn_of.unwrap_or(grant.player) == active
        };
        if self.state.cast_permissions.grants.iter().any(expires) {
            self.state
                .cast_permissions_mut()
                .grants
                .retain(|grant| !expires(grant));
        }
    }

    /// Grants issued to an exact appearance, including the one a spell left
    /// when it moved to the stack during announcement (CR 601.2a).
    pub(super) fn issued_grants(&self, object: ObjectId) -> impl Iterator<Item = &PlayGrant> {
        self.state
            .cast_permissions
            .grants
            .iter()
            .filter(move |grant| grant.object == object)
    }

    /// The grants naming this exact card in its current zone appearance (CR 400.7).
    fn grants_naming(&self, object: ObjectId) -> impl Iterator<Item = &PlayGrant> {
        self.issued_grants(object)
            .filter(move |_| self.state.zones.zone_of(object).is_some())
    }

    pub(crate) fn grant_by_key(&self, object: ObjectId, key: usize) -> Option<&PlayGrant> {
        self.grants_naming(object).find(|grant| grant.key == key)
    }

    /// The battlefield appearance keeping this particular spell copy prepared.
    pub(crate) fn preparation_source(&self, object: ObjectId) -> Option<ObjectId> {
        if self.state[object].kind() != crate::state::game_object::ObjectKind::Copy
            || self.state.zones.zone_of(object) != Some(ZoneType::Exile)
        {
            return None;
        }
        let (grant, _) = self
            .play_grants_on(object)
            .find(|(grant, _)| grant.is_keyword(PlayKeyword::Prepared))?;
        grant.source
    }

    /// Resolve the caster independently of timing and payment. Preparation follows
    /// its source, while a fixed-player grant may require continued control.
    #[inline]
    pub(crate) fn grant_player(&self, grant: &PlayGrant) -> Option<PlayerId> {
        match grant.until {
            PlayDuration::ThisTurn
            | PlayDuration::ThroughYourNextTurn
            | PlayDuration::UntilYourNextEndStep
            | PlayDuration::UntilYourNextTurn
            | PlayDuration::WhileInZone
            | PlayDuration::WhileInExileAfterThisTurn
            | PlayDuration::UntilAnotherExiledWithSource => Some(grant.player),
            PlayDuration::WhileControllingSource
            | PlayDuration::WhileSourceOnBattlefield
            | PlayDuration::WhileSourceFunctions => {
                let id = self.lookup_current_permanent(grant.source?).ok()?;
                let controller = self.state.permanents[id].as_ref()?.controller;
                match grant.until {
                    PlayDuration::WhileControllingSource => {
                        (controller == grant.player).then_some(controller)
                    }
                    PlayDuration::WhileSourceFunctions if !self.source_keeps_abilities(id) => None,
                    _ => Some(controller),
                }
            }
        }
    }

    /// The first spell face the permission can price for a viewer. A grant
    /// that only plays a land still has visible terms, with no casting cost.
    pub(crate) fn grant_display_face(&self, grant: &PlayGrant) -> Option<&PrintedCharacteristics> {
        let card = &self.state[grant.object];
        let mut land = None;
        for profile in card.spell_profiles() {
            if profile == SpellProfile::BackFace && !card.modal_back {
                continue; // A transforming back face needs disturb.
            }
            let Some(face) = spell_face(card, profile) else {
                continue;
            };
            if self.play_terms_permit_face(
                grant.object,
                profile,
                face,
                &grant.terms,
                Asker::SourceNotKept,
            ) {
                if !face.types.is_land() {
                    return Some(face);
                }
                land = Some(face.as_ref());
            }
        }
        land
    }

    pub(super) fn cast_play_permission(
        &self,
        object: ObjectId,
        cast: &super::game::CastChoices,
    ) -> Option<PlayPermission<'_>> {
        let route = cast.route?;
        if let (Some(origin), PlayRoute::Grant(key)) = (cast.origin, route) {
            return self
                .issued_grants(origin.object)
                .find(|grant| grant.key == key)
                .map(PlayPermission::Grant);
        }
        self.resolve_play_permission(object, route)
    }

    pub(super) fn resolve_play_permission(
        &self,
        object: ObjectId,
        route: PlayRoute,
    ) -> Option<PlayPermission<'_>> {
        match route {
            PlayRoute::Hand => None,
            PlayRoute::Grant(key) => self.grant_by_key(object, key).map(PlayPermission::Grant),
            PlayRoute::SelfCard(slot) => {
                // Disturb selects the back face for the spell, but the
                // permission still comes from the original front.
                let play = self.state[object]
                    .retained_base()
                    .1
                    .statics
                    .get(usize::from(slot))?
                    .play_permission()?;
                Some(PlayPermission::Printed(play))
            }
            PlayRoute::Static { source, slot, .. } => self.with_layer_board(|board| {
                board
                    .play_rules
                    .iter()
                    .flat_map(|rules| &rules.play_permissions)
                    .find(|entry| entry.source == source && entry.slot == slot)
                    .cloned()
                    .map(PlayPermission::Static)
            }),
        }
    }

    pub fn play_route_code(&self, object: ObjectId, route: PlayRoute) -> Option<u8> {
        match route {
            PlayRoute::Hand => Some(1),
            PlayRoute::Grant(_) => Some(6),
            _ => self
                .resolve_play_permission(object, route)?
                .static_play()
                .map(static_play_code),
        }
    }

    /// The permission naming this exact card, whatever its timing,
    /// for viewers to inspect. A grant tied to a source that has left the
    /// battlefield can never be used again and is not shown.
    pub(crate) fn play_grants_on(
        &self,
        object: ObjectId,
    ) -> impl Iterator<Item = (&PlayGrant, PlayerId)> {
        self.grants_naming(object)
            .filter_map(|grant| Some((grant, self.grant_player(grant)?)))
    }

    /// Exiled objects `player` may have a play for, each once: those they
    /// hold grants for, then counter-marked cards while a permanent of theirs
    /// lets them play some. Priority already visits their graveyard, and
    /// `play_routes` decides which routes are open now.
    pub(super) fn exile_playable_objects<'a>(
        &'a self,
        player: PlayerId,
        rules: &'a PlayerPlayRules,
    ) -> impl Iterator<Item = ObjectId> + 'a {
        // Every input below names a live exile appearance. Only one generation
        // of a slot can be live, so common slots need just one bit each.
        let mut seen = [0u64; 4];
        let mut overflow = BTreeSet::new();
        let linked = rules
            .play_permissions
            .iter()
            .flat_map(|entry| {
                entry
                    .ability
                    .from
                    .places()
                    .iter()
                    .filter_map(move |place| match *place {
                        PlayScope::ExiledWithSource { owner, this_turn } => {
                            Some((entry, owner, this_turn))
                        }
                        _ => None,
                    })
            })
            .flat_map(move |(entry, owner, this_turn)| {
                let source = self.linked_to_printed(entry.source);
                let turn = self.state.turn.turn_number;
                self.state
                    .exile_links
                    .iter()
                    .filter(move |link| {
                        link.linked_source() == source
                            && (!this_turn || link.turn == turn)
                            && self.state.zones.zone_of(link.exiled_object) == Some(ZoneType::Exile)
                            && owner
                                .includes(entry.controller, self.state[link.exiled_object].owner)
                    })
                    .map(|link| link.exiled_object)
            });
        let places = || {
            rules
                .play_permissions
                .iter()
                .flat_map(|entry| entry.ability.from.places())
        };
        let chosen_play = places().any(|place| matches!(place, PlayScope::ExiledWithChosen));
        let chosen = chosen_play
            .then(|| self.state.exile_links.iter())
            .into_iter()
            .flatten()
            .filter(move |link| {
                self.state.zones.zone_of(link.exiled_object) == Some(ZoneType::Exile)
                    && self
                        .state
                        .emblem_named_objects()
                        .any(|named| named == link.source)
            })
            .map(|link| link.exiled_object);
        let marked_play =
            places().any(|place| matches!(place, PlayScope::ExiledWithCounter { .. }));
        let exile_play = places().any(|place| {
            matches!(
                place,
                PlayScope::Zone {
                    zone: ZoneType::Exile,
                    ..
                }
            )
        });
        let exile = [PlayerId(0), PlayerId(1)]
            .into_iter()
            .filter(move |_| exile_play)
            .flat_map(|owner| {
                self.state
                    .zones
                    .zone_objects(ZoneType::Exile, owner)
                    .iter()
                    .copied()
            });
        let marked = marked_play
            .then(|| self.state.object_counters.keys())
            .into_iter()
            .flatten()
            .copied()
            .filter(move |object| self.state.zones.zone_of(*object) == Some(ZoneType::Exile));
        // "You may cast this card from exile": the card's own static works
        // while it lies face up there (CR 113.6b, 406.3).
        let own = self
            .state
            .has_printed_priority(ZoneType::Exile, player)
            .then(|| {
                self.state
                    .zones
                    .zone_objects(ZoneType::Exile, player)
                    .iter()
            })
            .into_iter()
            .flatten()
            .copied()
            .filter(move |object| {
                !self.is_face_down_in_exile(*object)
                    && self.state[*object].play_permissions().any(|play| {
                        play.from
                            .places()
                            .contains(&PlayScope::ThisCard(ZoneType::Exile))
                    })
            });
        self.state
            .cast_permissions
            .grants
            .iter()
            .filter(move |grant| {
                self.grant_player(grant) == Some(player)
                    && self.state.zones.zone_of(grant.object) == Some(ZoneType::Exile)
            })
            .map(|grant| grant.object)
            .chain(marked)
            .chain(linked)
            .chain(chosen)
            .chain(exile)
            .chain(own)
            .filter(move |object| {
                let Some(word) = seen.get_mut(object.slot() / 64) else {
                    return overflow.insert(*object);
                };
                let mask = 1u64 << (object.slot() % 64);
                let first = *word & mask == 0;
                *word |= mask;
                first
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::content_pack::default_content_pack;

    #[test]
    fn catalog_play_route_codes_follow_scope_and_keyword() {
        let mut seen = [false; 13];
        for definition in default_content_pack().definitions() {
            let front = &definition.printed;
            for face in std::iter::once(front)
                .chain(front.inset.iter().map(|inset| inset.characteristics()))
            {
                for play in face.play_permissions() {
                    let code = static_play_code(play);
                    let expected = match (play.from.clone(), play.keyword, play.limit) {
                        (
                            PlayScope::Zone {
                                zone: ZoneType::Hand,
                                ..
                            },
                            None | Some(PlayKeyword::Warp),
                            PlayLimit::Unlimited | PlayLimit::OnceEachTurn,
                        ) => 2,
                        (PlayScope::LibraryTop { .. }, None, PlayLimit::Unlimited) => 3,
                        (
                            PlayScope::ThisCard(ZoneType::Graveyard),
                            Some(PlayKeyword::Flashback),
                            _,
                        ) => 4,
                        (
                            PlayScope::Zone {
                                zone: ZoneType::Graveyard,
                                ..
                            },
                            None | Some(PlayKeyword::BeamMeUp),
                            PlayLimit::Unlimited,
                        ) if play.terms.leave_stack == LeaveStack::Exile => 5,
                        (
                            PlayScope::Zone {
                                zone: ZoneType::Graveyard,
                                ..
                            },
                            None
                            | Some(
                                PlayKeyword::Mayhem
                                | PlayKeyword::Sneak
                                | PlayKeyword::Escape
                                | PlayKeyword::Retrace,
                            ),
                            PlayLimit::OncePerPermanentTypeEachTurn | PlayLimit::Unlimited,
                        ) => 7,
                        (
                            PlayScope::Zone {
                                zone: ZoneType::Graveyard,
                                ..
                            },
                            None,
                            PlayLimit::OnceEachTurn,
                        ) => 7,
                        (PlayScope::ExiledWithCounter { .. }, None, PlayLimit::Unlimited) => 8,
                        (
                            PlayScope::ThisCard(ZoneType::Graveyard),
                            None
                            | Some(
                                PlayKeyword::Mayhem
                                | PlayKeyword::Harmonize
                                | PlayKeyword::BeamMeUp
                                | PlayKeyword::Aftermath
                                | PlayKeyword::Escape
                                | PlayKeyword::Blitz,
                            ),
                            PlayLimit::Unlimited,
                        ) => 9,
                        (PlayScope::ThisCard(ZoneType::Exile), None, PlayLimit::Unlimited) => 9,
                        (
                            PlayScope::ThisCard(ZoneType::Hand | ZoneType::Graveyard),
                            Some(PlayKeyword::Warp),
                            PlayLimit::Unlimited,
                        ) => 9,
                        (
                            PlayScope::ThisCard(ZoneType::Graveyard),
                            Some(PlayKeyword::Disturb),
                            _,
                        ) => 10,
                        (PlayScope::LibraryTop { .. }, None, PlayLimit::OnceEachTurn) => 11,
                        (
                            PlayScope::ExiledWithSource { .. }
                            | PlayScope::ExiledWithChosen
                            | PlayScope::AnyOf(_),
                            None,
                            _,
                        ) => 12,
                        shape => panic!("unclassified play permission on {}: {shape:?}", face.name),
                    };
                    assert_eq!(code, expected, "{}", face.name);
                    seen[usize::from(code)] = true;
                }
            }
        }
        for code in [2, 3, 4, 5, 7, 8, 9, 10, 11, 12] {
            assert!(seen[code], "missing catalog witness for route code {code}");
        }
    }
}
