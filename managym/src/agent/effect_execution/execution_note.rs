//! The words for each retained rules value. `Projection::field` writes a
//! value's tokens and its note together, so the note belongs to the type.
//! No impl formats with `Debug`, every match is exhaustive, and every struct
//! is destructured in full, so new data fails to compile until it has words.
//! Anonymous tuples have no type to own words: their call sites say them.
use crate::state::stack_object::AdditionalCostKind;
use std::{borrow::Cow, sync::Arc};

use crate::{
    agent::ability_description::{
        behold_description, card_type, choose_description, color_word, continuous_description,
        copy_exceptions_text, cost_description, counter_description, effects_description,
        keywords_description, mana_description, object_selector_description, paid_object_name,
        paid_object_verb, play_keyword_words, play_terms_description, predicate_description,
        toward_words, triggered_ability_description, value_choice_description, zone_word,
    },
    flow::{
        game::{CastAlternative, CastChoices, HarmonizeTap},
        payment::{CostComponent, CostPip, Help, TapPayment},
        proposed_event::{AttackingDestination, EventBinding, EventCause},
        turn::Bending,
    },
    state::{
        ability::{Actor, Effect, LibraryEnd, ObjectClause, ObjectSelector},
        binding::ZoneSelection,
        card::{CardDefId, CardType, Keywords, SpellProfile, ValueChoiceKind},
        effect::{CopyException, EffectDuration, Modification},
        game_object::{BattlefieldFacts, PermanentLki, PlayerId},
        mana::{Color, Mana, ManaCost, ManaSpending},
        payment::Toward,
        permanent::{CounterKind, Counters, Parity, ValueChoice},
        permission::{LeaveStack, PlayDuration, PlayKeyword},
        predicate::CardPredicate,
        subtype::CreatureTypes,
        zone::ZoneType,
    },
};

use super::ManaSpent;
use crate::cards::content_pack::default_content_pack;
use crate::state::card::TextSwap;

pub(super) trait ExecutionNote {
    fn note(&self) -> String;
}

impl<T: ExecutionNote + ?Sized> ExecutionNote for &T {
    fn note(&self) -> String {
        (**self).note()
    }
}

impl<T: ExecutionNote + ?Sized> ExecutionNote for Arc<T> {
    fn note(&self) -> String {
        (**self).note()
    }
}

impl<T: ExecutionNote + ToOwned + ?Sized> ExecutionNote for Cow<'_, T> {
    fn note(&self) -> String {
        (**self).note()
    }
}

fn list<'a, T: ExecutionNote + 'a>(items: impl IntoIterator<Item = &'a T>) -> String {
    let words: Vec<_> = items.into_iter().map(ExecutionNote::note).collect();
    if words.is_empty() {
        return "none".into();
    }
    format!("[{}]", words.join(", "))
}

impl<T: ExecutionNote> ExecutionNote for [T] {
    fn note(&self) -> String {
        list(self)
    }
}

impl<T: ExecutionNote> ExecutionNote for Vec<T> {
    fn note(&self) -> String {
        list(self)
    }
}

impl<T: ExecutionNote, const N: usize> ExecutionNote for [T; N] {
    fn note(&self) -> String {
        list(self)
    }
}

impl<T: ExecutionNote> ExecutionNote for Option<T> {
    fn note(&self) -> String {
        self.as_ref()
            .map_or_else(|| "none".into(), ExecutionNote::note)
    }
}

macro_rules! displayed {
    ($($type:ty),*) => {
        $(impl ExecutionNote for $type {
            fn note(&self) -> String {
                self.to_string()
            }
        })*
    };
}
displayed!(bool, u8, u16, u32, i32, usize, str);

impl ExecutionNote for PlayerId {
    fn note(&self) -> String {
        format!("seat {}", self.0 + 1)
    }
}

impl ExecutionNote for Actor {
    fn note(&self) -> String {
        match self {
            Actor::You => "you",
            Actor::Opponent => "your opponents",
            Actor::AnyPlayer => "any player",
        }
        .into()
    }
}

impl ExecutionNote for CardDefId {
    fn note(&self) -> String {
        default_content_pack()
            .definition(*self)
            .map_or_else(|| "an unrevealed card".into(), |card| card.name.to_string())
    }
}

/// Instructions still to run. An empty list says nothing was left.
impl ExecutionNote for [Effect] {
    fn note(&self) -> String {
        if self.is_empty() {
            "none".into()
        } else {
            effects_description(self)
        }
    }
}

impl ExecutionNote for Vec<Effect> {
    fn note(&self) -> String {
        self.as_slice().note()
    }
}

impl ExecutionNote for ObjectClause {
    fn note(&self) -> String {
        choose_description(self)
    }
}

impl ExecutionNote for CardPredicate {
    fn note(&self) -> String {
        predicate_description(self, "card")
    }
}

impl ExecutionNote for CounterKind {
    fn note(&self) -> String {
        counter_description(*self).into()
    }
}

/// "2 +1/+1 counters".
impl ExecutionNote for (CounterKind, i32) {
    fn note(&self) -> String {
        counted_counters(self.0, i64::from(self.1))
    }
}

/// "if it is a creature, 1 +1/+1 counter".
impl ExecutionNote for (CardPredicate, CounterKind, i32) {
    fn note(&self) -> String {
        format!(
            "if it is {}, {}",
            predicate_description(&self.0, "card"),
            counted_counters(self.1, i64::from(self.2))
        )
    }
}

pub(super) fn counted_counters(kind: CounterKind, count: i64) -> String {
    let noun = if count == 1 { "counter" } else { "counters" };
    format!("{count} {} {noun}", counter_description(kind))
}

impl ExecutionNote for CardType {
    fn note(&self) -> String {
        card_type(*self).into()
    }
}

impl ExecutionNote for Color {
    fn note(&self) -> String {
        color_word(*self).into()
    }
}

impl ExecutionNote for Mana {
    fn note(&self) -> String {
        mana_description(self)
    }
}

impl ExecutionNote for ZoneType {
    fn note(&self) -> String {
        zone_word(*self).into()
    }
}

impl ExecutionNote for LibraryEnd {
    fn note(&self) -> String {
        match self {
            LibraryEnd::Top => "top".into(),
            LibraryEnd::Bottom => "bottom".into(),
            LibraryEnd::BottomRandom => "bottom in a random order".into(),
            LibraryEnd::FromTop(depth) => format!("{depth} from the top"),
        }
    }
}

impl ExecutionNote for SpellProfile {
    fn note(&self) -> String {
        match self {
            SpellProfile::Front => "front",
            SpellProfile::Adventure => "adventure",
            SpellProfile::Omen => "omen",
            SpellProfile::BackFace => "back face",
            SpellProfile::Swapped(TextSwap::Cleave) => "cleaved",
            SpellProfile::Swapped(TextSwap::Overload) => "overloaded",
            SpellProfile::Swapped(TextSwap::Bestow) => "bestowed",
            SpellProfile::FaceDown => "face down",
            SpellProfile::SplitLeft => "left half",
            SpellProfile::SplitRight => "right half",
            SpellProfile::SplitFused => "fused",
            SpellProfile::Prototype => "prototype",
        }
        .into()
    }
}

impl ExecutionNote for PlayKeyword {
    fn note(&self) -> String {
        match self {
            Self::AlternativeCost => "its alternative cost".into(),
            _ => play_keyword_words(*self).into(),
        }
    }
}

impl ExecutionNote for PlayDuration {
    fn note(&self) -> String {
        match self {
            PlayDuration::ThisTurn => "this turn",
            PlayDuration::ThroughYourNextTurn => "through your next turn",
            PlayDuration::UntilYourNextEndStep => "until your next end step",
            PlayDuration::UntilYourNextTurn => "until your next turn",
            PlayDuration::WhileInZone => "while it stays there",
            PlayDuration::UntilAnotherExiledWithSource => {
                "until another card is exiled with the source"
            }
            PlayDuration::WhileControllingSource => "while you control the source",
            PlayDuration::WhileSourceOnBattlefield => "while the source is on the battlefield",
            PlayDuration::WhileSourceFunctions => "while the source's ability functions",
            PlayDuration::WhileInExileAfterThisTurn => "while exiled, after this turn",
        }
        .into()
    }
}

impl ExecutionNote for crate::state::permission::PlayTerms {
    fn note(&self) -> String {
        play_terms_description(self)
    }
}

impl ExecutionNote for EventCause {
    fn note(&self) -> String {
        match self {
            EventCause::Effect => "an effect",
            EventCause::Cost => "a cost",
            EventCause::TurnAction => "a turn-based action",
            EventCause::StateBasedAction => "a state-based action",
        }
        .into()
    }
}

impl ExecutionNote for ValueChoiceKind {
    fn note(&self) -> String {
        value_choice_description(self)
    }
}

impl ExecutionNote for ValueChoice {
    fn note(&self) -> String {
        match self {
            ValueChoice::Color(color) => color.note(),
            ValueChoice::CreatureType(name)
            | ValueChoice::CardName(name)
            | ValueChoice::BasicLandType(name)
            | ValueChoice::AnchorWord(name) => name.clone(),
            ValueChoice::CardType(card) => card.note(),
            ValueChoice::Opponent(player) | ValueChoice::Player(player) => player.note(),
            ValueChoice::Number(number) => number.to_string(),
            ValueChoice::Parity(Parity::Odd) => "odd".into(),
            ValueChoice::Parity(Parity::Even) => "even".into(),
            ValueChoice::Objects(objects) => format!("{} chosen objects", objects.len()),
        }
    }
}

impl ExecutionNote for ZoneSelection {
    fn note(&self) -> String {
        let ZoneSelection {
            owner,
            zone,
            predicate,
        } = self;
        format!("{} in {}'s {}", predicate.note(), owner.note(), zone.note())
    }
}

impl ExecutionNote for CopyException {
    fn note(&self) -> String {
        copy_exceptions_text(std::slice::from_ref(self))
    }
}

impl ExecutionNote for Modification {
    fn note(&self) -> String {
        continuous_description(
            &ObjectSelector::This,
            &self.map_amount(|amount| (*amount).into()),
            EffectDuration::Indefinite,
        )
    }
}

impl ExecutionNote for ManaSpent {
    fn note(&self) -> String {
        let ManaSpent {
            amounts,
            entry_counters,
            gains,
            copies,
            cant_be_countered,
        } = self;
        let mut text = mana_description(&Mana {
            mana: *amounts,
            ..Default::default()
        });
        if *entry_counters > 0 {
            text.push_str(&format!(
                "; enters with {entry_counters} additional +1/+1 counter(s)"
            ));
        }
        for keyword in gains {
            text.push_str(&format!("; gains {}", keyword.printed()));
        }
        if *cant_be_countered {
            text.push_str("; the spell can't be countered");
        }
        if *copies > 0 {
            text.push_str(&format!("; copied {copies} time(s)"));
        }
        text
    }
}

impl ExecutionNote for CastChoices {
    fn note(&self) -> String {
        let CastChoices {
            leave_stack,
            profile,
            route,
            limited_route,
            flash_cleanup_sacrifice,
            from_prepared,
            alternative,
            x,
            announced_costs,
            harmonize,
            emerge,
            additional_cost,
            priced_modes,
            hybrid,
            spending,
            resolving,
            // Where the card was cast from; its reference says that.
            origin: _,
            count_announced,
            window_keyword,
        } = self;
        let mut facts = Vec::new();
        let kicks = announced_costs.kicker_count();
        let squad = announced_costs.paid_count(AdditionalCostKind::Squad);
        if *count_announced && kicks == 0 && squad == 0 {
            facts.push(format!(
                "additional cost count {}",
                announced_costs.paid_count(AdditionalCostKind::AnyNumber)
            ));
        }
        if let Some(keyword) = window_keyword {
            if *keyword == PlayKeyword::Plot {
                facts.push("cast from exile as a plotted card".into());
            } else {
                facts.push(format!("cast with {}", keyword.note()));
            }
        }
        if !profile.is_front() {
            facts.push(format!("{} face", profile.note()));
        }
        if route.is_some() {
            facts.push("by a play permission".into());
        }
        for (set, words) in [
            (*limited_route, "uses a limited permission"),
            (
                *flash_cleanup_sacrifice,
                "uses its own flash and sacrifices at cleanup",
            ),
            (*from_prepared, "a prepared copy"),
            (
                announced_costs.has_flash_surcharge(),
                "paying extra for flash",
            ),
            (announced_costs.was_buyback_paid(), "buyback paid"),
            (
                announced_costs.was_evidence_collected(),
                "evidence collected",
            ),
            (kicks == 1, "kicked"),
            (
                announced_costs.paid_count(AdditionalCostKind::Bargain) > 0,
                "bargained",
            ),
            (
                announced_costs.paid_count(AdditionalCostKind::Offspring) > 0,
                "offspring paid",
            ),
            (announced_costs.gift_promised().is_some(), "gift promised"),
            (announced_costs.was_optional_paid(), "optional cost paid"),
            (*resolving, "cast during resolution"),
        ] {
            if set {
                facts.push(words.into());
            }
        }
        if kicks > 1 {
            facts.push(format!("kicked {kicks}"));
        }
        if squad > 0 {
            facts.push(format!("squad {squad}"));
        }
        match alternative {
            None => {}
            Some(CastAlternative::PayCountersManaValue(kind)) => facts.push(format!(
                "for {} counters equal to its mana value",
                counter_description(*kind)
            )),
            Some(CastAlternative::Discard) => {
                facts.push("by discarding a card instead of paying its mana cost".into())
            }
            Some(CastAlternative::Free) => facts.push("without paying its mana cost".into()),
            Some(CastAlternative::Permission) => facts.push("for the permission's cost".into()),
            Some(CastAlternative::Warp) => facts.push("for its warp cost".into()),
            Some(CastAlternative::TextSwap(keyword)) => {
                facts.push(format!("for its {} cost", keyword.word()));
            }
            Some(CastAlternative::FaceDown) => facts.push("face down".into()),
            Some(CastAlternative::Mana(mana)) => {
                facts.push(format!("for {}", cost_description(&mana.cost())));
            }
            Some(CastAlternative::Cost(index)) => {
                facts.push(format!("for alternative cost {}", index + 1));
            }
        }
        for (count, name) in [
            (usize::from(*x), "X ="),
            (usize::from(announced_costs.replicate_count()), "replicated"),
            (
                announced_costs.casualty_grants().count()
                    + announced_costs.paid_printed_casualty().count(),
                "casualty",
            ),
            (announced_costs.conspire_grants().count(), "conspired"),
        ] {
            if count > 0 {
                facts.push(format!("{name} {count}"));
            }
        }
        match harmonize {
            HarmonizeTap::Unchosen => {}
            HarmonizeTap::Declined => facts.push("no creature tapped to harmonize".into()),
            HarmonizeTap::Creature(_) => facts.push("a creature tapped to harmonize".into()),
        }
        if emerge.is_some() {
            facts.push("a permanent sacrificed to emerge".into());
        }
        if let Some(index) = additional_cost {
            facts.push(format!("additional cost option {}", index + 1));
        }
        for mode in (0..8).filter(|mode| priced_modes & (1 << mode) != 0) {
            facts.push(format!("paid mode {}", mode + 1));
        }
        if let Some(hybrid) = hybrid {
            let mana = ManaCost {
                cost: hybrid.mana,
                ..Default::default()
            };
            facts.push(format!(
                "{} hybrid symbols paid with {}",
                hybrid.count,
                cost_description(&mana)
            ));
        }
        match spending {
            None => {}
            Some(ManaSpending::AnyColor) => facts.push("mana of any color".into()),
            Some(ManaSpending::AnyType) => facts.push("mana of any type".into()),
        }
        match leave_stack {
            LeaveStack::Normal => {}
            LeaveStack::Exile => facts.push("exiled when it leaves the stack".into()),
            LeaveStack::ExileInsteadOfGraveyard => {
                facts.push("exiled instead of going to a graveyard".into());
            }
            LeaveStack::BottomOfLibraryInsteadOfGraveyard => {
                facts.push(
                    "put on the bottom of its owner's library instead of going to a graveyard"
                        .into(),
                );
            }
        }
        if facts.is_empty() {
            "normal".into()
        } else {
            facts.join(", ")
        }
    }
}

fn pip_words(pip: CostPip) -> String {
    match pip {
        CostPip::Fixed { color } => format!("{{{}}}", color.symbol()),
        CostPip::Hybrid { hybrid: [a, b] } => format!("{{{}/{}}}", a.symbol(), b.symbol()),
        CostPip::Phyrexian { phyrexian } => format!("{{{}/P}}", phyrexian.symbol()),
        CostPip::PhyrexianAny {} => "{P}".into(),
    }
}

/// " to crew", or nothing for a cost's printed part.
fn purpose(toward: Toward) -> String {
    match toward {
        Toward::Printed => String::new(),
        toward => format!(" ({})", toward_words(toward)),
    }
}

fn counted(count: usize, another: bool, predicate: &CardPredicate) -> String {
    let other = if another { "other " } else { "" };
    format!(
        "{count} {other}{}",
        predicate_description(
            predicate,
            if count == 1 {
                "permanent"
            } else {
                "permanents"
            }
        )
    )
}

/// Unlike [`CostComponent::label`], this keeps every predicate, kind and count.
impl ExecutionNote for CostComponent {
    fn note(&self) -> String {
        match self {
            Self::TapPower {
                power,
                toward,
                // Chosen creatures are their own visible references.
                selected: _,
            } => format!("tap creatures with total power {power}{}", purpose(*toward)),
            Self::SacrificePower { power } => {
                format!("sacrifice creatures with total power {power}")
            }
            Self::ExileTotalManaValue {
                predicate,
                another,
                owed,
            } => format!(
                "exile {} with total mana value {owed} more",
                counted(1, *another, predicate)
            ),
            Self::Tap(cost, toward) => format!(
                "tap {} untapped{}",
                counted(cost.count, cost.another, &cost.predicate),
                purpose(*toward)
            ),
            Self::Discard => "discard a card".into(),
            Self::RevealChosen => "reveal the creature type you chose".into(),
            Self::DiscardHand => "discard your hand".into(),
            Self::DiscardAtRandom => "discard a card at random".into(),
            Self::AnyOf(branches) => {
                let branches: Vec<_> = branches.iter().map(|parts| parts.note()).collect();
                format!("one of {}", branches.join(" or "))
            }
            Self::Exile { what, .. } => format!("exile {}", object_selector_description(what)),
            Self::Behold {
                predicate,
                remaining,
                exile,
                creature_type,
            } => {
                let mut text = behold_description(predicate, *remaining, *exile);
                if let Some(creature_type) = creature_type {
                    text.push_str(&format!(" of type {creature_type}"));
                }
                text
            }
            Self::BeholdChosenType {
                predicate,
                count,
                scope,
            } => {
                let mut text = format!(
                    "choose a creature type and behold {count}: {}",
                    predicate.note()
                );
                if let Some(scope) = scope {
                    text.push_str(&format!(
                        " (types narrowed to options {} to {})",
                        scope.start + 1,
                        scope.end
                    ));
                }
                text
            }
            Self::Blight(count) => format!("blight {count}"),
            Self::Choose(clause) => clause.note(),
            Self::Reveal(predicate) => format!("reveal: {}", predicate.note()),
            Self::DiscardMatching(predicate) => format!("discard: {}", predicate.note()),
            Self::Unattach(predicate) => format!("unattach from this: {}", predicate.note()),
            Self::ExileFromHand { predicate, .. } => {
                format!("exile from your hand: {}", predicate.note())
            }
            Self::Sacrifice(cost, toward) | Self::ReturnToHand(cost, toward) => {
                let verb = if matches!(self, Self::Sacrifice(..)) {
                    "sacrifice"
                } else {
                    "return to hand"
                };
                let attached = if cost.attached_to_source {
                    " attached to this"
                } else {
                    ""
                };
                let attached = if cost.distinct_names {
                    format!("{attached} with different names")
                } else {
                    attached.to_string()
                };
                format!(
                    "{verb} {}{attached}{}",
                    counted(cost.count, cost.another, &cost.predicate),
                    purpose(*toward)
                )
            }
            Self::Forage { exiled } => {
                format!("forage, with {exiled} graveyard cards chosen so far")
            }
            Self::ExileFromGraveyard {
                predicate,
                remaining,
            } => format!(
                "exile {remaining} more from your graveyard: {}",
                predicate.note()
            ),
            Self::ExileFromGraveyardSymbols {
                predicate,
                color,
                min_symbols,
                symbols,
            } => format!(
                "exile from your graveyard until {min_symbols} {} mana symbols \
                 ({symbols} so far): {}",
                color.note(),
                predicate.note()
            ),
            Self::CollectEvidence {
                min_value, value, ..
            } => {
                format!("collect evidence {min_value} ({value} mana value so far)")
            }
            Self::ExileFromGraveyardCardTypes {
                predicate,
                min_types,
                types,
            } => format!(
                "exile from your graveyard until {min_types} card types \
                 ({} so far): {}",
                types.len(),
                predicate.note()
            ),
            Self::Craft { slots, chosen, .. } if !slots.is_empty() => format!(
                "exile {} other permanents you control or cards in your graveyard, one per slot \
                 ({chosen} so far)",
                slots.len()
            ),
            Self::Craft {
                predicate,
                min,
                chosen,
                ..
            } => format!(
                "exile {min} or more other permanents you control or cards in your graveyard \
                 ({chosen} so far): {}",
                predicate.note()
            ),
            Self::Mana { cost, help } => {
                let Help {
                    waterbend,
                    convoke,
                    tap_creatures,
                    improvise,
                    delve,
                } = help;
                let mut text = format!("pay {}", cost_description(cost));
                if *waterbend > 0 {
                    text.push_str(&format!(", waterbend up to {waterbend}"));
                }
                if *convoke {
                    text.push_str(", with convoke");
                }
                if *tap_creatures {
                    text.push_str(", with tap creatures for mana");
                }
                if *improvise {
                    text.push_str(", with improvise");
                }
                if delve.is_some() {
                    text.push_str(", with delve");
                }
                text
            }
            Self::TapPays { options, .. } => {
                let options: Vec<_> = options
                    .iter()
                    .map(|TapPayment { toward, pip }| {
                        format!("{} by {}", pip_words(*pip), toward_words(*toward))
                    })
                    .collect();
                format!("choose what the tap pays: {}", options.join(" or "))
            }
            Self::RemoveCounters {
                from,
                kind,
                remaining,
                ..
            } => {
                let counters = match kind {
                    Some(kind) => counted_counters(*kind, i64::from(*remaining)),
                    None => format!("{remaining} counters of any kind"),
                };
                format!(
                    "remove {counters} from {}",
                    object_selector_description(from)
                )
            }
            Self::Life(life) => format!("pay {life} life"),
            Self::OpponentGainsLife(life) => format!("an opponent gains {life} life"),
            Self::LifeForMana(pip) => format!("pay 2 life for {}", pip_words(*pip)),
            Self::RemovePlayerCounters(kind, count) => {
                format!("pay {}", counted_counters(*kind, i64::from(*count)))
            }
            Self::GetCounters(kind, count) => {
                format!("get {}", counted_counters(*kind, i64::from(*count)))
            }
            Self::RemoveSourceCounters(kind, count) => format!(
                "remove {} from this",
                counted_counters(*kind, i64::from(*count))
            ),
            Self::AddCounters(kind, count) => {
                format!("put {} on this", counted_counters(*kind, i64::from(*count)))
            }
            Self::Loyalty(amount) => format!("loyalty {amount:+}"),
            Self::Source(how) => format!("{} this", paid_object_verb(*how)).to_ascii_lowercase(),
            Self::Grantor(_, how) => format!(
                "{} {}",
                paid_object_verb(*how).to_ascii_lowercase(),
                paid_object_name(&ObjectSelector::Grantor)
            ),
        }
    }
}

impl ExecutionNote for Bending {
    fn note(&self) -> String {
        match self {
            Bending::Water => "waterbend",
            Bending::Earth => "earthbend",
            Bending::Fire => "firebend",
            Bending::Air => "airbend",
        }
        .into()
    }
}

/// What the finished event batch hands back to its caller. Object identities
/// are written as visible references beside this note.
impl ExecutionNote for EventBinding {
    fn note(&self) -> String {
        match self {
            EventBinding::None => "nothing".into(),
            EventBinding::CountersPut => "the counters put".into(),
            EventBinding::CountersMoved => "the counters moved".into(),
            EventBinding::Moved {
                holder,
                reordered: _,
                linked,
                shuffle,
                library_end,
                reveal,
                attacking,
            } => {
                let mut facts = vec!["the cards moved".to_owned()];
                if let Some(holder) = holder {
                    facts.push(format!(
                        "until an opponent of {} becomes the monarch",
                        holder.note()
                    ));
                } else if linked.is_some() {
                    facts.push("linked to the source".into());
                }
                if *shuffle {
                    facts.push("then shuffle".into());
                }
                if let Some(end) = library_end {
                    facts.push(format!("library {}", end.note()));
                }
                if *reveal {
                    facts.push("revealed".into());
                }
                match attacking {
                    None => {}
                    Some(AttackingDestination::AnyDefender) => facts.push("attacking".into()),
                    Some(AttackingDestination::Player(player)) => {
                        facts.push(format!("attacking {}", player.note()));
                    }
                }
                facts.join(", ")
            }
            EventBinding::Monstrosity { amount, .. } => {
                format!("monstrosity {amount}")
            }
            EventBinding::ThisWay => "the objects affected this way".into(),
            EventBinding::Surveil => "surveil".into(),
            EventBinding::Countered { .. } => "the spells countered".into(),
            EventBinding::Destroyed => "the permanents destroyed".into(),
            EventBinding::OwnSacrifices => "your sacrifices".into(),
            EventBinding::Exploit { .. } => "the creature exploited".into(),
            EventBinding::LifeLost => "the life lost".into(),
            EventBinding::LifeExchange { player } => {
                format!("a life exchange with {}", player.note())
            }
            EventBinding::Damage { result: None } => "the damage dealt".into(),
            EventBinding::Damage {
                result: Some(clause),
            } => format!("the damage dealt, for clause {}", clause + 1),
            EventBinding::Deaths => "the deaths".into(),
            EventBinding::Combat => "combat".into(),
            EventBinding::Shuffle { players } => format!(
                "{} shuffle{}",
                players
                    .iter()
                    .map(|player| player.note())
                    .collect::<Vec<_>>()
                    .join(" and "),
                if players.len() == 1 { "s" } else { "" }
            ),
            EventBinding::Bending { player, kind } => {
                format!("{} {}s", player.note(), kind.note())
            }
            EventBinding::Created { attacking: false } => "the tokens created".into(),
            EventBinding::Created { attacking: true } => "the attacking tokens created".into(),
            EventBinding::Amass => "amass".into(),
            EventBinding::ExileLinked {
                actor,
                grantee,
                source: _,
                until,
                terms,
            } => format!(
                "cards exiled by {}; {} may play them {} ({})",
                actor.note(),
                grantee.note(),
                until.note(),
                terms.note()
            ),
            EventBinding::Milled => "the cards milled".into(),
            EventBinding::Draw {
                owed,
                start: _,
                applied: _,
            } => {
                let owed: Vec<_> = owed
                    .iter()
                    .map(|(player, count)| format!("{} draws {count}", player.note()))
                    .collect();
                if owed.is_empty() {
                    "the cards drawn".into()
                } else {
                    format!("still to draw: {}", owed.join(", "))
                }
            }
            EventBinding::Connive => "connive".into(),
            EventBinding::Explore => "explore".into(),
        }
    }
}

pub(super) fn keyword_and_counter_facts(keywords: &Keywords, counters: &Counters) -> Vec<String> {
    let keywords = keywords_description(keywords);
    (!keywords.is_empty())
        .then_some(keywords)
        .into_iter()
        .chain(
            counters
                .iter()
                .map(|(kind, count)| counted_counters(kind, count.into())),
        )
        .collect()
}

/// A departed permanent as it last existed, for rules that read it. Combat,
/// tap and attachment facts have their own `last known ...` notes. Ability
/// origins, grant keys and object ids stay internal.
pub(super) fn lki_characteristics_description(lki: &PermanentLki) -> String {
    let PermanentLki {
        designations: _,
        copiable: _,
        transforms,
        inherited_from,
        granted_abilities,
        keywords,
        permanent: _,
        creature_types,
        battlefield,
        attached_to: _,
        attachments: _,
        meld_partner: _,
        abilities_lost,
        dealt_damage_this_turn,
        saddled: _,
        power,
        toughness,
        counters,
        object: _,
        owner,
        controller,
        definition_id: _,
        presentation_id: _,
    } = lki;
    let BattlefieldFacts {
        types,
        subtypes,
        supertypes,
        colors,
        name,
        mana_value,
        is_legendary,
        token,
        // Their own notes.
        toxic: _,
        attacking: _,
        in_combat: _,
        tapped: _,
        entry_turn: _,
        // Not retained in this projection's tokens either.
        has_no_abilities: _,
        has_adventure: _,
        modified: _,
        entered_face_down: _,
        face_down: _,
        chosen: _,
    } = &**battlefield;

    let mut facts = vec![if name.is_empty() {
        "nameless".to_owned()
    } else {
        name.to_string()
    }];
    let type_words: Vec<_> = supertypes
        .iter()
        .map(|kind| kind.as_str())
        .chain(types.types.iter().map(|card| card_type(*card)))
        .collect();
    let mut type_line = type_words.join(" ");
    if !subtypes.is_empty() {
        type_line.push_str(&format!(" — {}", subtypes.join(" ")));
    }
    if !type_line.is_empty() {
        facts.push(type_line);
    }
    match creature_types {
        CreatureTypes::All => facts.push("every creature type".into()),
        CreatureTypes::Listed(listed) if !listed.is_empty() => {
            facts.push(format!("creature types: {}", listed.join(", ")));
        }
        CreatureTypes::Listed(_) => {}
    }
    facts.push(if colors.is_empty() {
        "colorless".into()
    } else {
        let words: Vec<_> = colors.iter().map(|color| color_word(*color)).collect();
        words.join(" and ")
    });
    facts.push(format!("mana value {mana_value}"));
    // Lands and planeswalkers have no power or toughness to read.
    if types.types.iter().any(|t| card_type(*t) == "creature") || (*power, *toughness) != (0, 0) {
        facts.push(format!("{power}/{toughness}"));
    }
    facts.extend(keyword_and_counter_facts(keywords, counters));
    for (set, words) in [
        (
            *is_legendary && !supertypes.iter().any(|s| s == "Legendary"),
            "legendary",
        ),
        (*token, "token"),
        (*abilities_lost, "lost all abilities"),
        (*dealt_damage_this_turn, "was dealt damage this turn"),
    ] {
        if set {
            facts.push(words.into());
        }
    }
    if *transforms > 0 {
        facts.push(format!("transformed {transforms} times"));
    }
    if let Some(definition) = inherited_from {
        facts.push(format!("has the abilities of {}", definition.note()));
    }
    for trigger in granted_abilities.iter() {
        facts.push(format!(
            "granted ‘{}’",
            triggered_ability_description(&trigger.ability, "permanent")
        ));
    }
    facts.push(format!("owned by {}", owner.note()));
    facts.push(format!("controlled by {}", controller.note()));
    facts.join("; ")
}
