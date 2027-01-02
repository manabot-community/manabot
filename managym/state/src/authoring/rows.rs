//! The top-level rows of a data file and what each must satisfy.

use std::any::Any;

use super::{Authoring, AuthoringError, Fields, Json, Object, Path};
use crate::{
    ability::{CastWindow, Effect, ObjectSelector, PaymentCost},
    card::{
        CardDefinition, EmblemDefinition, MeldResultDefinition, PrintedCharacteristics,
        StaticAbility, StaticContinuous, StaticScope, TokenDefinition, ValueChoiceKind,
    },
    dungeon::DungeonDefinition,
    mana::{Mana, ManaClass, ManaRestriction, SpendPredicate},
    permission::{PlayCost, PlayTerms},
    walk::{Visitor, Walk},
    zone::ZoneType,
};

/// A row of a data file: a definition and the authoring notes beside it.
/// Notes carry rulings and CR citations; they never reach the catalog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Authored<T> {
    pub notes: Vec<String>,
    pub definition: T,
}

/// A definition a data file holds one per row.
pub trait Definition: Authoring {
    /// What a well-formed row must satisfy beyond its shape.
    fn validate(&self) -> Result<(), String>;
}

/// Notes sit between a row's identity keys and its characteristics.
impl<T: Definition> Authoring for Authored<T> {
    fn to_json(&self) -> Json {
        let mut out = Object::new();
        self.definition.write_fields(&mut out);
        if !self.notes.is_empty() {
            let name = out.iter().position(|(key, _)| key == "name");
            let at = name.unwrap_or(out.len());
            out.insert(at, ("notes".to_string(), self.notes.to_json()));
        }
        Json::Object(out)
    }

    fn from_json(value: Json, at: &mut Path) -> Result<Self, AuthoringError> {
        let mut fields = Fields::new(value, at)?;
        let notes = fields.take("notes", at)?;
        let definition = T::take_fields(&mut fields, at)?;
        fields.finish(at)?;
        Ok(Self { notes, definition })
    }
}

const _: () = assert!(
    !<PrintedCharacteristics as Authoring>::KEYS.contains("notes"),
    "a characteristic shares its name with the row notes"
);

impl Definition for CardDefinition {
    fn validate(&self) -> Result<(), String> {
        card_key(self.key)?;
        uuid(self.scryfall_id)?;
        named(&self.printed)?;
        if self.printed.modal_back && self.back_face.is_none() {
            return Err("modal_back needs a back_face".into());
        }
        validate_rules(&self.printed)?;
        match &self.back_face {
            Some(back) => named(back).and_then(|()| validate_rules(back)),
            None => Ok(()),
        }
    }
}

impl Definition for TokenDefinition {
    fn validate(&self) -> Result<(), String> {
        prefixed(self.key, "token.")?;
        self.scryfall_id.map_or(Ok(()), uuid)?;
        named(&self.printed)?;
        validate_rules(&self.printed)
    }
}

impl Definition for EmblemDefinition {
    fn validate(&self) -> Result<(), String> {
        prefixed(self.key, "emblem.")?;
        if self.label.is_empty() {
            return Err("an emblem needs a label".into());
        }
        validate_rules(&self.printed)
    }
}

impl Definition for MeldResultDefinition {
    fn validate(&self) -> Result<(), String> {
        if !self.key.is_empty() {
            card_key(self.key)?;
        }
        uuid(self.scryfall_id)?;
        named(&self.printed)?;
        validate_rules(&self.printed)
    }
}

fn slug(text: &str) -> bool {
    !text.is_empty()
        && text
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
}

fn card_key(key: &str) -> Result<(), String> {
    match key.split_once('.') {
        Some((set, card)) if slug(set) && slug(card) => Ok(()),
        _ => Err(format!("key \"{key}\" is not <set>.<card>")),
    }
}

fn prefixed(key: &str, prefix: &str) -> Result<(), String> {
    match key.strip_prefix(prefix) {
        Some(rest) if slug(rest) => Ok(()),
        _ => Err(format!("key \"{key}\" is not {prefix}<name>")),
    }
}

fn uuid(id: &str) -> Result<(), String> {
    let shaped = id.len() == 36
        && id.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_digit() || (b'a'..=b'f').contains(&b),
        });
    shaped
        .then_some(())
        .ok_or_else(|| format!("scryfall_id \"{id}\" is not a UUID"))
}

fn named(face: &PrintedCharacteristics) -> Result<(), String> {
    (!face.name.is_empty())
        .then_some(())
        .ok_or_else(|| "a face needs a name".into())
}

impl Definition for DungeonDefinition {
    fn validate(&self) -> Result<(), String> {
        if self.rooms.len() > 256 {
            return Err("room indices must fit in a byte".into());
        }
        if self
            .rooms
            .iter()
            .filter(|room| room.next.is_empty())
            .count()
            != 1
        {
            return Err("a dungeon needs exactly one bottommost room".into());
        }
        let mut reached = vec![false; self.rooms.len()];
        reached[0] = true;
        for (index, room) in self.rooms.iter().enumerate() {
            if !reached[index] {
                return Err(format!("room {index} is unreachable"));
            }
            if room.name.is_empty() || room.effects.is_empty() {
                return Err(format!("room {index} needs a name and effects"));
            }
            for (arrow, &next) in room.next.iter().enumerate() {
                let to = usize::from(next);
                if to <= index || to >= self.rooms.len() || room.next[..arrow].contains(&next) {
                    return Err(format!("invalid arrow from room {index} to {next}"));
                }
                reached[to] = true;
            }
            if crate::bound_program::SegmentFacts::of(&room.effects).is_none() {
                return Err(format!("room {index} has too many target clauses"));
            }
            validate_rules(room).map_err(|error| format!("room {index}: {error}"))?;
        }
        Ok(())
    }
}

/// Rules shared by printed faces and room abilities.
fn validate_rules(root: &impl Walk) -> Result<(), String> {
    #[derive(Default)]
    struct Rules(Option<&'static str>);

    impl Visitor for Rules {
        fn node(&mut self, node: &dyn Any) {
            let broken = if let Some(face) = node.downcast_ref::<PrintedCharacteristics>() {
                if face.x_min > 0
                    && (face.replicate().is_some()
                        || !(face.mana_cost.as_ref().is_some_and(|cost| cost.x > 0)
                            || face
                                .additional_costs
                                .iter()
                                .any(|cost| cost.payment().is_some_and(|p| p.announces_x()))
                            || face.alternative_costs.iter().any(|cost| cost.mana().x > 0)))
                {
                    self.0 = Some("x_min requires an X cost and cannot accompany replicate");
                    return;
                }
                face.statics
                    .iter()
                    .flat_map(StaticAbility::keyword_triggers)
                    .any(|trigger| face.abilities.contains(&trigger))
                    .then_some("a keyword static adds its own triggers; remove them from abilities")
            } else if let Some(effect) = node.downcast_ref::<StaticContinuous>() {
                if effect
                    .in_zone
                    .is_some_and(|zone| zone != ZoneType::Graveyard)
                {
                    Some("a static ability that works outside the battlefield names the graveyard")
                } else {
                    (effect.characteristic_defining
                        && (effect.scope != StaticScope::This || effect.condition.is_some()))
                    .then_some(
                        "a characteristic-defining ability applies to This, without a condition",
                    )
                }
            } else if let Some(Effect::ChooseValue {
                secret: true,
                kind,
                effects,
                ..
            }) = node.downcast_ref::<Effect>()
            {
                // Sampling needs a stable domain. Only RememberChoice may consume a private answer.
                (kind.creature_types().is_empty()
                    || !matches!(effects.as_slice(), [Effect::RememberChoice { .. }]))
                .then_some(
                    "secret ChooseValue requires a creature type and a single RememberChoice",
                )
            } else if let Some(ValueChoiceKind::CreatureTypes(names)) =
                node.downcast_ref::<ValueChoiceKind>()
            {
                (names.is_empty()
                    || names.iter().enumerate().any(|(i, name)| {
                        !crate::symbol::SubtypeId::from(*name).is_creature_type()
                            || names[..i].contains(name)
                    }))
                .then_some("CreatureTypes requires a nonempty list of distinct creature types")
            } else if let Some(terms) = node.downcast_ref::<PlayTerms>() {
                if terms.group_limit == Some(0) {
                    Some("group_limit must allow at least one play")
                } else if terms.one_of && terms.group_limit.is_some() {
                    Some("one_of and group_limit both set the group's plays; use one")
                } else {
                    match terms.cost {
                        PlayCost::PayCountersManaValue(_) => {
                            Some("counter pricing requires a CastWindow")
                        }
                        PlayCost::Discard => Some("discard pricing requires a CastWindow"),
                        _ => None,
                    }
                }
            } else if let Some(PaymentCost::RemoveCountersX { from, .. }) =
                node.downcast_ref::<PaymentCost>()
            {
                (!from.is_this() && !from.is_you())
                    .then_some("variable counter costs require This or You")
            } else if let Some(PaymentCost::RemoveCounters {
                from: from @ ObjectSelector::Players(_),
                kind,
                ..
            }) = node.downcast_ref::<PaymentCost>()
            {
                (!from.is_you() || kind.is_none())
                    .then_some("player counter costs require You and a counter kind")
            } else if let Some(window) = node.downcast_ref::<CastWindow>() {
                (!window.cost.supported_in_cast_window()).then_some("unsupported CastWindow cost")
            } else if let Some(StaticAbility::PlayerHas { modification, .. }) =
                node.downcast_ref::<StaticAbility>()
            {
                // The additional allowance counts casts so far; a static has no resolution to count at.
                matches!(
                    modification.as_ref(),
                    crate::effect::Modification::CantCastMoreThanAdditional { .. }
                )
                .then_some("CantCastMoreThanAdditional belongs in ApplyContinuous, not a static")
            } else if let Some(predicate) = node.downcast_ref::<crate::predicate::CardPredicate>() {
                (predicate.wire().could_produce == Some(crate::mana::Color::Generic))
                    .then_some("could_produce requires a mana type (CR 106.1b)")
            } else if let Some(mana) = node.downcast_ref::<Mana>() {
                mana.classes
                    .as_ref()
                    .is_some_and(|classes| {
                        classes.is_empty()
                            || classes.iter().any(|(_, amounts)| *amounts == [0; 6])
                            || classes.windows(2).any(|pair| pair[0].0 >= pair[1].0)
                    })
                    .then_some("mana classes are sorted, distinct and nonempty")
            } else if let Some(restriction) = node
                .downcast_ref::<ManaClass>()
                .and_then(|class| class.restriction.as_ref())
                .or_else(|| match node.downcast_ref::<Effect>() {
                    Some(Effect::AddManaCombination { restriction, .. }) => restriction.as_ref(),
                    _ => None,
                })
            {
                restriction
                    .reads_chosen_subtype()
                    .then_some("ChosenSubtype spending requires AddOneColorManaValue")
            } else if let Some(purpose) = node.downcast_ref::<SpendPredicate>() {
                spending_error(purpose)
            } else if let Some(ManaRestriction::Only(purposes)) =
                node.downcast_ref::<ManaRestriction>()
            {
                purposes
                    .is_empty()
                    .then_some("a restriction names a purpose")
            } else {
                None
            };
            self.0 = self.0.or(broken);
        }
    }

    let mut rules = Rules::default();
    root.walk(&mut rules);
    rules.0.map_or(Ok(()), |message| Err(message.into()))
}

fn spending_error(purpose: &SpendPredicate) -> Option<&'static str> {
    let chosen = purpose.chosen_subtype_predicate();
    if chosen.is_some_and(|predicate| predicate.fast().subtype.is_some()) {
        return Some("ChosenSubtype spending cannot specify subtype");
    }
    let SpendPredicate::Activated { source, .. } = purpose else {
        return None;
    };
    let fixed = chosen.map(|predicate| predicate.with(|fields| fields.source_relation = None));
    let source = fixed.as_ref().unwrap_or(source);
    (!source.only_types_subtypes_and_colors())
        .then_some("activation spending reads only card types, subtypes and colors")
}
