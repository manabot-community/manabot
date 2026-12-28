//! Academy reads effective battlefield abilities from the same layered objects
//! as combat. Public permanent ids join these details to either viewer's rows.
use crate::state::ability::Program;
use std::{collections::BTreeMap, sync::LazyLock};

use crate::{
    agent::ability_description::{activated_ability_description, ward_description},
    cards::tokens::public_activation,
    experience::{
        AbilityGrantView, KeywordAbilityView, PermanentDetails, PermanentRestriction,
        RestrictionView,
    },
    flow::statics::Characteristics,
    state::{
        ability::{
            AbilityOrigin, Effect, EffectValue, Per, TriggerCondition, TriggerSubject,
            TriggeredAbility,
        },
        card::{ActivatedAbilityDefinition, EffectiveActivation, Keywords, Restriction},
        game_object::PlayerId,
        mana::Color,
    },
    Game,
};

/// A keyword trigger's public name. Intervening "if" and other trigger shapes
/// are distinct rules.
fn keyword_label(ability: &TriggeredAbility) -> Option<String> {
    static PROWESS: LazyLock<TriggeredAbility> = LazyLock::new(TriggeredAbility::prowess);
    if ability == &*PROWESS {
        return Some("Prowess".into());
    }
    let TriggeredAbility {
        condition,
        intervening_if: None,
        program: Program::Effects(effects),
    } = ability
    else {
        return None;
    };
    match effects.as_slice() {
        [Effect::AddMana {
            mana,
            amount,
            until_end_of_combat: true,
        }] if condition == &TriggerCondition::attacks(TriggerSubject::This, Per::Object) => {
            let red = mana.mana[Color::Red as usize];
            if red == 0 || mana.classes.is_some() || mana.total() != u16::from(red) {
                return None;
            }
            match amount {
                EffectValue::Fixed(1) => Some(format!("Firebending {red}")),
                EffectValue::Fixed(_) => None,
                _ => Some("Firebending X".into()),
            }
        }
        [Effect::CounterUnlessPays {
            what: crate::state::ability::ObjectSelector::Triggering,
            x: None,
            cost,
            exile_if: None,
            if_paid: _,
        }] if matches!(
            condition,
            TriggerCondition::BecomesTargeted {
                subject: TriggerSubject::This,
                by: crate::state::ability::Actor::Opponent,
                spell: None,
                players: None,
                abilities_only: false,
                spells: false,
                first_this_turn: false,
            }
        ) =>
        {
            Some(ward_description(cost))
        }
        _ => None,
    }
}

/// Show every survivor after ability loss, otherwise only mana grants
/// that supplement the printed face.
fn visible_activations(view: &Characteristics) -> impl Iterator<Item = &EffectiveActivation> {
    view.activated_abilities.iter().filter(move |a| {
        view.abilities_lost || (a.acquired.is_some() || a.copy_granted) && a.is_mana_ability()
    })
}

pub(crate) fn projected_activations(
    view: &Characteristics,
) -> impl Iterator<Item = ActivatedAbilityDefinition> + '_ {
    visible_activations(view).map(|a| public_activation(&a.ability))
}

impl Game {
    fn origin_name(&self, origin: AbilityOrigin) -> Option<String> {
        match origin {
            AbilityOrigin::Permanent(id) => Some(self.characteristics(id).name.to_string()),
            AbilityOrigin::Object(id) => {
                let name = &self.state[id].name;
                Some(if name.is_empty() {
                    self.unnamed_label(id).to_owned()
                } else {
                    name.to_string()
                })
            }
            _ => None,
        }
    }

    pub(crate) fn color_source_names(
        &self,
        own_name: Option<&str>,
        origins: impl IntoIterator<Item = AbilityOrigin>,
    ) -> Vec<String> {
        let mut names = Vec::new();
        for name in origins.into_iter().filter_map(|origin| match origin {
            AbilityOrigin::Own => own_name.map(str::to_owned),
            _ => self.origin_name(origin),
        }) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
        names
    }

    pub fn permanent_details(&self, viewer: PlayerId) -> BTreeMap<u32, PermanentDetails> {
        let sides = [viewer, PlayerId(1 - viewer.0)];
        let ids = sides
            .into_iter()
            .flat_map(|side| self.iter_battlefield_including_phased_out(side));
        let grant = |origin| match origin {
            AbilityOrigin::Permanent(_) | AbilityOrigin::Object(_) => AbilityGrantView {
                source: self.origin_name(origin),
                ..Default::default()
            },
            AbilityOrigin::Effect(timestamp) => AbilityGrantView {
                effect_timestamp: Some(timestamp.0),
                ..Default::default()
            },
            AbilityOrigin::Counter => AbilityGrantView {
                counter: true,
                ..Default::default()
            },
            AbilityOrigin::Own => AbilityGrantView::default(),
        };
        let ability_view = |label, origin| {
            let provenance = grant(origin);
            KeywordAbilityView {
                label,
                granted: origin != AbilityOrigin::Own,
                effect_timestamp: provenance.effect_timestamp,
                source: provenance.source,
            }
        };
        self.characteristics_many(ids)
            .map(|(id, view)| {
                let permanent = self.state.permanents[id].as_ref().unwrap();
                let controller = permanent.controller;
                let keyword_abilities = view
                    .triggered_abilities
                    .iter()
                    .filter_map(|trigger| {
                        let label = keyword_label(&trigger.ability)?;
                        Some(ability_view(label, trigger.origin))
                    })
                    .collect();
                let activations = visible_activations(&view)
                    .map(|ability| {
                        let origin = match ability.acquired {
                            None => AbilityOrigin::Own,
                            Some(acquired) => match acquired.key.grantor() {
                                Some(grantor) if grantor == id => AbilityOrigin::Own,
                                // A grantor that has left names no permanent.
                                Some(grantor) if self.state.permanents[grantor].is_some() => {
                                    AbilityOrigin::Permanent(grantor)
                                }
                                _ => AbilityOrigin::Effect(acquired.key.timestamp),
                            },
                        };
                        let mut detail = ability_view(
                            activated_ability_description(&public_activation(&ability.ability)),
                            origin,
                        );
                        detail.granted |= ability.copy_granted;
                        detail
                    })
                    .collect();
                let (remaining_activated_abilities, granted_mana_abilities) = if view.abilities_lost
                {
                    (activations, Vec::new())
                } else {
                    (Vec::new(), activations)
                };
                let mut restrictions: Vec<_> = [
                    (
                        PermanentRestriction::CantBeBlocked,
                        Restriction::CantBeBlocked,
                    ),
                    (PermanentRestriction::CantBlock, Restriction::CantBlock),
                    (
                        PermanentRestriction::CantAttackOrBlock,
                        Restriction::CantAttackOrBlock,
                    ),
                    (PermanentRestriction::DoesntUntap, Restriction::DoesntUntap),
                    (
                        PermanentRestriction::CantBecomeUntapped,
                        Restriction::CantBecomeUntapped,
                    ),
                    (
                        PermanentRestriction::MustAttack,
                        Restriction::AttacksEachCombat,
                    ),
                    (PermanentRestriction::CantAttack, Restriction::CantAttack),
                    (
                        PermanentRestriction::CantHaveCountersPutOnIt,
                        Restriction::CantHaveCountersPutOnIt,
                    ),
                    (
                        PermanentRestriction::CantBeSacrificed,
                        Restriction::CantBeSacrificed,
                    ),
                    (
                        PermanentRestriction::CantAttackAlone,
                        Restriction::CantAttackAlone,
                    ),
                    (
                        PermanentRestriction::CantBeBeamedUp,
                        Restriction::CantBeBeamedUp,
                    ),
                    (
                        PermanentRestriction::CantBlockAlone,
                        Restriction::CantBlockAlone,
                    ),
                    (
                        PermanentRestriction::CantBecomeSuspected,
                        Restriction::CantBecomeSuspected,
                    ),
                ]
                .into_iter()
                .chain(self.state[permanent.object].is_face_down().then_some((
                    PermanentRestriction::CantTurnFaceUp,
                    Restriction::CantTurnFaceUp,
                )))
                .flat_map(|(kind, rule)| {
                    self.displayed_restriction_sources(id, rule)
                        .into_iter()
                        .map(move |source| RestrictionView {
                            kind,
                            source: (source != id)
                                .then(|| self.characteristics(source).name.to_string()),
                            amount: None,
                        })
                })
                .collect();
                if self.required_defender(id).is_some()
                    && !restrictions
                        .iter()
                        .any(|rule| rule.kind == PermanentRestriction::MustAttack)
                {
                    restrictions.push(RestrictionView {
                        kind: PermanentRestriction::MustAttack,
                        source: None,
                        amount: None,
                    });
                }
                for (source, count) in self.min_blocker_sources(id) {
                    let rule = RestrictionView {
                        kind: PermanentRestriction::MinBlockers,
                        source: (source != id)
                            .then(|| self.characteristics(source).name.to_string()),
                        amount: Some(u32::from(count)),
                    };
                    if !restrictions.contains(&rule) {
                        restrictions.push(rule);
                    }
                }
                (
                    permanent.id.0,
                    PermanentDetails {
                        attacks_despite_defender: self
                            .attacks_despite_defender(id, &view, controller),
                        keyword_abilities,
                        remaining_activated_abilities,
                        granted_mana_abilities,
                        keyword_grants: (view.keywords != Keywords::default()).then(|| {
                            view.keyword_grants
                                .iter()
                                .map(|(keyword, source)| {
                                    (keyword.name().to_owned(), grant(*source))
                                })
                                .collect()
                        }),
                        restrictions,
                    },
                )
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cards::content_pack::default_content_pack;
    use crate::state::{
        ability::PaymentCost,
        card::{SacrificeCost, StaticAbility, StaticContinuous, StaticScope},
        effect::Modification,
        predicate::CardPredicate,
    };

    #[test]
    fn ward_badge_names_what_is_sacrificed() {
        let ward = TriggeredAbility::ward(PaymentCost::Sacrifice(SacrificeCost {
            count: 1,
            predicate: CardPredicate::land(),
            another: false,
            attached_to_source: false,
            distinct_names: false,
        }));
        assert_eq!(
            keyword_label(&ward).as_deref(),
            Some("Ward—Sacrifice a land")
        );
    }

    #[test]
    fn permanent_details_recognize_keyword_declarations_on_every_face_and_token() {
        for face in default_content_pack().definitions() {
            // A gated keyword ("firebending 2 as long as ...") is a static
            // grant to this object.
            let gated = face.statics.iter().filter_map(|printed| match printed {
                StaticAbility::Continuous(StaticContinuous {
                    scope: StaticScope::This,
                    modifications,
                    ..
                }) => Some(modifications),
                _ => None,
            });
            let granted = gated
                .flatten()
                .filter_map(|modification| match modification {
                    Modification::GrantTriggered(ability) => Some(ability.as_ref()),
                    _ => None,
                });
            let labels: Vec<_> = face
                .abilities
                .iter()
                .chain(granted)
                .filter_map(keyword_label)
                .collect();
            // Keyword lines can be comma-separated and followed by reminder
            // text. A spell naming a token or granting an ability isn't a declaration.
            let text = face.text_box.to_lowercase();
            let declarations: Vec<_> = text
                .lines()
                .flat_map(|line| line.split(" (").next().unwrap().split(", "))
                .map(|clause| clause.strip_prefix("this creature has ").unwrap_or(clause))
                .collect();
            for keyword in ["prowess", "firebending", "ward"] {
                let printed = declarations.iter().any(|clause| match keyword {
                    "prowess" => *clause == keyword,
                    "firebending" => clause
                        .strip_prefix("firebending ")
                        .and_then(|rest| rest.split_whitespace().next())
                        .is_some_and(|amount| amount == "x" || amount.parse::<u8>().is_ok()),
                    _ => clause.starts_with("ward {") || clause.starts_with("ward—"),
                });
                assert_eq!(
                    labels
                        .iter()
                        .any(|label| label.to_lowercase().starts_with(keyword)),
                    printed,
                    "{}: {keyword} in {}",
                    face.key,
                    face.text_box
                );
            }
        }
    }
}
