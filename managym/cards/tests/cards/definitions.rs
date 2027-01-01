//! Audit the bindings and target slots authored card programs can read.

use std::borrow::Cow;

use managym::agent::continuation::delayed_event_code;
use managym::flow::modification_has_layer;
use managym::flow::trigger::DelayedTriggerEvent;
use managym::state::cost_modification::{CostModification, CostSubject};
use managym::state::subtype::is_basic_land_type;
use managym::state::{
    ability::{
        effect_target_requirements, Actor, Aggregate, Condition, ContextMask, DelayedEvent, Effect,
        EffectValue, EntersUnder, EntryCounters, ExileStop, Modes, ObjectClause, ObjectProperty,
        ObjectSelector, PaymentCost, PlayerSelector, Program, TargetRelation, TargetRequirement,
        TriggerCondition, TriggeredAbility, TurnStep, ValueNeeds,
    },
    card::{
        ActivatedAbilityDefinition, CardType, DamageTransform, EntryCopyScope,
        MeldResultDefinition, PrintedCharacteristics, ReplacementEffect, Restriction,
        StaticAbility, StaticContinuous, StaticRestriction, StaticScope, StaticTypeGrant,
    },
    effect::{CopyException, Modification},
    mana::ManaCost,
    permanent::CounterKind,
    predicate::CardPredicate,
    subtype::subtype_category,
    walk::{Visitor, Walk},
    zone::{ZoneSet, ZoneType},
};
use managym_cards::{catalog, emblem_catalog, managym_card_sets, token_catalog};
use serde_json::Value;
use std::any::Any;
use std::collections::{BTreeMap, HashMap};
use std::sync::LazyLock;

#[test]
fn cast_window_accepts_only_costs_available_during_resolution() {
    use managym::state::{
        ability::{CastFrom, CastWindow},
        authoring::Definition,
        permission::PlayCost,
    };

    let validate = |cost| {
        let mut card = catalog_definition("Divination").unwrap().clone();
        let window = CastWindow {
            cost,
            ..CastWindow::new(CastFrom::Hand)
        };
        card.printed.spell_effects = Program::Effects(vec![Effect::MayCast(Box::new(window))]);
        card.validate()
    };
    for cost in [
        PlayCost::PayCountersManaValue(CounterKind::Energy),
        PlayCost::Discard,
        PlayCost::Normal,
        PlayCost::OwnManaCost,
        PlayCost::WithoutPayingManaCost,
        PlayCost::Mana(ManaCost::default()),
        PlayCost::Miracle(ManaCost::default()),
    ] {
        assert_eq!(validate(cost.clone()), Ok(()), "{cost:?}");
    }
    for cost in [
        PlayCost::Sneak(None),
        PlayCost::BeamMeUp(ManaCost::default()),
        PlayCost::GrantedBeamMeUp,
        PlayCost::WaterbendManaValue,
        PlayCost::Foretell,
        PlayCost::PayLifeManaValue,
    ] {
        assert_eq!(
            validate(cost.clone()).unwrap_err(),
            "unsupported CastWindow cost",
            "{cost:?}"
        );
    }
}

#[test]
fn counter_prices_require_a_window_and_player_costs_name_your_counters() {
    use managym::state::{
        authoring::Definition,
        permission::{PlayCost, PlayScope, PlayTerms, StaticPlay},
    };
    let mut card = catalog_definition("Divination").unwrap().clone();
    let play = StaticPlay::new(
        PlayScope::ThisCard(ZoneType::Graveyard),
        PlayTerms::flashback(PlayCost::PayCountersManaValue(CounterKind::Energy)),
    );
    card.printed.statics = vec![StaticAbility::PlayPermission(play.into())];
    assert_eq!(
        card.validate().unwrap_err(),
        "counter pricing requires a CastWindow"
    );
    for from in [
        ObjectSelector::Target(None),
        ObjectSelector::Players(PlayerSelector::EachOpponent),
    ] {
        card.printed.statics = vec![StaticAbility::Ward(PaymentCost::RemoveCountersX {
            from,
            kind: CounterKind::Energy,
        })];
        assert_eq!(
            card.validate().unwrap_err(),
            "variable counter costs require This or You"
        );
    }
    for (payer, kind) in [
        (PlayerSelector::EachOpponent, Some(CounterKind::Energy)),
        (PlayerSelector::You, None),
    ] {
        card.printed.statics = vec![StaticAbility::Ward(PaymentCost::RemoveCounters {
            from: ObjectSelector::Players(payer),
            kind,
            count: 1,
        })];
        assert_eq!(
            card.validate().unwrap_err(),
            "player counter costs require You and a counter kind"
        );
    }
}

/// The JSON walk reaches inset spells, nested grants and effect programs. Slots
/// identify typed nodes so identical spellings such as Moved are unambiguous.
fn misplaced_value_reads(definition: &PrintedCharacteristics) -> Vec<String> {
    let value = serde_json::to_value(definition).expect("definitions serialize");
    let mut found = Vec::new();
    walk_values(&value, "", "", ValueNeeds::default(), &mut found);
    found
}

fn binds_announced_x(mut condition: &Value) -> bool {
    while let Some(inner) = condition
        .get("While")
        .or_else(|| condition.get("OnceEachTurn"))
    {
        condition = &inner["condition"];
    }
    condition == "YouCastThis"
        || condition.get("BecomesMonstrous").is_some()
        || condition
            .pointer("/EntersTheBattlefield/subject")
            .is_some_and(|subject| subject == "This")
}

fn walk_values(
    value: &Value,
    path: &str,
    parent: &str,
    bindings: ValueNeeds,
    found: &mut Vec<String>,
) {
    use ValueNeeds as Needs;
    let value_needs = |field: &Value| {
        serde_json::from_value::<EffectValue>(field.clone())
            .ok()
            .map(|value| value.needs())
    };
    match value {
        Value::Array(items) => {
            for (index, item) in items.iter().enumerate() {
                walk_values(item, &format!("{path}/{index}"), parent, bindings, found);
            }
        }
        Value::Object(fields) => {
            // These tagged shapes identify a composed value even in an unknown slot.
            if fields.len() == 1
                && fields.keys().any(|key| {
                    matches!(
                        key.as_str(),
                        "Arithmetic"
                            | "Devotion"
                            | "Objects"
                            | "Player"
                            | "TurnHistory"
                            | "Property"
                            | "SpellsCastBeforeTriggering"
                    )
                })
                && serde_json::from_value::<EffectValue>(value.clone()).is_ok()
            {
                found.push(format!("unclassified value slot: {path}"));
                return;
            }
            for (key, field) in fields {
                let child = format!("{path}/{key}");
                let bindings = match (parent, key.as_str()) {
                    // Each recipient reads its own amount (CR 701.10b).
                    ("ApplyContinuous", "modification") => Needs::RESOLUTION.union(Needs::AFFECTED),
                    // Ward's price is read by the ward trigger as it resolves.
                    (_, "Ward") => Needs::RESOLUTION,
                    // A prevention's reflexive trigger reads "that much".
                    ("PreventNext", "then") => Needs::RESOLUTION.union(Needs::TRIGGERING),
                    (_, "effects" | "spell_effects") | ("PreventAndRemoveCounters", "then") => {
                        Needs::RESOLUTION
                    }
                    // `check_activation_terms(player, source, ability)` reads the source.
                    (_, "restrictions") => Needs::SOURCE,
                    (_, "statics" | "replacement_effects" | "triggered_mana_abilities") => {
                        Needs::default()
                    }
                    ("OpeningHandReveal", "program") => Needs::RESOLUTION,
                    // A delayed trigger checks its condition with the frame
                    // that created it (`Frame::for_delayed_check`).
                    ("CreateDelayedTrigger", "intervening_if") => Needs::RESOLUTION,
                    ("Triggered", "intervening_if") if binds_announced_x(&fields["condition"]) => {
                        Needs::SOURCE
                            .union(Needs::TRIGGERING)
                            .union(Needs::ANNOUNCED_X)
                    }
                    // A batched entry trigger checks its condition over "those
                    // creatures" (CR 603.4, `Frame::for_remembered`).
                    ("Triggered", "intervening_if")
                        if fields["condition"]
                            .pointer("/EntersTheBattlefield/per")
                            .is_some_and(|per| per == "Batch") =>
                    {
                        Needs::SOURCE
                            .union(Needs::TRIGGERING)
                            .union(Needs::REMEMBERED)
                    }
                    // A cast trigger's check builds a frame around the
                    // triggering spell (CR 601.2i, `check_intervening_if`).
                    ("Triggered", "intervening_if")
                        if fields["condition"].get("Casts").is_some() =>
                    {
                        Needs::SOURCE.union(Needs::TRIGGERING).union(Needs::FRAME)
                    }
                    (_, "intervening_if" | "State") => Needs::SOURCE.union(Needs::TRIGGERING),
                    (_, "CastOnlyIf") => Needs::SOURCE,
                    (_, "FlashIf") | ("AlternativeMana", "condition") => Needs::default(),
                    // "Choose up to X": a trigger placed with its X reads the frame.
                    ("Modes", "up_to") => Needs::RESOLUTION,
                    // An exact-object grant, or a static permission, keeps its
                    // source to ask about it; other play permissions ask the
                    // player alone.
                    ("GrantPlay" | "PlayPermission", "terms") => Needs::SOURCE,
                    (_, "terms") => Needs::default(),
                    ("Restriction", "unless")
                    | (
                        "PlayerHas"
                        | "CastSpellsAsThoughFlash"
                        | "TriggersAdditionalTime"
                        | "UntapLimit"
                        | "AttackTax"
                        | "BlockTax",
                        "condition",
                    ) => Needs::SOURCE,
                    (
                        _,
                        "active_if" | "holds" | "player_condition" | "CostModification"
                        | "cost_modifications" | "TypeGrant" | "SetsLandType",
                    ) => Needs::SOURCE,
                    ("CostModification", "change")
                        if fields.get("subject").is_some_and(|subject| {
                            subject == "This" || subject.get("Spells").is_some()
                        }) =>
                    {
                        Needs::SPELL_PRICING
                    }
                    (_, "EntersWithCounters" | "EntersTappedUnless" | "AsEntersMove") => {
                        Needs::RESOLUTION
                    }
                    // `bind_modification` locks frame-bound damage values when
                    // the effect resolves (CR 608.2h).
                    (_, "ModifyDamage") if path.contains("/ApplyContinuous/") => bindings,
                    (_, "ModifyDamage" | "TurnedFaceUpWithCounters")
                    | ("CreatureRule", "condition") => Needs::SOURCE,
                    // A static hand size is read while its source functions (CR 604.2).
                    (_, "SetTo") => Needs::SOURCE,
                    (_, "Continuous" | "KeywordGrant") => {
                        if field
                            .get("scope")
                            .is_some_and(|scope| scope.get("SpellsYouControl").is_some())
                        {
                            Needs::default()
                        } else {
                            Needs::SOURCE
                        }
                    }
                    ("Continuous", "modifications") => {
                        if fields.get("characteristic_defining") == Some(&Value::Bool(true)) {
                            // A CDA is its own source in every zone (CR 604.3).
                            Needs::SOURCE.union(Needs::AFFECTED)
                        } else {
                            bindings.union(Needs::AFFECTED)
                        }
                    }
                    // Each recipient of an `Each` selection reads its own counter
                    // count (CR 608.2c).
                    ("PutCounters", "amount")
                        if fields.get("on").is_some_and(|on| on.get("Each").is_some()) =>
                    {
                        bindings.union(Needs::AFFECTED)
                    }
                    // Each recipient player reads its own amount (CR 608.2c).
                    ("DealDamage", "amount")
                        if fields.get("by").is_some_and(|by| !by.is_null())
                            || fields
                                .get("what")
                                .is_some_and(|what| what.get("Players").is_some()) =>
                    {
                        bindings.union(Needs::AFFECTED)
                    }
                    _ => bindings,
                };
                let (needs, suffix) = match key.as_str() {
                    "condition"
                    | "intervening_if"
                    | "active_if"
                    | "holds"
                    | "player_condition"
                    | "State"
                    | "unless"
                    | "Condition"
                    | "FlashIf"
                    | "CastOnlyIf"
                    | "AttacksDespiteDefender" => (
                        serde_json::from_value::<Condition>(field.clone())
                            .ok()
                            .map(|condition| condition.needs()),
                        "",
                    ),
                    "Generic" if parent == "amount" || parent == "Increase" => {
                        (value_needs(field), "")
                    }
                    "GenericMana" => {
                        let amount = serde_json::from_value::<EffectValue>(field.clone()).unwrap();
                        // Only these slots call bind_resolution_cost, including nested costs.
                        let mut slot = path.rsplit('/').skip_while(|part| {
                            matches!(*part, "All" | "AnyOf") || part.parse::<usize>().is_ok()
                        });
                        let resolves = matches!(
                            (slot.next(), slot.next()),
                            (Some("Ward"), _)
                                | (Some("cost"), Some("OptionalPayment" | "CounterUnlessPays"))
                        );
                        if !resolves
                            || matches!(amount, EffectValue::Fixed(_))
                            || !amount.needs().fits(bindings)
                        {
                            found.push(child);
                        }
                        continue;
                    }
                    "LifeValue"
                        if path.rsplit_once("/additional_costs/").is_some_and(
                            |(_, cost_path)| {
                                cost_path.split('/').all(|part| {
                                    matches!(part, "Pay" | "Kicker" | "All" | "AnyOf")
                                        || part.parse::<usize>().is_ok()
                                })
                            },
                        ) || path.contains("/activated_abilities/")
                            && path.rsplit_once("/costs/").is_some() =>
                    {
                        // Announcement and payment read only the announced X,
                        // not arbitrary expressions that happen to depend on it.
                        if field != "X" {
                            found.push(child);
                        }
                        continue;
                    }
                    // CR 601.2c, f: the evidence total reads the announced targets.
                    "CollectEvidenceValue"
                        if path.contains("/additional_costs/")
                            && field["Property"]["of"] == "AllTargets" =>
                    {
                        continue;
                    }
                    "value" if parent == "Discover" => (value_needs(field), ""),
                    "amount" | "count" | "power" | "toughness" | "generic" | "division"
                    | "look" | "min" | "max" | "max_mana_value" | "exact_mana_value" | "x"
                    | "up_to" | "LifeValue" | "LibraryTop" | "Below" | "TotalAtMost" | "Add"
                    | "AtLeast" | "SetTo" => (value_needs(field), ""),
                    // Announcement binds the controller and X, never the source
                    // (`can_add_clause_target`); `max_value` also reads a
                    // trigger's "that much".
                    "total_mana_value_at_most" | "max_value" => {
                        let that_much = key == "max_value" && field == "TriggeringAmount";
                        let available = if that_much {
                            bindings
                        } else {
                            ValueNeeds::FRAME.union(Needs::ANNOUNCED_X)
                        };
                        if value_needs(field).is_some_and(|needs| !needs.fits(available)) {
                            found.push(child);
                        }
                        continue;
                    }
                    "base_pt" if parent == "CreateToken" => {
                        if let Some(values) = field.as_array() {
                            for (index, value) in values.iter().enumerate() {
                                if value_needs(value).is_some_and(|needs| !needs.fits(bindings)) {
                                    found.push(format!("{child}/{index}"));
                                }
                            }
                        }
                        continue;
                    }
                    "with_counters" if parent == "Move" => {
                        // EntryCounters serializes a computed count as (kind, count).
                        for (index, entry) in field.as_array().into_iter().flatten().enumerate() {
                            if let Some(needs) = entry.get(1).and_then(value_needs) {
                                if !needs.fits(bindings) {
                                    found.push(format!("{child}/{index}/1"));
                                }
                            }
                        }
                        continue;
                    }
                    _ => (None, ""),
                };
                if let Some(needs) = needs {
                    if !needs.fits(bindings) {
                        found.push(format!("{child}{suffix}"));
                    }
                } else {
                    walk_values(field, &child, key, bindings, found);
                }
            }
        }
        _ => {}
    }
}

/// Authored slots evaluated without the ability's source. Keep these aligned
/// with the pending choices, derived effects and sampling constraints.
fn sourceless_predicate_slot(path: &[String], key: &str, parent: &Value, cda: bool) -> bool {
    let kind = path.last().map_or("", String::as_str);
    match (kind, key) {
        // Stored permissions and mana or activation costs can outlive the source.
        (_, "triggered_mana_abilities" | "tap_cost" | "sacrifice") => true,
        // A static asks from its own source; only a stored permission outlives it.
        (_, "LoyaltyAtInstantSpeed") => !path.iter().any(|part| part == "statics"),
        // Pending choices read their own predicate when listing or submitting offers.
        ("MayCast" | "RevealHandDiscardChosen", "predicate") => true,
        ("AdditionalCombatPhase", "attackers") => true,
        // These conditions are evaluated for the controller alone.
        ("AlternativeMana" | "terms", "condition") | (_, "FlashIf") => true,
        ("KeywordGrant", "condition") => parent
            .get("scope")
            .is_some_and(|scope| scope.get("SpellsYouControl").is_some()),
        ("SpellGainsKeyword" | "CopySpell", "spell") => true,
        // Only zone selectors store their predicate for selection sampling.
        ("SelectCards", "predicate") => parent.get("from").is_some_and(|from| {
            ["Zone", "ZoneOf", "LibraryTop", "LibraryTopOf"]
                .into_iter()
                .any(|domain| from.get(domain).is_some())
        }),
        // Retained printings evaluate characteristic-defining power without an appearance.
        (_, "SetBasePt") => cda,
        // Payment can resume a mana activation after the source has left.
        ("AddManaPerColor", "predicate") => path.iter().any(|part| {
            matches!(
                part.as_str(),
                "activated_abilities" | "AttachedHas" | "GrantActivated"
            )
        }),
        _ => false,
    }
}

fn misplaced_source_relations(definition: &PrintedCharacteristics) -> Vec<String> {
    fn visit(
        value: &Value,
        path: &mut Vec<String>,
        sourceless: bool,
        cda: bool,
        found: &mut Vec<String>,
    ) {
        match value {
            Value::Array(items) => {
                for (index, child) in items.iter().enumerate() {
                    path.push(index.to_string());
                    visit(child, path, sourceless, cda, found);
                    path.pop();
                }
            }
            Value::Object(fields) => {
                for (key, child) in fields {
                    let sourceless = sourceless || sourceless_predicate_slot(path, key, value, cda);
                    path.push(key.clone());
                    let cda = if key == "Continuous" {
                        child
                            .get("characteristic_defining")
                            .and_then(Value::as_bool)
                            == Some(true)
                    } else {
                        cda
                    };
                    // A zone selection captures its land-type relation as it
                    // is made, so sampling never reads the source.
                    let captured = key == "source_relation"
                        && path.ends_with(&[
                            "SelectCards".into(),
                            "predicate".into(),
                            "source_relation".into(),
                        ])
                        && matches!(
                            child.as_str(),
                            Some("SharesNoLandTypeWithYourLands" | "ChosenSubtype")
                        );
                    let captured = captured
                        || (key == "source_relation"
                            && path.iter().any(|part| part == "SelectCards")
                            && child.as_str() == Some("NamesakeOfRoomYouControl"));
                    if sourceless && key == "source_relation" && !captured {
                        found.push(format!("/{}", path.join("/")));
                    } else {
                        visit(child, path, sourceless, cda, found);
                    }
                    path.pop();
                }
            }
            _ => {}
        }
    }
    let value = serde_json::to_value(definition).expect("definitions serialize");
    let mut found = Vec::new();
    visit(&value, &mut Vec::new(), false, false, &mut found);
    found
}

#[test]
fn authored_predicates_only_read_source_where_available() {
    let check = |definition: &PrintedCharacteristics| {
        let misplaced = misplaced_source_relations(definition);
        assert!(misplaced.is_empty(), "{}: {misplaced:?}", definition.name);
    };
    authored_definitions().for_each(check);
    for meld in (managym_card_sets().meld_results)() {
        check(&meld.printed);
    }
}

#[test]
fn rejects_nested_source_relation_in_sourceless_choice() {
    let mut definition = PrintedCharacteristics {
        spell_effects: vec![Effect::RevealHandDiscardChosen {
            player: managym::state::ability::PlayerSelector::target(
                managym::state::ability::TargetSpec::opponent(),
            ),
            predicate: Box::new(CardPredicate::excluding(CardPredicate::namesake())),
            optional: false,
        }]
        .into(),
        ..Default::default()
    };
    assert_eq!(
        misplaced_source_relations(&definition),
        ["/spell_effects/0/RevealHandDiscardChosen/predicate/none_of/0/source_relation"]
    );
    definition.spell_effects = Program::default();
    definition
        .statics
        .push(StaticAbility::SpellsCantBeCountered(
            managym::state::card::UncounterableSpells {
                who: Actor::You,
                predicate: CardPredicate::namesake(),
                by_spells: None,
            },
        ));
    assert!(misplaced_source_relations(&definition).is_empty());
}

#[test]
fn rejects_source_relation_in_stored_loyalty_permission() {
    let definition = PrintedCharacteristics {
        spell_effects: vec![Effect::until_end_of_turn(
            ObjectSelector::you(),
            Modification::LoyaltyAtInstantSpeed(Box::new(CardPredicate::namesake())),
        )]
        .into(),
        ..Default::default()
    };
    assert_eq!(
        misplaced_source_relations(&definition),
        ["/spell_effects/0/ApplyContinuous/modification/LoyaltyAtInstantSpeed/source_relation"]
    );
}

#[test]
fn cost_reduction_and_resolution_both_bind_the_source() {
    let condition = Condition::not(Condition::at_least(
        ObjectSelector::graveyard(Actor::You, CardPredicate::namesake()).count(),
        1,
    ));
    let definition = PrintedCharacteristics {
        statics: vec![CostModification::reduce(
            CostSubject::This,
            ObjectSelector::each_you_control(CardPredicate::namesake())
                .property(ObjectProperty::Power, Aggregate::Max),
        )
        .when(condition.clone())
        .into()],
        spell_effects: vec![Effect::If {
            condition: Box::new(condition),
            then: Vec::new(),
            otherwise: Vec::new(),
        }]
        .into(),
        ..Default::default()
    };
    assert!(misplaced_source_relations(&definition).is_empty());
    assert!(misplaced_value_reads(&definition).is_empty());
}

#[test]
fn only_zone_selections_store_the_predicate_without_its_source() {
    let select = |from| Effect::SelectObjects {
        from,
        distinct_names: false,
        distinct_powers: false,
        random: false,
        may: false,
        predicate: Box::new(CardPredicate::namesake()),
        min: 0,
        max: EffectValue::Fixed(1),
        max_total_mana_value: None,
        exact_mana_value: None,
        slots: Vec::new(),
        max_mana_value: None,
        effects: Vec::new(),
        if_declined: Vec::new(),
        slot_per_color: false,
    };
    let definition = PrintedCharacteristics {
        spell_effects: vec![
            select(ObjectSelector::Zone(ZoneType::Library)),
            select(ObjectSelector::CardsThisWay),
        ]
        .into(),
        ..Default::default()
    };
    assert_eq!(
        misplaced_source_relations(&definition),
        ["/spell_effects/0/SelectCards/predicate/source_relation"]
    );
}

#[test]
fn cost_reduction_can_read_its_source_but_retained_cda_cannot() {
    let mut definition = PrintedCharacteristics {
        statics: vec![CostModification::reduce_with_floor(
            CostSubject::activated(CardPredicate::namesake()),
            1,
            1,
        )
        .into()],
        ..Default::default()
    };
    assert!(misplaced_source_relations(&definition).is_empty());

    definition
        .statics
        .push(StaticAbility::cda(vec![Modification::SetBasePt {
            power: Some(
                ObjectSelector::each_you_control(CardPredicate::namesake()).property(
                    managym::state::ability::ObjectProperty::Colors,
                    Aggregate::Distinct,
                ),
            ),
            toughness: None,
        }]));
    assert_eq!(
        misplaced_source_relations(&definition),
        ["/statics/1/Continuous/modifications/0/SetBasePt/power/Property/of/Each/clause/predicate/source_relation"]
    );
}

/// The printed characteristics of every card face, token, emblem and meld
/// result.
fn authored_definitions() -> impl Iterator<Item = &'static PrintedCharacteristics> {
    static MELD_RESULTS: LazyLock<Vec<MeldResultDefinition>> =
        LazyLock::new(|| (managym_card_sets().meld_results)());
    catalog()
        .iter()
        .flat_map(|card| std::iter::once(&card.printed).chain(card.back_face.as_deref()))
        .chain(token_catalog().iter().map(|token| &token.printed))
        .chain(emblem_catalog().iter().map(|emblem| &emblem.printed))
        .map(|definition| definition as &PrintedCharacteristics)
        .chain(MELD_RESULTS.iter().map(|meld| &meld.printed))
}

#[test]
fn additional_cost_queries_match_the_printed_face() {
    use managym::state::stack_object::{AdditionalCostKind, AnnouncedCosts};

    struct Queries<'a> {
        name: &'a str,
        available: AnnouncedCosts,
    }

    impl Visitor for Queries<'_> {
        fn node(&mut self, node: &dyn Any) {
            use AdditionalCostKind::{Bargain, Entwine, Gift, Kicker, Offspring, Optional};

            // compatibility: remove in 0.5.0 (additional-cost conditions)
            let kind = match (node.downcast_ref(), node.downcast_ref()) {
                (Some(Condition::AdditionalCostPaid(kind)), _) => {
                    assert!(
                        !matches!(kind, Kicker | Entwine | Optional | Offspring | Gift),
                        "{} must use the published condition for {kind:?}",
                        self.name
                    );
                    *kind
                }
                (_, Some(EffectValue::TimesAdditionalCostPaid(kind))) => {
                    assert_ne!(*kind, Kicker, "{} must use TimesKicked", self.name);
                    *kind
                }
                (Some(Condition::Kicked), _) if self.available.paid_count(Bargain) > 0 => {
                    panic!("{} must use AdditionalCostPaid(Bargain)", self.name);
                }
                _ => return,
            };
            assert!(
                self.available.paid_count(kind) > 0,
                "{} reads missing {kind:?}",
                self.name
            );
        }
    }

    for face in authored_definitions() {
        let mut available = AnnouncedCosts::NONE;
        for (slot, cost) in face.additional_costs.iter().enumerate() {
            available.record_additional(slot, cost, 1);
        }
        face.walk(&mut Queries {
            name: &face.name,
            available,
        });
    }
}

/// `Target` reads one chosen target and `Targets` every one, so an
/// instruction under a clause that takes several says `Targets` (CR 601.2c).
#[test]
fn every_multi_target_instruction_reads_all_its_targets() {
    #[derive(Default)]
    struct Singular(bool);
    impl Visitor for Singular {
        fn field(&mut self, _owner: &'static str, field: &'static str, value: &dyn Any) {
            self.0 |= matches!(field, "what" | "on" | "affected")
                && matches!(
                    value.downcast_ref::<ObjectSelector>(),
                    Some(ObjectSelector::Target(_))
                );
        }
    }
    #[derive(Default)]
    struct Clauses(bool);
    impl Visitor for Clauses {
        fn node(&mut self, node: &dyn Any) {
            let Some(Effect::TargetClause {
                requirement,
                effects,
            }) = node.downcast_ref::<Effect>()
            else {
                return;
            };
            for effect in effects {
                if requirement.max > 1 && !matches!(effect, Effect::ForEachTarget { .. }) {
                    let mut singular = Singular::default();
                    effect.walk(&mut singular);
                    self.0 |= singular.0;
                }
            }
        }
    }
    let one_slot: Vec<_> = authored_definitions()
        .filter(|definition| {
            let mut clauses = Clauses::default();
            definition.walk(&mut clauses);
            clauses.0
        })
        .map(|definition| &definition.name)
        .collect();
    assert!(one_slot.is_empty(), "{one_slot:?}");
}

/// The rules read CR 605.1a (`is_mana_ability`); the payment engine reads what
/// it can run inline (`pays_inline`). A card that separates them needs the
/// engine to resolve that mana ability off the stack first (CR 605.3b).
#[test]
fn every_authored_mana_ability_pays_inline() {
    struct Abilities<'a> {
        card: &'a str,
        seen: usize,
        disagreeing: Vec<String>,
    }
    impl Visitor for Abilities<'_> {
        fn node(&mut self, node: &dyn Any) {
            let Some(ability) = node.downcast_ref::<ActivatedAbilityDefinition>() else {
                return;
            };
            self.seen += 1;
            if ability.is_mana_ability() != ability.pays_inline() {
                self.disagreeing.push(format!(
                    "{}: costs {:?}, effects {:?}",
                    self.card, ability.costs, ability.effects
                ));
            }
        }
    }
    let mut seen = 0;
    let mut disagreeing = Vec::new();
    for definition in authored_definitions() {
        let mut abilities = Abilities {
            card: &definition.name,
            seen: 0,
            disagreeing: Vec::new(),
        };
        definition.walk(&mut abilities);
        seen += abilities.seen;
        disagreeing.append(&mut abilities.disagreeing);
    }
    assert!(seen > 0);
    assert!(
        disagreeing.is_empty(),
        "is_mana_ability (CR 605.1a) and pays_inline disagree. A mana ability the payment \
         engine cannot run inline would use the stack, against CR 605.3b:\n{}",
        disagreeing.join("\n")
    );
}

fn unsupported_object_clause_zones(definition: &PrintedCharacteristics) -> Vec<String> {
    fn visit(value: &Value, path: &str, invalid: &mut Vec<String>) {
        match value {
            Value::Object(fields) => {
                for (key, child) in fields {
                    let path = format!("{path}/{key}");
                    let slot = match key.as_str() {
                        "Chosen" | "Each" => child.get("clause").map(|clause| ("clause", clause)),
                        "EntersAsCopy" => {
                            child.pointer("/on/This").map(|clause| ("on/This", clause))
                        }
                        _ => None,
                    };
                    if let Some((slot, clause)) = slot {
                        let clause: ObjectClause = serde_json::from_value(clause.clone())
                            .expect("object clauses round trip");
                        let supported = if key == "Each" {
                            clause.only_batch_zones()
                        } else if key == "EntersAsCopy" {
                            clause.only_entry_copy_zones()
                        } else {
                            clause.only_battlefield()
                        };
                        if !supported {
                            invalid.push(format!("{path}/{slot}"));
                        }
                    }
                    visit(child, &path, invalid);
                }
            }
            Value::Array(items) => {
                for (index, child) in items.iter().enumerate() {
                    visit(child, &format!("{path}/{index}"), invalid);
                }
            }
            _ => {}
        }
    }
    let mut invalid = Vec::new();
    visit(&serde_json::to_value(definition).unwrap(), "", &mut invalid);
    invalid
}

#[test]
fn authored_object_clauses_use_supported_zones() {
    let check = |definition: &PrintedCharacteristics| {
        let invalid = unsupported_object_clause_zones(definition);
        assert!(invalid.is_empty(), "{}: {invalid:?}", definition.name);
    };
    authored_definitions().for_each(check);
    for meld in (managym_card_sets().meld_results)() {
        check(&meld.printed);
    }
}

#[test]
fn object_clause_zone_audit_checks_alternatives_and_entry_copies() {
    let clause = |zone| {
        ObjectClause::any_of(vec![
            ObjectClause::creature(),
            ObjectClause::new(ZoneSet::single(zone), CardPredicate::creature()),
        ])
    };
    for zone in ZoneType::ALL {
        let definition = PrintedCharacteristics {
            spell_effects: vec![
                Effect::tap(ObjectSelector::chosen_matching(clause(zone))),
                Effect::tap(ObjectSelector::each(clause(zone))),
            ]
            .into(),
            replacement_effects: vec![ReplacementEffect::EntersAsCopy {
                tapped: false,
                on: EntryCopyScope::This(clause(zone)),
                exceptions: vec![],
                additional_counters: None,
                copied_counters: false,
                then: Vec::new(),
            }],
            ..Default::default()
        };
        let paths = unsupported_object_clause_zones(&definition);
        let contains = |suffix| paths.iter().any(|path| path.ends_with(suffix));
        let off_battlefield = zone != ZoneType::Battlefield;
        let outside_batch = !matches!(
            zone,
            ZoneType::Battlefield | ZoneType::Graveyard | ZoneType::Exile | ZoneType::Stack
        );
        assert_eq!(contains("/Chosen/clause"), off_battlefield, "{zone:?}");
        assert_eq!(contains("/Each/clause"), outside_batch, "{zone:?}");
        assert_eq!(
            contains("/EntersAsCopy/on/This"),
            !matches!(zone, ZoneType::Battlefield | ZoneType::Graveyard),
            "{zone:?}"
        );
    }
}

#[derive(Clone, Copy)]
struct TargetScope<'a> {
    clauses: &'a [TargetRequirement],
    per_target: bool,
}

/// How one placement scope names its targets, in program order.
#[derive(Default)]
struct TargetReads {
    /// Selectors that carry a spec: the declaring effect, the spec, its path.
    declared: Vec<(usize, Value, String)>,
    first_read: Option<usize>,
    first_bound_player: Option<usize>,
    other_read: bool,
}

#[derive(Default)]
struct TargetAudit {
    triggered: bool,
    findings: Vec<String>,
    reads: TargetReads,
    /// The effect whose operands are being read, and how many have been seen.
    current: usize,
    seen: usize,
}

impl TargetAudit {
    fn reject(&mut self, path: &str, message: &str) {
        self.findings.push(format!("{path}: {message}"));
    }

    fn definition(&mut self, card: &PrintedCharacteristics, path: &str) {
        self.ability_program(&card.spell_effects, path, false);
        let aura_without_host = card.subtypes.iter().any(|subtype| subtype == "Aura")
            && card.spell_effects.all_effects().any(|effect| {
                matches!(
                    effect,
                    Effect::Attach {
                        attachment: ObjectSelector::This,
                        what,
                        ..
                    } if what.declared_target().is_none()
                )
            });
        if aura_without_host {
            self.reject(path, "an Aura's Attach must declare what it enchants");
        }
        for (i, ability) in card.abilities.iter().enumerate() {
            self.ability_program(
                ability.trigger_rule().program,
                &format!("{path}/abilities/{i}"),
                true,
            );
        }
        for (i, ability) in card.activated_abilities.iter().enumerate() {
            self.ability_program(&ability.effects, &format!("{path}/activations/{i}"), false);
        }
        for (i, ability) in card.statics.iter().enumerate() {
            self.static_grants(ability, &format!("{path}/statics/{i}"));
        }
        for (i, replacement) in card.replacement_effects.iter().enumerate() {
            let path = format!("{path}/replacement_effects/{i}");
            match replacement {
                ReplacementEffect::EntersAsCopy { exceptions, .. } => {
                    self.copy_grants(exceptions, &path)
                }
                ReplacementEffect::ExileIfWouldDie { then, .. }
                | ReplacementEffect::ModifyDamage {
                    transform:
                        DamageTransform::PreventAndRemoveCounters { then, .. }
                        | DamageTransform::PreventNext { then },
                    ..
                } => self.program(then, &path),
                _ => {}
            }
        }
        if let Some((left, right)) = card.split_halves() {
            self.definition(left, &format!("{path}/split_left"));
            self.definition(right, &format!("{path}/split_right"));
        } else if let Some(inset) = &card.inset {
            self.definition(inset.characteristics(), &format!("{path}/inset"));
        }
    }

    /// A spell or ability's program: its instructions, or its modes.
    fn ability_program(&mut self, program: &Program, path: &str, triggered: bool) {
        let caller = std::mem::replace(&mut self.triggered, triggered);
        match program {
            Program::Effects(effects) => self.program(effects, path),
            Program::Modes(modes) => self.modal(modes, path),
        }
        self.triggered = caller;
    }

    fn static_grants(&mut self, ability: &StaticAbility, path: &str) {
        match ability {
            StaticAbility::AttachedHas(ability) => {
                self.ability_program(&ability.effects, path, false)
            }
            StaticAbility::Continuous(effect) => {
                for (i, modification) in effect.modifications.iter().enumerate() {
                    self.modification_grants(modification, &format!("{path}/modifications/{i}"));
                }
            }
            StaticAbility::PlayerHas { modification, .. } => {
                self.modification_grants(modification, path)
            }
            _ => {}
        }
    }

    fn modification_grants<N>(&mut self, modification: &Modification<N>, path: &str) {
        match modification {
            Modification::GrantActivated(ability) => {
                self.ability_program(&ability.effects, path, false)
            }
            Modification::GrantTriggered(ability) => {
                self.ability_program(ability.trigger_rule().program, path, true)
            }
            Modification::GrantStatic(ability) => self.static_grants(ability, path),
            _ => {}
        }
    }

    fn copy_grants<N: Clone>(&mut self, exceptions: &[CopyException<N>], path: &str) {
        for (i, exception) in exceptions.iter().enumerate() {
            self.modification_grants(&exception.modification(), &format!("{path}/exceptions/{i}"));
        }
    }

    fn program(&mut self, effects: &[Effect], path: &str) {
        self.placement(effects.iter(), effect_target_requirements(effects), path);
    }

    fn modal(&mut self, modes: &Modes, path: &str) {
        // CR 700.2. A repeated or combined bullet still has its own
        // target declarations, clause indices and relation lookahead.
        for (index, effects) in modes.modes.iter().enumerate() {
            self.program(effects, &format!("{path}/modes/[{index}]"));
        }
    }

    fn placement<'a>(
        &mut self,
        effects: impl Iterator<Item = &'a Effect> + Clone,
        clauses: Cow<'_, [TargetRequirement]>,
        path: &str,
    ) {
        let explicit = effects
            .clone()
            .any(|effect| matches!(effect, Effect::TargetClause { .. }));
        for (index, clause) in clauses.iter().enumerate() {
            if clause.condition.is_some()
                && (index != 0
                    || !clause.spec.accepts_players()
                    || !clause.spec.objects.is_empty()
                    || clause.spec.accepts_abilities())
            {
                self.reject(
                    path,
                    "a target condition requires a players-only first clause",
                );
            }
        }
        let mut mandatory_related = 0;
        for (i, clause) in clauses.iter().enumerate().skip(1) {
            if clause.min > 0 && clause.relation.is_some() {
                mandatory_related += 1;
                if clause.relation == Some(TargetRelation::DistinctFromEarlier)
                    && clauses[..i].iter().any(|earlier| earlier.min > 1)
                {
                    self.reject(
                        path,
                        "mandatory distinct clause follows a multi-target minimum",
                    );
                }
            }
        }
        if mandatory_related > 1 {
            self.reject(
                path,
                "more than one mandatory related clause needs lookahead",
            );
        }
        let scope = TargetScope {
            clauses: &clauses,
            per_target: false,
        };
        let caller = std::mem::take(&mut self.reads);
        for (i, effect) in effects.enumerate() {
            self.effect(effect, scope, true, &format!("{path}/effects/{i}"));
        }
        let reads = std::mem::replace(&mut self.reads, caller);
        self.declarations(reads, explicit, &clauses, path);
    }

    /// Each clause states its spec once: on the `TargetClause`, or on the
    /// first selector of an unwrapped program that reads the target.
    fn declarations(
        &mut self,
        reads: TargetReads,
        explicit: bool,
        clauses: &[TargetRequirement],
        path: &str,
    ) {
        if explicit {
            for (_, _, path) in &reads.declared {
                self.reject(path, "a selector declares a spec beside TargetClause");
            }
            return;
        }
        let [(at, spec, declared_at)] = reads.declared.as_slice() else {
            if !reads.declared.is_empty() {
                self.reject(path, "only the first target reader declares the spec");
            } else if reads.first_bound_player.is_some() && reads.other_read {
                self.reject(
                    path,
                    "TargetPlayer cannot declare beside other target reads",
                );
            }
            return;
        };
        let inferred = clauses.first().map(|clause| &clause.spec);
        if inferred.map(|spec| serde_json::to_value(spec).unwrap()) != Some(spec.clone()) {
            self.reject(declared_at, "the declared spec is not the inferred clause");
        }
        if inferred.is_some_and(|spec| {
            spec.objects.is_empty() && spec.players.is_none() && spec.abilities.is_none()
        }) {
            self.reject(declared_at, "the declared spec admits nothing");
        }
        if reads.first_read.is_some_and(|first| first < *at) {
            self.reject(declared_at, "the first target reader must declare the spec");
        }
        if reads.first_bound_player.is_some()
            && inferred.is_some_and(|spec| {
                spec.players.is_none() || !spec.objects.is_empty() || spec.abilities.is_some()
            })
        {
            self.reject(declared_at, "TargetPlayer needs a declared player");
        }
    }

    fn effect(&mut self, effect: &Effect, scope: TargetScope<'_>, top: bool, path: &str) {
        if matches!(
            effect,
            Effect::DealDamage {
                by: Some(ObjectSelector::This),
                ..
            }
        ) {
            self.reject(path, "damage from the resolving source must omit by");
        }
        let at = self.seen;
        self.seen += 1;
        // Inspect values, selectors, and conditions through their tagged
        // definitions. Pull out child instructions before inspecting these
        // operands so a new stack object does not borrow its caller's slots.
        let mut value = serde_json::to_value(effect).unwrap();
        if let Some((tag, body)) = value
            .as_object_mut()
            .and_then(|node| node.iter_mut().next())
        {
            let path = format!("{path}/{tag}");
            let child_scope = TargetScope {
                per_target: scope.per_target || matches!(effect, Effect::ForEachTarget { .. }),
                ..scope
            };
            let mut children = |field: &str, effects: &[Effect]| {
                body.as_object_mut().unwrap().remove(field);
                for (i, child) in effects.iter().enumerate() {
                    self.effect(child, child_scope, false, &format!("{path}/{field}/{i}"));
                }
            };
            match effect {
                Effect::WhenYouDo { program, .. }
                | Effect::CreateDelayedTrigger { program, .. } => {
                    body.as_object_mut().unwrap().remove("effects");
                    self.ability_program(program, &path, true);
                }
                Effect::TargetClause { effects, .. } => {
                    children("effects", effects);
                    if !top {
                        self.reject(&path, "TargetClause must be at placement");
                    }
                }
                Effect::If {
                    then, otherwise, ..
                } => {
                    children("then", then);
                    children("otherwise", otherwise);
                }
                Effect::OptionalPayment {
                    cost,
                    if_paid,
                    if_declined,
                    ..
                } => {
                    children("if_paid", if_paid);
                    children("if_declined", if_declined);
                    if matches!(cost.as_ref(), PaymentCost::Mana(mana) if *mana == ManaCost::default())
                    {
                        self.reject(
                            &path,
                            "a free optional effect must use May or a two-branch ChooseOne",
                        );
                    }
                }
                Effect::SelectObjects {
                    effects,
                    if_declined,
                    ..
                } => {
                    children("effects", effects);
                    children("if_declined", if_declined);
                }
                Effect::ForEachTarget { effects }
                | Effect::ChooseDamageSource { effects }
                | Effect::ForPlayer { effects, .. }
                | Effect::ForEachColor { effects }
                | Effect::RepeatWhile { effects, .. }
                | Effect::Simultaneously { effects }
                | Effect::Sequence { effects }
                | Effect::ChooseValue { effects, .. }
                | Effect::OpponentChoosesRevealed { effects, .. }
                | Effect::Vote { effects, .. }
                | Effect::EachPlayerChooses { effects, .. }
                | Effect::EachPlayerMay { effects }
                | Effect::RevealUntil { effects, .. }
                | Effect::ExileUntil { effects, .. }
                | Effect::MayOnceEachTurn { effects } => children("effects", effects),
                // The extra turn's program runs from a fresh, targetless frame.
                Effect::TakeExtraTurn { during, .. } => {
                    body.as_object_mut().unwrap().remove("during");
                    let targetless = TargetScope {
                        clauses: &[],
                        per_target: false,
                        ..scope
                    };
                    for (i, child) in during.iter().enumerate() {
                        self.effect(child, targetless, false, &format!("{path}/during/{i}"));
                    }
                }
                Effect::OwnerPutsIntoLibrary { if_top, .. } => children("if_top", if_top),
                Effect::MayCast(window) => {
                    children("if_none_cast", &window.if_none_cast);
                    children("after_cast", &window.after_cast);
                }
                Effect::OptionalManaPaymentX { if_paid, .. } => children("if_paid", if_paid),
                Effect::Repeat { effect, .. } | Effect::OnNthResolutionThisTurn { effect, .. } => {
                    children("effect", std::slice::from_ref(effect));
                }
                Effect::May { effects } => children("effects", effects),
                Effect::ChooseOne { options } => {
                    if options.len() == 2 && options.iter().any(Vec::is_empty) {
                        self.reject(&path, "single-branch optional effects must use May");
                    }
                    body.as_object_mut().unwrap().remove("options");
                    for (i, effects) in options.iter().enumerate() {
                        for (j, effect) in effects.iter().enumerate() {
                            self.effect(effect, scope, false, &format!("{path}/options/{i}/{j}"));
                        }
                    }
                }
                Effect::ApplyContinuous { modification, .. } => {
                    self.modification_grants(modification, &path)
                }
                Effect::Move {
                    entry_modifications,
                    ..
                } => {
                    for (i, modification) in entry_modifications.iter().enumerate() {
                        self.modification_grants(
                            modification,
                            &format!("{path}/entry_modifications/{i}"),
                        );
                    }
                }
                Effect::BecomeCopy { exceptions, .. }
                | Effect::CreateTokenCopy { exceptions, .. }
                | Effect::CopySpell { exceptions, .. } => self.copy_grants(exceptions, &path),
                Effect::PutCounters { .. }
                | Effect::Train
                | Effect::ShareAbilities { .. }
                | Effect::PutCountersFrom { .. }
                | Effect::Sacrifice { .. }
                | Effect::Tap { .. }
                | Effect::Prepare { .. }
                | Effect::Unprepare { .. }
                | Effect::LinkExiled { .. }
                | Effect::Unattach { .. }
                | Effect::SetClassLevel(_)
                | Effect::ChooseRingBearer { .. }
                | Effect::Harness { .. }
                | Effect::Solve { .. }
                | Effect::UnlockDoor { .. }
                | Effect::TurnFaceUp { .. }
                | Effect::Monstrosity { .. }
                | Effect::Suspect { .. }
                | Effect::Unsuspect { .. }
                | Effect::PhaseOut { .. }
                | Effect::Untap { .. }
                | Effect::RemoveAllCounters { .. }
                | Effect::CumulativeUpkeep { .. }
                | Effect::ExchangeLifeTotals { .. }
                | Effect::SetLifeTotal { .. }
                | Effect::RevealTopCrossLoseLife { .. }
                | Effect::DrainLife { .. }
                | Effect::MillCards { .. }
                | Effect::SelectTargetRequirement { .. }
                | Effect::Discard { .. }
                | Effect::DiscardCards { .. }
                | Effect::DiscardHand { .. }
                | Effect::Destroy { .. }
                | Effect::Airbend { .. }
                | Effect::BecomePlotted { .. }
                | Effect::AdditionalCombatPhase { .. }
                | Effect::AdditionalStep { .. }
                | Effect::PayLifeBid { .. }
                | Effect::NameAndExileFromTargetPlayer { .. }
                | Effect::ExileNamed { .. }
                | Effect::SearchAndExileNamed { .. }
                | Effect::MayExileTriggeringWithSource
                | Effect::ChooseExiledWithSource { .. }
                | Effect::HaveAbilitiesOf { .. }
                | Effect::EndTheTurn
                | Effect::LoseGame
                | Effect::WinGame
                | Effect::ControlPlayer { .. }
                | Effect::Transform { .. }
                | Effect::SetDayNight(_)
                | Effect::ExileMeldPair { .. }
                | Effect::MeldExiled { .. }
                | Effect::GainControl { .. }
                | Effect::ExchangeControl { .. }
                | Effect::GrantPlay { .. }
                | Effect::MayLookAtWhileExiled { .. }
                | Effect::Remember { .. }
                | Effect::RecordSourceChoice { .. }
                | Effect::ExileLinked { .. }
                | Effect::ShuffleGraveyardIntoLibrary
                | Effect::Reveal { .. }
                | Effect::RevealHandDiscardChosen { .. }
                | Effect::Counter { .. }
                | Effect::DrawCards { .. }
                | Effect::Connive { .. }
                | Effect::Explore { .. }
                | Effect::Endure { .. }
                | Effect::Discover { .. }
                | Effect::Investigate { .. }
                | Effect::GiveGift { .. }
                | Effect::Fabricate { .. }
                | Effect::Incubate { .. }
                | Effect::LoseLife { .. }
                | Effect::RingTemptsYou
                | Effect::Enlist
                | Effect::CreateEmblem { .. }
                | Effect::CreateToken { .. }
                | Effect::Amass { .. }
                | Effect::Attach { .. }
                | Effect::DistributeCountersToTappedOpponentCreatures { .. }
                | Effect::RestoreController(_)
                | Effect::BindColor { .. }
                | Effect::GainLife { .. }
                | Effect::BecomeMonarch { .. }
                | Effect::ChangeSpeed { .. }
                | Effect::Scry { .. }
                | Effect::ManifestDread
                | Effect::Cloak
                | Effect::SeparatePiles { .. }
                | Effect::Surveil { .. }
                | Effect::Proliferate
                | Effect::AddCounterOfEachKind { .. }
                | Effect::AddAnotherCounter { .. }
                | Effect::RememberChoice { .. }
                | Effect::FlipCoins { .. }
                | Effect::RollDie { .. }
                | Effect::RevealLibraryTop
                | Effect::PutTopCardsInHand { .. }
                | Effect::CopyTriggeringObject
                | Effect::Paradigm
                | Effect::ChangeTarget { .. }
                | Effect::OpenSealedPack
                | Effect::Conjure { .. }
                | Effect::Learn
                | Effect::LookAt { .. }
                | Effect::CounterUnlessPays { .. }
                | Effect::Earthbend { .. }
                | Effect::AddMana { .. }
                | Effect::AddOneColorManaValue { .. }
                | Effect::AddManaCombination { .. }
                | Effect::Fight { .. }
                | Effect::ShuffleLibrary
                | Effect::NoteManaTypeSpent
                | Effect::ShuffleAndPlace { .. }
                | Effect::ShuffleIntoLibrary { .. }
                | Effect::RemoveCounters { .. }
                | Effect::AddManaPerColor { .. }
                | Effect::AddManaOfType { .. }
                | Effect::AddSpellEntryCounters { .. }
                | Effect::MoveCounters { .. }
                | Effect::VentureIntoTheDungeon
                | Effect::EnterRoom { .. }
                | Effect::DealDamage { .. } => {}
            }
            self.current = at;
            if matches!(effect, Effect::OwnerPutsIntoLibrary { .. }) {
                let spec = body.as_object_mut().unwrap().remove("target");
                if let Some(spec) = spec {
                    self.reads.declared.push((at, spec, path.clone()));
                }
                self.read_name("Target", scope, &path);
            }
            self.operands(body, scope, &path);
        }
    }

    fn operands(&mut self, value: &Value, scope: TargetScope<'_>, path: &str) {
        match value {
            Value::Object(fields) => {
                for (tag, body) in fields {
                    if matches!(
                        tag.as_str(),
                        "GrantActivated" | "GrantTriggered" | "GrantStatic" | "GrantStaticIfAbsent"
                    ) {
                        // Printed and acquired abilities have their own placements.
                        continue;
                    }
                    let path = format!("{path}/{tag}");
                    if !self.triggered
                        && matches!(tag.as_str(), "chooser" | "controller")
                        && body == "TriggeringPlayer"
                    {
                        self.reject(&path, "TriggeringPlayer requires a triggered ability");
                    }
                    if tag == "Players"
                        && (body.get("Target").is_some() || body.get("TargetClause").is_some())
                    {
                        self.reject(&path, "targeted players must use Target or ClauseTarget");
                    }
                    if matches!(tag.as_str(), "ZoneOf" | "LibraryTopOf")
                        && body.get("player").is_some_and(|player| player == "You")
                    {
                        self.reject(
                            &path,
                            if tag == "ZoneOf" {
                                "own zone must use Zone"
                            } else {
                                "own library top must use LibraryTop"
                            },
                        );
                    }
                    if tag == "TargetClause" && !body.is_number() {
                        self.reject(&path, "TargetClause must be at placement");
                    } else if matches!(tag.as_str(), "ClauseTarget" | "TargetClause") {
                        if body
                            .as_u64()
                            .is_none_or(|i| i >= scope.clauses.len() as u64)
                        {
                            self.reject(&path, "target clause index is out of bounds");
                        }
                        if scope.per_target {
                            self.reject(&path, "indexed target read inside ForEachTarget");
                        }
                    }
                    if matches!(tag.as_str(), "Target" | "TargetAndSameName") && !body.is_null() {
                        self.reads
                            .declared
                            .push((self.current, body.clone(), path.clone()));
                    }
                    self.read_name(tag, scope, &path);
                    self.operands(body, scope, &path);
                }
            }
            Value::Array(items) => {
                for (i, item) in items.iter().enumerate() {
                    self.operands(item, scope, &format!("{path}/{i}"));
                }
            }
            Value::String(tag) => self.read_name(tag, scope, path),
            _ => {}
        }
    }

    fn read_name(&mut self, tag: &str, scope: TargetScope<'_>, path: &str) {
        let unindexed = matches!(
            tag,
            "Target"
                | "Targets"
                | "AllTargets"
                | "AllTargetsLegal"
                | "TargetAndSameName"
                | "TargetPlayer"
                | "TargetController"
                | "TargetOwner"
                | "TargetMatches"
                | "TargetCardExiled"
                | "TargetDivision"
        );
        if !unindexed && !matches!(tag, "ClauseTarget" | "TargetClause") {
            return;
        }
        let first = self.reads.first_read.get_or_insert(self.current);
        *first = self.current.min(*first);
        if tag == "TargetPlayer" {
            self.reads.first_bound_player.get_or_insert(self.current);
        } else {
            self.reads.other_read = true;
        }
        if unindexed && scope.clauses.is_empty() {
            self.reject(path, "target read without a targeting clause");
        }
    }
}

#[test]
fn authored_target_reads_have_a_placement_authority() {
    let mut audit = TargetAudit::default();
    for card in authored_definitions() {
        audit.definition(card, &card.name);
    }
    for meld in (managym_card_sets().meld_results)() {
        audit.definition(&meld.printed, &meld.printed.name);
    }
    assert!(audit.findings.is_empty(), "{}", audit.findings.join("\n"));
}

#[test]
fn damage_from_the_resolving_source_omits_the_source_selector() {
    let mut audit = TargetAudit::default();
    audit.program(
        &[Effect::DealDamage {
            amount: 1.into(),
            what: ObjectSelector::you(),
            by: Some(ObjectSelector::This),
            excess_to_controller: false,
            cant_be_prevented: false,
        }],
        "/damage",
    );
    assert_eq!(
        audit.findings,
        ["/damage/effects/0: damage from the resolving source must omit by"]
    );
}

#[test]
fn exile_until_and_extra_turn_programs_get_the_effect_audit() {
    use managym::state::ability::PlayerSelector;

    let bad = || Effect::DealDamage {
        amount: 1.into(),
        what: ObjectSelector::you(),
        by: Some(ObjectSelector::This),
        excess_to_controller: false,
        cant_be_prevented: false,
    };
    let reads_target = || Effect::destroy(ObjectSelector::ClauseTarget(0));
    let clause = TargetRequirement::one(managym::state::ability::TargetSpec::creature());
    let exile_until = |effects| Effect::ExileUntil {
        max_mana_value: None,
        player: PlayerSelector::You,
        until: Box::new(ExileStop::Card(CardPredicate::default())),
        effects,
        linked: false,
    };
    let mut audit = TargetAudit::default();
    audit.program(&[exile_until(vec![bad()])], "/x");
    assert_eq!(
        audit.findings,
        ["/x/effects/0/ExileUntil/effects/0: damage from the resolving source must omit by"]
    );
    // The extra turn's program has a fresh frame: the spell's targets are gone.
    let mut audit = TargetAudit::default();
    audit.program(
        &[
            Effect::declare_target(clause),
            Effect::TakeExtraTurn {
                who: PlayerSelector::You,
                during: vec![reads_target()],
            },
        ],
        "/x",
    );
    assert!(
        audit
            .findings
            .iter()
            .any(|f| f.ends_with("target clause index is out of bounds")),
        "{:?}",
        audit.findings
    );
}

#[test]
fn untargeted_exile_linked_owner_passes_the_target_audit() {
    use managym::state::ability::{LinkedChooser, PlayerSelector};
    use managym::state::permission::{PlayDuration, PlayTerms};

    let mut audit = TargetAudit::default();
    audit.program(
        &[Effect::ExileLinked {
            chooser: LinkedChooser::Owner,
            zone: ZoneType::Hand,
            predicate: Box::new(CardPredicate::nonland()),
            up_to: false,
            until: PlayDuration::WhileControllingSource,
            terms: Box::new(PlayTerms::default()),
            player: PlayerSelector::EachOpponent,
        }],
        "/exile_linked",
    );
    assert!(audit.findings.is_empty(), "{:?}", audit.findings);
}

#[test]
fn targeted_players_in_object_slots_use_the_object_target() {
    use managym::state::ability::{PlayerSelector, TargetSpec};

    let spec = TargetSpec::player();
    let clause = TargetRequirement::one(spec.clone());
    let message = "targeted players must use Target or ClauseTarget";
    for (what, requirements, rejected) in [
        (
            ObjectSelector::Players(PlayerSelector::target(spec.clone())),
            vec![],
            true,
        ),
        (
            ObjectSelector::Players(PlayerSelector::TargetClause(0)),
            vec![clause.clone()],
            true,
        ),
        (ObjectSelector::target(spec), vec![], false),
        (ObjectSelector::ClauseTarget(0), vec![clause], false),
    ] {
        if rejected {
            assert!(what.declared_target().is_none());
        }
        let mut audit = TargetAudit::default();
        let program: Vec<_> = requirements
            .into_iter()
            .map(Effect::declare_target)
            .chain([Effect::deal_damage(EffectValue::TargetDivision, what)])
            .collect();
        audit.program(&program, "/divided_damage");
        if rejected {
            assert!(
                audit
                    .findings
                    .iter()
                    .any(|finding| finding.ends_with(message)),
                "{:?}",
                audit.findings
            );
        } else {
            assert!(audit.findings.is_empty(), "{:?}", audit.findings);
        }
    }
}

#[test]
fn target_conditions_and_trigger_bindings_require_their_placement_context() {
    use managym::state::ability::{BoundController, CompareOp, TargetChooser, TargetSpec};
    let clause = |spec, chooser, condition| Effect::TargetClause {
        requirement: Box::new(TargetRequirement {
            chooser,
            condition,
            ..TargetRequirement::one(spec)
        }),
        effects: vec![],
    };
    let player = || clause(TargetSpec::player(), TargetChooser::Controller, None);
    let conditioned = |spec| {
        clause(
            spec,
            TargetChooser::Controller,
            Some(Box::new(Condition::Always)),
        )
    };
    for effects in [
        vec![conditioned(TargetSpec::permanent_or_player())],
        vec![player(), conditioned(TargetSpec::player())],
    ] {
        let mut audit = TargetAudit::default();
        audit.program(&effects, "spell");
        assert!(audit
            .findings
            .iter()
            .any(|f| f.contains("players-only first clause")));
    }
    let bound = ObjectSelector::each_controlled_by(
        BoundController::TriggeringPlayer,
        CardPredicate::creature(),
    );
    for effect in [
        clause(TargetSpec::player(), TargetChooser::TriggeringPlayer, None),
        clause(
            TargetSpec::player(),
            TargetChooser::Controller,
            Some(Box::new(Condition::Compare {
                left: Box::new(bound.count()),
                op: CompareOp::Gt,
                right: Box::new(EffectValue::Fixed(0)),
            })),
        ),
    ] {
        let mut audit = TargetAudit::default();
        let program = Program::Effects(vec![effect]);
        audit.ability_program(&program, "trigger", true);
        assert!(audit.findings.is_empty(), "{:?}", audit.findings);
        audit.ability_program(&program, "spell", false);
        assert!(audit
            .findings
            .iter()
            .any(|f| f.contains("requires a triggered ability")));
    }
}

#[test]
fn rejects_invalid_target_provenance() {
    use managym::state::ability::{PaymentCost, PlayerSelector, TargetSpec};
    use managym::state::mana::ManaCost;
    let creature = TargetSpec::creature();
    let one = TargetRequirement::one(creature.clone());
    let distinct = TargetRequirement {
        relation: Some(TargetRelation::DistinctFromEarlier),
        ..one.clone()
    };
    let clause = |effects| Effect::TargetClause {
        requirement: Box::new(one.clone()),
        effects,
    };
    let damage = |what| Effect::deal_damage(1, what);
    let cases = [
        (
            vec![Effect::If {
                condition: Box::new(Condition::Always),
                then: vec![clause(vec![])],
                otherwise: vec![],
            }],
            vec![],
            "TargetClause must be at placement",
        ),
        (
            vec![Effect::ForEachTarget {
                effects: vec![
                    damage(ObjectSelector::ClauseTarget(0)),
                    Effect::DrawCards {
                        count: 1.into(),
                        who: PlayerSelector::TargetClause(1),
                    },
                ],
            }],
            vec![one.clone()],
            "indexed target read inside ForEachTarget",
        ),
        (
            vec![damage(ObjectSelector::ClauseTarget(1))],
            vec![one.clone()],
            "target clause index is out of bounds",
        ),
        (
            vec![],
            vec![one.clone(), distinct.clone(), distinct.clone()],
            "more than one mandatory related clause needs lookahead",
        ),
        (
            vec![],
            vec![
                TargetRequirement {
                    min: 2,
                    max: 2,
                    ..one.clone()
                },
                distinct,
            ],
            "mandatory distinct clause follows a multi-target minimum",
        ),
        (
            vec![Effect::If {
                condition: Box::new(Condition::target_matches(CardPredicate::creature())),
                then: vec![damage(ObjectSelector::AllTargets)],
                otherwise: vec![Effect::gain_life(EffectValue::TargetDivision)],
            }],
            vec![],
            "target read without a targeting clause",
        ),
        (
            vec![Effect::If {
                condition: Box::new(Condition::AllTargetsLegal),
                then: vec![Effect::gain_life(1)],
                otherwise: vec![],
            }],
            vec![],
            "target read without a targeting clause",
        ),
    ];
    for (effects, requirements, message) in cases {
        let mut audit = TargetAudit::default();
        let program: Vec<_> = requirements
            .into_iter()
            .map(Effect::declare_target)
            .chain(effects)
            .collect();
        audit.program(&program, "/fixture");
        assert!(
            audit
                .findings
                .iter()
                .any(|finding| finding.ends_with(message)),
            "{message}: {:?}",
            audit.findings
        );
    }

    let mut audit = TargetAudit::default();
    audit.modal(
        &Modes {
            min: 1,
            up_to: Some(2.into()),
            modes: vec![
                vec![damage(ObjectSelector::target(creature.clone()))],
                vec![Effect::destroy(ObjectSelector::target(
                    TargetSpec::permanent(CardPredicate::default()),
                ))],
            ],
            ..Default::default()
        },
        "/fixture",
    );
    assert!(audit.findings.is_empty(), "{:?}", audit.findings);

    let mut audit = TargetAudit::default();
    audit.program(
        &[Effect::CounterUnlessPays {
            what: ObjectSelector::target(TargetSpec::ability()),
            cost: Box::new(PaymentCost::Mana(ManaCost::parse("{1}"))),
            x: None,
            exile_if: None,
            if_paid: Vec::new(),
        }],
        "/counter_ability_unless_pays",
    );
    // A reflexive trigger declares its own targets when it goes on the
    // stack. Neither the caller's lack of targets nor the enclosing If
    // forbids the nested trigger's explicit clause.
    audit.program(
        &[Effect::If {
            condition: Box::new(Condition::Always),
            then: vec![Effect::WhenYouDo {
                per_created_token: None,
                intervening_if: None,
                x: None,
                program: vec![clause(vec![damage(ObjectSelector::ClauseTarget(0))])].into(),
            }],
            otherwise: vec![],
        }],
        "/fixture",
    );
    assert!(audit.findings.is_empty(), "{:?}", audit.findings);
}

#[test]
fn modal_trigger_cannot_read_targets_from_its_caller_or_another_mode() {
    use managym::state::ability::TargetSpec;

    let target = TargetRequirement::one(TargetSpec::creature());
    let damage = Effect::deal_damage(1, ObjectSelector::ClauseTarget(0));
    let program = Program::from(Modes {
        modes: vec![
            vec![Effect::TargetClause {
                requirement: Box::new(target.clone()),
                effects: vec![damage.clone()],
            }],
            vec![damage],
        ],
        ..Default::default()
    });
    let mut audit = TargetAudit::default();
    audit.program(
        &[
            Effect::declare_target(target),
            Effect::WhenYouDo {
                per_created_token: None,
                intervening_if: None,
                x: None,
                program,
            },
        ],
        "/fixture",
    );
    let [finding] = audit.findings.as_slice() else {
        panic!("expected one invalid mode, found {:?}", audit.findings);
    };
    assert!(finding.contains("/WhenYouDo/modes/[1]/"), "{finding}");
    assert!(
        finding.ends_with("target clause index is out of bounds"),
        "{finding}"
    );
}

/// `ClauseTarget(i)` is local to its bullet (CR 700.2): an index that fits
/// another bullet's clauses but not its own is rejected.
#[test]
fn modal_bullet_clause_index_must_fit_its_own_bullet() {
    use managym::state::ability::TargetSpec;

    let clause = |effects| Effect::TargetClause {
        requirement: Box::new(TargetRequirement::one(TargetSpec::creature())),
        effects,
    };
    let damage = |index| Effect::deal_damage(1, ObjectSelector::ClauseTarget(index));
    let modes = Modes {
        min: 2,
        up_to: Some(2.into()),
        modes: vec![vec![clause(vec![damage(0)])], vec![clause(vec![damage(1)])]],
        ..Default::default()
    };
    let mut audit = TargetAudit::default();
    audit.modal(&modes, "/fixture");
    assert!(
        audit
            .findings
            .iter()
            .any(|finding| finding.contains("/modes/[1]/")
                && finding.ends_with("target clause index is out of bounds")),
        "{:?}",
        audit.findings
    );
}

#[test]
fn values_and_conditions_read_only_the_context_available_to_them() {
    let mut misplaced = Vec::new();
    let mut check = |definition: &PrintedCharacteristics| {
        misplaced.extend(
            misplaced_value_reads(definition)
                .into_iter()
                .map(|path| format!("{}: {path}", definition.name)),
        );
    };
    authored_definitions().for_each(&mut check);
    for meld in (managym_card_sets().meld_results)() {
        check(&meld.printed);
    }
    assert!(misplaced.is_empty(), "{}", misplaced.join("\n"));
}

#[test]
fn announced_x_is_bound_only_for_cast_and_self_entry_checks() {
    let TriggeredAbility {
        condition: enters, ..
    } = TriggeredAbility::enters(vec![]);
    for (condition, allowed) in [
        (TriggerCondition::YouCastThis, true),
        (
            TriggerCondition::While {
                holds: Condition::Always,
                condition: Box::new(enters),
            },
            true,
        ),
        (
            TriggerCondition::beginning_of(TurnStep::End, Actor::You),
            false,
        ),
    ] {
        let definition = PrintedCharacteristics {
            abilities: vec![TriggeredAbility {
                condition,
                intervening_if: Some(Condition::at_least(EffectValue::X, 5)),
                program: vec![Effect::discard()].into(),
            }],
            ..Default::default()
        };
        assert_eq!(
            misplaced_value_reads(&definition).is_empty(),
            allowed,
            "{:?}",
            definition.abilities
        );
    }
}

#[test]
fn the_check_rejects_a_resolution_only_intervening_if_and_while() {
    let compares_x = Condition::at_least(EffectValue::X.plus(1), 2);
    let allowed = PrintedCharacteristics {
        name: "Witness".into(),
        spell_effects: vec![Effect::If {
            condition: Box::new(Condition::AnyOf(vec![
                Condition::Kicked,
                Condition::target_matches(CardPredicate::creature()),
                compares_x.clone(),
            ])),
            then: vec![Effect::discard()],
            otherwise: vec![],
        }]
        .into(),
        ..Default::default()
    };
    assert!(misplaced_value_reads(&allowed).is_empty());

    let intervening = PrintedCharacteristics {
        name: "Witness".into(),
        abilities: vec![TriggeredAbility {
            condition: TriggerCondition::beginning_of(TurnStep::End, Actor::You),
            intervening_if: Some(Condition::target_controlled_by(Actor::You)),
            program: vec![Effect::discard()].into(),
        }],
        ..Default::default()
    };
    assert_eq!(misplaced_value_reads(&intervening).len(), 1);

    let active = PrintedCharacteristics {
        name: "Witness".into(),
        abilities: vec![TriggeredAbility {
            condition: TriggerCondition::While {
                holds: Condition::AnyOf(vec![Condition::Kicked, compares_x]),
                condition: Box::new(TriggerCondition::beginning_of(TurnStep::End, Actor::You)),
            },
            intervening_if: None,
            program: vec![Effect::discard()].into(),
        }],
        ..Default::default()
    };
    assert_eq!(
        misplaced_value_reads(&active),
        ["/abilities/0/Triggered/condition/While/holds"]
    );

    let source_intervening = PrintedCharacteristics {
        name: "Witness".into(),
        abilities: vec![TriggeredAbility {
            condition: TriggerCondition::beginning_of(TurnStep::End, Actor::You),
            intervening_if: Some(Condition::SourceTapped),
            program: vec![Effect::discard()].into(),
        }],
        ..Default::default()
    };
    assert!(misplaced_value_reads(&source_intervening).is_empty());

    let source_active = PrintedCharacteristics {
        name: "Witness".into(),
        abilities: vec![TriggeredAbility {
            condition: TriggerCondition::While {
                holds: Condition::SourceTapped,
                condition: Box::new(TriggerCondition::beginning_of(TurnStep::End, Actor::You)),
            },
            intervening_if: None,
            program: vec![Effect::discard()].into(),
        }],
        ..Default::default()
    };
    assert!(misplaced_value_reads(&source_active).is_empty());

    let fire = Condition::at_least(
        ObjectSelector::This.property(ObjectProperty::Counters(CounterKind::Fire), Aggregate::Sum),
        3,
    );
    let source_type_grant = PrintedCharacteristics {
        name: "Witness".into(),
        statics: vec![StaticAbility::TypeGrant(StaticTypeGrant {
            scope: StaticScope::This,
            types: vec![CardType::Creature],
            subtypes: Vec::new(),
            condition: Some(fire.clone()),
        })],
        ..Default::default()
    };
    assert!(misplaced_value_reads(&source_type_grant).is_empty());

    // Beastmaster Ascension: layers ask a buff's condition of its source.
    let source_buff = PrintedCharacteristics {
        name: "Witness".into(),
        statics: vec![StaticAbility::continuous(
            StaticScope::This,
            Some(fire.clone()),
            vec![Modification::pump(1, 1)],
        )],
        ..Default::default()
    };
    assert!(misplaced_value_reads(&source_buff).is_empty());

    // Combat supplies the attacking creature as the source.
    let source_unblockable = PrintedCharacteristics {
        name: "Witness".into(),
        statics: vec![StaticAbility::Restriction(StaticRestriction {
            any_zone: false,
            scope: StaticScope::This,
            kind: Restriction::CantBeBlocked,
            unless: Some(Condition::not(fire.clone())),
        })],
        ..Default::default()
    };
    assert!(misplaced_value_reads(&source_unblockable).is_empty());

    let source_cast = PrintedCharacteristics {
        name: "Witness".into(),
        statics: vec![StaticAbility::CastOnlyIf(fire)],
        ..Default::default()
    };
    assert!(misplaced_value_reads(&source_cast).is_empty());
}

#[test]
fn generic_mana_requires_a_dynamic_resolution_value() {
    use managym::state::card::{AdditionalCost, EntryUnless};

    let power = ObjectSelector::This.property(ObjectProperty::Power, Aggregate::Sum);
    let generic = |value| PaymentCost::GenericMana(Box::new(value));
    let mut definition = PrintedCharacteristics {
        statics: vec![StaticAbility::Ward(generic(power.clone()))],
        ..Default::default()
    };
    assert!(misplaced_value_reads(&definition).is_empty());
    definition.additional_costs = vec![AdditionalCost::Pay(generic(EffectValue::X))];
    definition.replacement_effects = vec![ReplacementEffect::EntersTappedUnless(EntryUnless::Pay(
        PaymentCost::All(vec![generic(power)]),
    ))];
    definition.statics = vec![StaticAbility::Ward(generic(1.into()))];
    assert_eq!(
        misplaced_value_reads(&definition),
        [
            "/additional_costs/0/Pay/GenericMana",
            "/replacement_effects/0/EntersTappedUnless/Pay/All/0/GenericMana",
            "/statics/0/Ward/GenericMana",
        ]
    );
}

#[test]
fn additional_life_payments_read_only_announced_x_but_ward_reads_at_resolution() {
    use managym::state::{ability::PaymentCost, card::AdditionalCost};

    let source_power = ObjectSelector::This.property(ObjectProperty::Power, Aggregate::Sum);
    let life = |value| PaymentCost::LifeValue(Box::new(value));
    let mut definition = PrintedCharacteristics {
        additional_costs: vec![AdditionalCost::Pay(PaymentCost::AnyOf(vec![
            life(EffectValue::X),
            PaymentCost::Life(3),
        ]))],
        statics: vec![StaticAbility::Ward(life(source_power.clone()))],
        ..Default::default()
    };
    assert!(misplaced_value_reads(&definition).is_empty());

    for unsupported in [EffectValue::X.plus(1), source_power, 3.into()] {
        definition.additional_costs = vec![AdditionalCost::Pay(life(unsupported))];
        assert_eq!(
            misplaced_value_reads(&definition),
            ["/additional_costs/0/Pay/LifeValue"]
        );
    }
}

#[test]
fn value_slots_report_unavailable_bindings_and_unknown_slots_at_their_json_pointers() {
    let affected = ObjectSelector::Affected.property(ObjectProperty::Power, Aggregate::Sum);
    let definition = PrintedCharacteristics {
        statics: vec![
            CostModification::reduce(CostSubject::This, affected.clone()).into(),
            StaticAbility::continuous(
                StaticScope::This,
                None,
                vec![Modification::ModifyPt {
                    power: affected.clone(),
                    toughness: EffectValue::X,
                }],
            ),
        ],
        spell_effects: vec![
            Effect::gain_life(affected.clone()),
            Effect::return_to_owner(
                ObjectSelector::Remembered,
                false,
                Some(EntryCounters {
                    kind: CounterKind::Revival,
                    count: affected,
                }),
            ),
        ]
        .into(),
        ..Default::default()
    };
    assert_eq!(
        misplaced_value_reads(&definition),
        [
            "/spell_effects/0/GainLife/amount",
            "/spell_effects/1/Move/with_counters/0/1",
            "/statics/0/CostModification/change/Reduce/amount/Generic",
            "/statics/1/Continuous/modifications/0/ModifyPt/toughness",
        ],
    );

    let unknown_slot = serde_json::json!({
        "spell_effects": [{"Fateseal": {"depth": EffectValue::X.plus(1)}}],
    });
    let mut found = Vec::new();
    walk_values(&unknown_slot, "", "", ValueNeeds::default(), &mut found);
    assert_eq!(
        found,
        ["unclassified value slot: /spell_effects/0/Fateseal/depth"]
    );
}

/// The token each TLA allocation template names, by key.
const TLA_TOKEN_KEYS: [(&str, &str); 9] = [
    ("Spirit", "token.spirit"),
    ("Ally", "token.ally"),
    ("Dragon", "token.dragon"),
    ("Monk", "token.monk"),
    ("Soldier", "token.soldier"),
    ("Bear", "token.bear"),
    ("Ballistic Boulder", "token.ballistic_boulder"),
    ("Clue", "token.clue"),
    ("Food", "token.food"),
];

fn catalog_definition(name: &str) -> Option<&'static managym::state::card::CardDefinition> {
    catalog().iter().find(|card| card.printed.name == name)
}

/// Planning inventory is audited against the catalog, never used to admit a
/// card. Back faces and tokens exist but are not independent deck entries.
#[test]
fn tla_allocation_has_every_face_and_fixed_token_in_the_catalog() {
    use managym::cards::{content_pack::default_content_pack, world_pool, Eligibility};
    use std::collections::BTreeSet;
    let catalog = default_content_pack();
    let pool = world_pool();
    let mut identities = BTreeSet::new();
    let (mut faces, mut tokens, mut markers, mut excluded) = (0, 0, 0, 0);
    for line in include_str!("../fixtures/tla-allocation.jsonl").lines() {
        let row: Value = serde_json::from_str(line).unwrap();
        let name = row["face_name"].as_str().unwrap();
        match row["kind"].as_str().unwrap() {
            "card_face" => {
                faces += 1;
                identities.insert(row["oracle_id"].as_str().unwrap().to_owned());
                let id = catalog
                    .definition_id(name)
                    .unwrap_or_else(|| panic!("undefined allocated face {name}"));
                let entry = pool
                    .definitions
                    .iter()
                    .find(|row| row.card_def_id == id)
                    .unwrap();
                assert_eq!(
                    entry.eligibility == Eligibility::Eligible,
                    row["face_index"] == 0,
                    "{name}"
                );
            }
            "token_template" if row["in_tla_closure"] == true => {
                tokens += 1;
                // Several tokens share a name (`token.flying_spirit` is also a
                // Spirit Token), so the allocation binds each template by key.
                let key = *TLA_TOKEN_KEYS
                    .iter()
                    .find_map(|(face, key)| (*face == name).then_some(key))
                    .unwrap_or_else(|| panic!("no key bound for allocated token {name}"));
                let id = catalog
                    .token_id(key)
                    .unwrap_or_else(|| panic!("undefined allocated token {key}"));
                let token = catalog.definition(id).unwrap();
                assert_eq!(
                    token.kind,
                    managym_state::game_object::ObjectKind::Token,
                    "{key}"
                );
                assert!(
                    token.name == name || token.name == format!("{name} Token"),
                    "{key} is named {}, not {name}",
                    token.name
                );
                for producer in row["producers"].as_array().unwrap() {
                    let producer = producer.as_str().unwrap();
                    let front = producer.split(" // ").next().unwrap();
                    let definition = catalog_definition(front)
                        .unwrap_or_else(|| panic!("undefined producer {producer}"));
                    let text = serde_json::to_string(&(
                        &definition.printed,
                        definition.back_face.as_deref(),
                    ))
                    .unwrap();
                    assert!(
                        text.contains(&format!("\"{key}\"")),
                        "{producer} does not create {key}"
                    );
                }
            }
            "copy_marker" => {
                markers += 1;
                assert_eq!(name, "Copy");
                assert!(catalog.definition_id(name).is_none());
            }
            "token_template" => {
                excluded += 1;
                assert_eq!(name, "Treasure");
                assert!(row["planned_pr"].is_null());
                assert_eq!(row["in_tla_closure"], false);
            }
            kind => panic!("unreviewed allocation kind {kind}"),
        }
    }
    assert_eq!(
        (identities.len(), faces, tokens, markers, excluded),
        (286, 294, 9, 1, 1)
    );
}

/// Every subtype a definition, token or modification names, as JSON strings
/// under the fields that hold subtypes.
fn named_subtypes(value: &Value, key: Option<&str>, found: &mut Vec<String>) {
    const SUBTYPE_FIELDS: [&str; 6] = [
        "subtypes",
        "creature_types",
        "subtypes_any",
        "subtype",
        "AddSubtypes",
        "SetCreatureTypes",
    ];
    match value {
        Value::String(name) if key.is_some_and(|k| SUBTYPE_FIELDS.contains(&k)) => {
            found.push(name.clone())
        }
        Value::Array(items) => {
            for item in items {
                named_subtypes(item, key, found);
            }
        }
        Value::Object(fields) => {
            for (field, item) in fields {
                named_subtypes(item, Some(field), found);
            }
        }
        _ => {}
    }
}

/// An empty predicate bypasses the unconditional restrictions reported to
/// eligibility and Academy.
#[test]
fn every_block_restriction_has_a_nonempty_predicate() {
    use managym::state::card::BlockRestriction;
    struct Check<'a> {
        name: &'a str,
        scanned: usize,
    }
    impl Visitor for Check<'_> {
        fn node(&mut self, node: &dyn std::any::Any) {
            if let Some(rule) = node.downcast_ref::<BlockRestriction>() {
                let (BlockRestriction::CantBlock(predicate)
                | BlockRestriction::CantBeBlockedBy(predicate)) = rule;
                assert_ne!(
                    predicate,
                    &CardPredicate::default(),
                    "{}: {rule:?}",
                    self.name
                );
                self.scanned += 1;
            }
        }
    }
    let mut check = Check {
        name: "",
        scanned: 0,
    };
    for definition in authored_definitions() {
        check.name = &definition.name;
        definition.walk(&mut check);
    }
    assert!(
        check.scanned >= 3,
        "the scan reaches the catalog's block restrictions"
    );
}

/// CR 205.3: the shared subtype table classifies every subtype the catalog
/// names, so no rule infers a creature type from an unlisted name.
#[test]
fn every_authored_subtype_has_a_category() {
    let mut found = Vec::new();
    for definition in authored_definitions() {
        let value = serde_json::to_value(definition).expect("definitions serialize");
        named_subtypes(&value, None, &mut found);
    }
    found.sort();
    found.dedup();
    assert!(found.len() > 50, "the scan reaches the catalog's subtypes");
    let missing: Vec<_> = found
        .iter()
        .filter(|name| subtype_category(name).is_none())
        .collect();
    assert!(missing.is_empty(), "unclassified subtypes: {missing:?}");
}

/// Inspect nested grants, alternate faces and dynamically installed programs
/// through the same serialized tree as the binding audit.
fn unsupported_cost_modifications(definition: &PrintedCharacteristics) -> Vec<String> {
    fn supported(modifier: &Value, own_ability: bool) -> bool {
        let subject = &modifier["subject"];
        // ThisDisguise is priced when turning the card face up (CR 702.168a).
        let own = subject == "This" || subject == "ThisDisguise";
        // Plotting (CR 702.170a) and unlocking (CR 709.5e) are priced by generic
        // reductions and taxes.
        let special_action = subject == "Plot" || subject == "Unlock";
        let spells = subject.get("Spells").is_some();
        let activated = subject.get("Activated").or(subject.get("ThisActivated"));
        let equip = activated.is_some_and(|subject| subject["ability"] == "Equip");
        let target = modifier.get("target");
        let matching = target.is_some_and(|target| target.get("Matching").is_some());
        let change = &modifier["change"];

        if (own && modifier.get("who").is_some()) || (own_ability && !own) {
            return false;
        }
        if let Some(reduce) = change.get("Reduce") {
            let generic = reduce["amount"].get("Generic").is_some();
            let floor = reduce.get("minimum_mana").is_some();
            return match (own, spells, activated.is_some(), target) {
                (false, false, false, None) if special_action => generic,
                (true, _, _, None) | (false, false, true, None) => generic || !floor,
                (false, true, _, None) => !floor,
                (false, true, _, Some(_)) => matching && !floor,
                (true, _, _, Some(_)) => matching && if own_ability { generic } else { !floor },
                (false, false, true, Some(target)) => equip && target == "This" && generic,
                _ => false,
            };
        }
        if let Some(increase) = change.get("Increase") {
            // A tax on a target is the spell's own, earned once.
            let targeted = own
                && matching
                && increase.get("Generic").is_some()
                && target.is_some_and(|target| target["Matching"].get("per").is_none());
            // Strive: the spell's own tax repeats per target beyond the first.
            let beyond_first = own && target.is_some_and(|target| target == "BeyondFirst");
            return !own_ability
                && (targeted
                    || beyond_first
                    || (target.is_none()
                        && (own || special_action || spells || activated.is_some())));
        }
        // An additional life cost on spells that target the source (CR 118.8).
        if change.get("IncreaseLife").is_some() {
            return !own_ability && spells && target.is_some_and(|target| target == "This");
        }
        target.is_none()
            && !own_ability
            && ((change.get("Loyalty").is_some() && activated.is_some() && !equip)
                || (equip
                    && change.get("Alternative").is_some_and(|mana| {
                        // The catalog uses one distinct alternative, a complete waiver.
                        mana["mana_value"] == 0 && mana.get("x").is_none()
                    })))
    }

    fn visit(value: &Value, path: &str, invalid: &mut Vec<String>) {
        if let Some(fields) = value.as_object() {
            for (key, child) in fields {
                let child_path = format!("{path}/{key}");
                if key == "CostModification" && !supported(child, false) {
                    invalid.push(child_path.clone());
                }
                if key == "cost_modifications" {
                    for (index, modifier) in child.as_array().unwrap().iter().enumerate() {
                        if !supported(modifier, true) {
                            invalid.push(format!("{child_path}/{index}"));
                        }
                    }
                }
                visit(child, &child_path, invalid);
            }
        } else if let Some(items) = value.as_array() {
            for (index, child) in items.iter().enumerate() {
                visit(child, &format!("{path}/{index}"), invalid);
            }
        }
    }

    let mut invalid = Vec::new();
    visit(&serde_json::to_value(definition).unwrap(), "", &mut invalid);
    invalid
}

#[test]
fn every_authored_cost_modification_is_priced() {
    let check = |definition: &PrintedCharacteristics| {
        let invalid = unsupported_cost_modifications(definition);
        assert!(invalid.is_empty(), "{}: {invalid:?}", definition.name);
    };
    authored_definitions().for_each(check);
    for meld in (managym_card_sets().meld_results)() {
        check(&meld.printed);
    }
}

#[test]
fn cost_modification_builder_preserves_serialized_defaults_and_restrictions() {
    use managym::state::cost_modification::CostTarget;
    use serde_json::{json, to_value};

    let modifier = CostModification::reduce(CostSubject::This, 1);
    let change = json!({"Reduce": {"amount": {"Generic": {"Fixed": 1}}}});
    assert_eq!(
        to_value(&modifier).unwrap(),
        json!({"subject": "This", "change": change}),
    );

    let static_ability = StaticAbility::from(
        modifier
            .who(Actor::Opponent)
            .when(Condition::YourTurn)
            .if_targets(CostTarget::This),
    );
    assert_eq!(
        to_value(static_ability).unwrap(),
        json!({
            "CostModification": {
                "subject": "This",
                "who": "Opponent",
                "target": "This",
                "condition": "YourTurn",
                "change": change,
            },
        }),
    );
}

#[test]
fn rejects_cost_modification_at_the_wrong_pricing_stage() {
    use managym::state::{card::ActivatedAbilityDefinition, cost_modification::CostTarget};

    let definition = PrintedCharacteristics {
        statics: vec![CostModification::increase(CostSubject::This, 1)
            .if_targets(CostTarget::Matching {
                whose: Default::default(),
                predicate: CardPredicate::creature(),
                // A target tax is earned once, never per counter.
                per: Some(managym::state::ability::ObjectProperty::Counters(
                    managym::state::permanent::CounterKind::PlusOnePlusOne,
                )),
            })
            .into()],
        activated_abilities: vec![ActivatedAbilityDefinition {
            cost_modifications: vec![CostModification::reduce(
                CostSubject::activated(CardPredicate::default()),
                1,
            )]
            .into_boxed_slice(),
            ..Default::default()
        }],
        ..Default::default()
    };
    assert_eq!(
        unsupported_cost_modifications(&definition),
        [
            "/activated_abilities/0/cost_modifications/0",
            "/statics/0/CostModification"
        ]
    );
}

#[test]
fn own_player_zone_selectors_must_use_the_frame_free_variants() {
    use managym::state::ability::PlayerSelector;

    let from = |from| Effect::SelectObjects {
        may: false,
        distinct_names: false,
        distinct_powers: false,
        random: false,
        from,
        predicate: Box::new(CardPredicate::default()),
        max_total_mana_value: None,
        slots: Vec::new(),
        max_mana_value: None,
        exact_mana_value: None,
        min: 0,
        max: 1.into(),
        effects: vec![],
        if_declined: vec![],
        slot_per_color: false,
    };
    let reject = |selector, clauses: &[TargetRequirement], fragment: &str| {
        let mut audit = TargetAudit::default();
        let program: Vec<_> = clauses
            .iter()
            .cloned()
            .map(Effect::declare_target)
            .chain([from(selector)])
            .collect();
        audit.program(&program, "/x");
        assert!(
            audit.findings.iter().any(|f| f.contains(fragment)),
            "{fragment}: {:?}",
            audit.findings
        );
    };
    reject(
        ObjectSelector::ZoneOf {
            player: PlayerSelector::You,
            zone: ZoneType::Hand,
        },
        &[],
        "own zone must use Zone",
    );
    reject(
        ObjectSelector::LibraryTopOf {
            player: PlayerSelector::You,
            count: Box::new(1.into()),
        },
        &[],
        "own library top must use LibraryTop",
    );
    reject(
        ObjectSelector::ZoneOf {
            player: PlayerSelector::TargetClause(0),
            zone: ZoneType::Hand,
        },
        &[],
        "target clause index is out of bounds",
    );
}

#[test]
fn a_target_spec_is_declared_once_on_its_first_reader() {
    use managym::state::ability::{
        BoundController, DelayedExpiry, DelayedFrequency, PlayerSelector, TargetSpec,
    };
    let creature = TargetSpec::creature;
    let declare = || ObjectSelector::target(creature());
    let it = || ObjectSelector::Target(None);
    let if_matches = |then| Effect::If {
        condition: Box::new(Condition::target_matches(CardPredicate::creature())),
        then,
        otherwise: vec![],
    };
    let players_creatures = || {
        Effect::destroy(ObjectSelector::each_controlled_by(
            BoundController::TargetPlayer,
            CardPredicate::creature(),
        ))
    };
    let lose_life = |player| Effect::LoseLife {
        player: PlayerSelector::target(player),
        amount: 1.into(),
    };
    let accepted = [
        vec![Effect::destroy(declare()), Effect::tap(it())],
        vec![
            Effect::declare_target(TargetRequirement::one(creature())),
            if_matches(vec![Effect::destroy(it())]),
        ],
        // A delayed trigger declares its own target.
        vec![Effect::CreateDelayedTrigger {
            intervening_if: None,
            x: None,
            event: DelayedEvent::Whenever(Box::new(TriggerCondition::beginning_of(
                TurnStep::End,
                Actor::AnyPlayer,
            ))),
            frequency: DelayedFrequency::Once,
            expiry: DelayedExpiry::ThisTurn,
            remember: Some(declare()),
            program: vec![Effect::destroy(declare())].into(),
        }],
        vec![players_creatures(), players_creatures()],
        vec![lose_life(TargetSpec::player()), players_creatures()],
    ];
    for program in accepted {
        let mut audit = TargetAudit::default();
        audit.program(&program, "/x");
        assert!(audit.findings.is_empty(), "{:?}", audit.findings);
    }
    let rejected = [
        (
            vec![Effect::destroy(declare()), Effect::tap(declare())],
            "only the first target reader declares the spec",
        ),
        (
            vec![Effect::destroy(it()), Effect::tap(declare())],
            "the first target reader must declare the spec",
        ),
        (
            vec![if_matches(vec![Effect::destroy(declare())])],
            "the first target reader must declare the spec",
        ),
        (
            vec![Effect::destroy(it())],
            "target read without a targeting clause",
        ),
        (
            vec![Effect::destroy(ObjectSelector::target(
                TargetSpec::default(),
            ))],
            "the declared spec admits nothing",
        ),
        (
            vec![Effect::TargetClause {
                requirement: Box::new(TargetRequirement::one(creature())),
                effects: vec![Effect::destroy(declare())],
            }],
            "a selector declares a spec beside TargetClause",
        ),
        (
            vec![Effect::destroy(declare()), players_creatures()],
            "TargetPlayer needs a declared player",
        ),
        (
            vec![players_creatures(), lose_life(TargetSpec::player())],
            "the first target reader must declare the spec",
        ),
    ];
    for (program, message) in rejected {
        let mut audit = TargetAudit::default();
        audit.program(&program, "/x");
        assert!(
            audit.findings.iter().any(|f| f.ends_with(message)),
            "{message}: {:?}",
            audit.findings
        );
    }
}

/// A card's own entry, graveyard and transform replacements are read straight
/// from the definition, so a condition around one would hide it.
#[test]
fn conditional_replacements_wrap_only_ambient_ones() {
    for card in authored_definitions() {
        for effect in &card.replacement_effects {
            if let ReplacementEffect::ActiveIf { effect, .. } = effect {
                assert!(
                    matches!(
                        **effect,
                        ReplacementEffect::ModifyDamage { .. }
                            | ReplacementEffect::ModifyCounters { .. }
                            | ReplacementEffect::Skip { .. }
                            | ReplacementEffect::EntersAttacking { .. }
                            | ReplacementEffect::DrawInstead { .. }
                            | ReplacementEffect::ModifyDraw { .. }
                            | ReplacementEffect::ModifyLifeLoss { .. }
                            | ReplacementEffect::ReplaceTokenCreation { .. }
                            | ReplacementEffect::AddTokens { .. }
                    ),
                    "{}: no reader unwraps ActiveIf around {effect:?}",
                    card.name
                );
            }
        }
    }
}

/// Where the engine reads a `Modes` header, which decides the fields it honors.
#[derive(Clone, Copy, PartialEq)]
enum ModesReader {
    /// A modal spell (`spell_mode_selection`).
    Spell,
    /// A modal trigger (`trigger_mode_selection`).
    Trigger,
    Activated,
}

fn names_a_hand(selector: &ObjectSelector) -> bool {
    match selector {
        ObjectSelector::Zone(ZoneType::Hand)
        | ObjectSelector::ZoneOf {
            zone: ZoneType::Hand,
            ..
        } => true,
        ObjectSelector::Matching { of, .. } => names_a_hand(of),
        _ => false,
    }
}

/// The instructions a selection from a hand runs over what was chosen, or
/// none for any other node.
fn hand_selection(effect: &Effect) -> Option<(&[Effect], &[Effect])> {
    match effect {
        Effect::SelectObjects {
            from,
            effects,
            if_declined,
            ..
        } if names_a_hand(from) => Some((effects, if_declined)),
        Effect::EachPlayerChooses { from, effects, .. } if names_a_hand(from) => {
            Some((effects, &[]))
        }
        _ => None,
    }
}

/// CR 701.9a — a card leaving a hand for a graveyard is discarded, and the
/// discard verbs say so to every reader of the program. `DiscardCards` binds
/// `CardsThisWay` and leaves `Moved` as it was.
#[derive(Default)]
struct ChosenFromHand {
    discarded: bool,
    moves_chosen_to_graveyard: bool,
    reads_stale_moved: bool,
}

impl Visitor for ChosenFromHand {
    fn node(&mut self, node: &dyn Any) {
        match node.downcast_ref::<Effect>() {
            Some(Effect::DiscardCards { .. }) => self.discarded = true,
            Some(Effect::Move { what, to, .. }) => {
                self.discarded = false;
                self.moves_chosen_to_graveyard |= *to == ZoneType::Graveyard
                    && matches!(what, ObjectSelector::Selected | ObjectSelector::Unselected);
            }
            Some(Effect::Sacrifice { .. }) => self.discarded = false,
            _ => {}
        }
        let reads_moved = matches!(node.downcast_ref::<Condition>(), Some(Condition::Moved))
            || matches!(
                node.downcast_ref::<ObjectSelector>(),
                Some(ObjectSelector::Moved)
            );
        self.reads_stale_moved |= self.discarded && reads_moved;
    }
}

/// Authored fields the engine accepts and then ignores. A typed node is keyed
/// by its address; the walk visits an owner before what it owns.
#[derive(Default)]
struct SilentFields {
    modes: HashMap<*const Modes, ModesReader>,
    findings: Vec<String>,
}

impl SilentFields {
    fn modes(&mut self, rule: &Modes) {
        let reader = self.modes.get(&std::ptr::from_ref(rule)).copied();
        let spell = reader == Some(ModesReader::Spell);
        let trigger = reader == Some(ModesReader::Trigger);
        let activated = reader == Some(ModesReader::Activated);
        // Each field that is set, and whether this position's reader honors it.
        let fields = [
            ("min", rule.min != 0, spell || trigger || activated),
            ("up_to", rule.up_to.is_some(), spell || trigger || activated),
            ("unchosen", rule.unchosen, trigger || activated),
            (
                "unchosen_this_turn",
                rule.unchosen_this_turn,
                trigger || activated,
            ),
            ("when_kicked", rule.when_kicked.is_some(), spell),
            ("costs", !rule.costs.is_empty(), spell || activated),
            ("escalate", rule.escalate.is_some(), spell),
            ("pawprint_budget", rule.pawprint_budget.is_some(), spell),
            ("pawprints", !rule.pawprints.is_empty(), spell),
        ];
        for (field, set, honored) in fields {
            if set && !honored {
                self.findings.push(format!("ignored Modes.{field}"));
            }
        }
        // CR 700.2i: a budget and one positive weight per bullet, and no other count rule.
        let paired = rule.pawprint_budget.is_some() == !rule.pawprints.is_empty();
        if !paired
            || rule.pawprint_budget == Some(0)
            || (!rule.pawprints.is_empty()
                && (rule.pawprints.len() != rule.modes.len() || rule.pawprints.contains(&0)))
        {
            self.findings.push(
                "Modes.pawprint_budget needs one positive Modes.pawprints weight per mode".into(),
            );
        }
        if rule.pawprint_budget.is_some()
            && (rule.up_to.is_some() || !rule.costs.is_empty() || rule.escalate.is_some())
        {
            self.findings
                .push("Modes.pawprint_budget excludes up_to, costs, and escalate".into());
        }
    }

    fn hand_discards(&mut self, effect: &Effect) {
        if let Effect::Move {
            what,
            to: ZoneType::Graveyard,
            ..
        } = effect
        {
            if names_a_hand(what) {
                self.findings.push("Move spells a hand discard".into());
            }
        }
        let Some((effects, if_declined)) = hand_selection(effect) else {
            return;
        };
        for branch in [effects, if_declined] {
            let mut chosen = ChosenFromHand::default();
            for effect in branch {
                effect.walk(&mut chosen);
            }
            if chosen.moves_chosen_to_graveyard {
                self.findings.push("Move spells a hand discard".into());
            }
            if chosen.reads_stale_moved {
                self.findings.push("Moved never names a discard".into());
            }
        }
    }
}

impl Visitor for SilentFields {
    fn node(&mut self, node: &dyn Any) {
        if let Some(ReplacementEffect::Skip {
            what,
            optional,
            then,
            ..
        }) = node.downcast_ref::<ReplacementEffect>()
        {
            use managym::state::card::Skipped;
            if (*optional || !then.is_empty())
                && !matches!(what, Skipped::Turn | Skipped::ExtraTurn)
            {
                self.findings.push(format!(
                    "only turn skips support optional or then, found {what:?}"
                ));
            }
        }
        if let Some(effect) = node.downcast_ref::<Effect>() {
            self.hand_discards(effect);
        }
        if let Some(face) = node.downcast_ref::<PrintedCharacteristics>() {
            if let Some(rule) = face.spell_modes() {
                self.modes.insert(rule, ModesReader::Spell);
            }
        } else if let Some(ability) = node.downcast_ref::<ActivatedAbilityDefinition>() {
            if let Some(rule) = ability.effects.modes() {
                self.modes.insert(rule, ModesReader::Activated);
            }
        } else if let Some(program) = node.downcast_ref::<Program>() {
            if let Program::Modes(rule) = program {
                // A face's own program was already recorded as a spell's.
                self.modes
                    .entry(rule.as_ref())
                    .or_insert(ModesReader::Trigger);
            }
        } else if let Some(rule) = node.downcast_ref::<Modes>() {
            self.modes(rule);
        } else if let Some(Effect::Move {
            under: Some(EntersUnder::Player(PlayerSelector::You)),
            ..
        }) = node.downcast_ref::<Effect>()
        {
            // A second spelling of an absent `under`.
            self.findings.push("Move.under names the default".into());
        } else if let Some(printed) = node.downcast_ref::<StaticContinuous>() {
            for modification in &printed.modifications {
                if !modification_has_layer(modification) {
                    self.findings
                        .push(format!("no layer applies {modification:?}"));
                }
            }
            // CR 604.3a(5).
            if printed.characteristic_defining && printed.condition.is_some() {
                self.findings
                    .push("a characteristic-defining ability has no condition".into());
            }
        }
    }
}

fn silent_fields(definition: &PrintedCharacteristics) -> Vec<String> {
    let mut audit = SilentFields::default();
    definition.walk(&mut audit);
    audit.findings
}

#[test]
fn authored_programs_set_only_fields_the_engine_reads() {
    let findings: Vec<_> = authored_definitions()
        .flat_map(|definition| {
            silent_fields(definition)
                .into_iter()
                .map(|finding| format!("{}: {finding}", definition.name))
        })
        .collect();
    assert!(findings.is_empty(), "{}", findings.join("\n"));
}

#[test]
fn rejects_hand_to_graveyard_move_discards() {
    let found = |effect: Effect| {
        let mut definition = PrintedCharacteristics::default();
        definition.spell_effects = vec![effect].into();
        silent_fields(&definition)
    };
    let from_hand = |effects| {
        Effect::select_cards(
            ObjectSelector::Zone(ZoneType::Hand),
            CardPredicate::default(),
            0,
            EffectValue::Fixed(1),
            effects,
            Vec::new(),
        )
    };
    let bin = |what| Effect::move_to(what, ZoneType::Graveyard);
    let discard = Effect::DiscardCards {
        what: ObjectSelector::Selected,
    };

    for effect in [
        from_hand(vec![bin(ObjectSelector::Selected)]),
        from_hand(vec![Effect::if_you_do(vec![bin(ObjectSelector::Selected)])]),
        bin(ObjectSelector::Zone(ZoneType::Hand)),
    ] {
        assert_eq!(found(effect), ["Move spells a hand discard"]);
    }
    for read in [
        Effect::if_you_do(Vec::new()),
        Effect::draw_cards(ObjectSelector::Moved.count()),
    ] {
        assert_eq!(
            found(from_hand(vec![discard.clone(), read])),
            ["Moved never names a discard"]
        );
    }
    for effect in [
        Effect::may_discard(1, vec![Effect::gain_life(1)]),
        Effect::discard_draw(2, 1),
        Effect::discard_at_random(ObjectSelector::Zone(ZoneType::Hand), 1),
    ] {
        assert_eq!(found(effect), Vec::<String>::new());
    }
}

#[test]
fn rejects_a_move_under_the_default_controller() {
    let mut definition = PrintedCharacteristics::default();
    definition.spell_effects =
        Effect::exile_and_return_transformed(Some(EntersUnder::Player(PlayerSelector::You)), None)
            .into();
    assert_eq!(silent_fields(&definition), ["Move.under names the default"]);
}

#[test]
fn rejects_modification_without_a_layer_and_a_conditional_cda() {
    let mut definition = PrintedCharacteristics::default();
    definition.statics = vec![StaticAbility::Continuous(StaticContinuous {
        scope: StaticScope::This,
        condition: Some(Condition::YourTurn),
        characteristic_defining: true,
        in_zone: None,
        modifications: vec![Modification::CantGainLife],
    })];
    assert_eq!(
        silent_fields(&definition),
        [
            "no layer applies CantGainLife",
            "a characteristic-defining ability has no condition"
        ]
    );
}

#[test]
fn rejects_modes_headers_their_position_ignores() {
    let rule = || Modes {
        modes: vec![Vec::new()],
        unchosen: true,
        costs: vec![ManaCost::default()],
        escalate: Some(Box::new(PaymentCost::Discard)),
        ..Modes::default()
    };
    let mut spell = PrintedCharacteristics::default();
    spell.spell_effects = Program::from(rule());
    assert_eq!(silent_fields(&spell), ["ignored Modes.unchosen"]);

    let mut trigger = PrintedCharacteristics::default();
    trigger.abilities = vec![TriggeredAbility {
        condition: TriggerCondition::Chapter { chapter: 1 },
        intervening_if: None,
        program: Program::from(rule()),
    }];
    assert_eq!(
        silent_fields(&trigger),
        ["ignored Modes.costs", "ignored Modes.escalate"]
    );
    let mut activated = PrintedCharacteristics::default();
    activated
        .activated_abilities
        .push(ActivatedAbilityDefinition {
            effects: Modes {
                when_kicked: Some(managym::state::ability::WhenKicked::ChooseAll),
                ..rule()
            }
            .into(),
            ..Default::default()
        });
    assert_eq!(
        silent_fields(&activated),
        ["ignored Modes.when_kicked", "ignored Modes.escalate"]
    );
}

/// CR 107.3 / 608.2h — a life or counters trigger reads "that much" as
/// `TriggeringAmount`; its `X` is never bound from the event.
#[test]
fn life_and_counter_triggers_read_no_x() {
    struct Triggers<'a> {
        card: &'a str,
        seen: usize,
        reading_x: Vec<String>,
    }
    impl Visitor for Triggers<'_> {
        fn node(&mut self, node: &dyn Any) {
            let Some(TriggeredAbility {
                condition, program, ..
            }) = node.downcast_ref::<TriggeredAbility>()
            else {
                return;
            };
            let mut leaf = condition;
            while let Some(inner) = leaf.inner() {
                leaf = inner;
            }
            if matches!(
                leaf,
                TriggerCondition::GainsLife { .. }
                    | TriggerCondition::LosesLife { .. }
                    | TriggerCondition::PutsCountersOn { .. }
                    | TriggerCondition::NthCounter { .. }
                    | TriggerCondition::Chapter { .. }
                    | TriggerCondition::Trains { .. }
            ) {
                self.seen += 1;
                if program.context_reads().reads(ContextMask::ANNOUNCED_X) {
                    self.reading_x.push(self.card.to_string());
                }
            }
        }
    }
    let mut seen = 0;
    let mut reading_x = Vec::new();
    for definition in authored_definitions() {
        let mut triggers = Triggers {
            card: &definition.name,
            seen: 0,
            reading_x: Vec::new(),
        };
        definition.walk(&mut triggers);
        seen += triggers.seen;
        reading_x.append(&mut triggers.reading_x);
    }
    assert!(seen > 0);
    assert!(reading_x.is_empty(), "{reading_x:?}");
}

const V11_DELAYED_CODES: [(u8, &[&str]); 8] = [
    (3, &["Massacre Girl", "Ruinous Waterbending"]),
    (
        4,
        &[
            "Abuelo, Ancestral Echo",
            "Anzrag's Rampage",
            "Arms Race",
            "Artificer's Dragon",
            "Ashnod's Harvester",
            "Attack-in-the-Box",
            "Avacyn, Angel of Horror",
            "Avenger of the Fallen",
            "Berserk",
            "Biolume Egg",
            "Blastoneuron",
            "Bone-Cairn Butcher",
            "Calamity, Galloping Inferno",
            "Charming Prince",
            "Chrome Dome",
            "Cityscape Leveler",
            "Combat Courier",
            "Conciliator's Duelist",
            "Corpse Dance",
            "D-7 Battle Cruiser",
            "Dalkovan Encampment",
            "Dalkovan Packbeasts",
            "Devastating Onslaught",
            "Dominion Infiltration",
            "Dr. Leonard \"Bones\" McCoy",
            "Dragonback Lancer",
            "Elrond, Moon-Reader",
            "Emperor of Bones",
            "Ennis, Debate Moderator",
            "Erica Ortegas, Plucky Pilot",
            "Esoteric Duplicator",
            "Explosive Getaway",
            "Fire Navy Trebuchet",
            "Fleeting Spirit",
            "Flickerwisp",
            "Getaway Glamer",
            "Ghost of Illyria",
            "Goryo's Vengeance",
            "Gray and Adira, Forever Joined",
            "Hide on the Ceiling",
            "Inalla, Archmage Ritualist",
            "Kiki-Jiki, Mirror Breaker",
            "Koya, Death from Above",
            "Kykar, Zephyr Awakener",
            "L'Rell, Fierce Visionary",
            "Manaform Hellkite",
            "Mask of the Jadecrafter",
            "Meek Attack",
            "Memory Jar",
            "Mimic Vat",
            "Mishra's Research Desk",
            "Molten Duplication",
            "Morningtide's Light",
            "Mystifying Maze",
            "Nightblade Brigade",
            "Niko, Light of Hope",
            "Nine-Lives Familiar",
            "Old Hob, Alleycat Blues",
            "Otherworldly Journey",
            "Parting Gust",
            "Phelia, Exuberant Shepherd",
            "Phyrexian Dragon Engine",
            "Priest of Fell Rites",
            "Push // Pull",
            "Push the Limit",
            "Random Encounter",
            "Reflection of Kiki-Jiki",
            "Reigning Victor",
            "Roll-Roll-Roll-Roll",
            "Roll-Roll-Roll-Roll",
            "Roll-Roll-Roll-Roll",
            "Roll-Roll-Roll-Roll",
            "Rotting Rats",
            "S.H.I.E.L.D. Flying Car",
            "Saheeli, the Sun's Brilliance",
            "Salt Road Skirmish",
            "Salvation Swan",
            "Satya, Aetherflux Genius",
            "Scrapwork Mutt",
            "Shallow Grave",
            "Shock Brigade",
            "Simian Simulacrum",
            "Skyskipper Duo",
            "Sneak Attack",
            "Splinter Twin",
            "Stadium Headliner",
            "Stormsplitter",
            "Systems Override",
            "Tasha Yar, Out of Time",
            "Teferi, Hero of Dominaria",
            "Test of Priorities",
            "The Eternal Wanderer",
            "The Fire Crystal",
            "The Jolly Balloon Man",
            "Through the Breach",
            "Touch the Spirit Realm",
            "Twining Twins",
            "Unexpected Request",
            "Venerated Stormsinger",
            "Vindictive Triumph",
            "Voice of Victory",
            "War Effort",
            "Wiccan, Rising Magician",
            "Yorion, Sky Nomad",
            "Zurgo's Vanguard",
            "Zurgo, Thunder's Decree",
        ],
    ),
    (
        5,
        &[
            "Codie, Vociferous Codex",
            "Cursed Recording",
            "Ether",
            "Flamehold Grappler",
            "Gadwick's First Duel",
            "Glimpse of Nature",
            "Jace Reawakened",
            "Jeong Jeong, the Deserter",
            "Loki Laufeyson",
            "Pigment Wrangler",
            "Rediscover the Way",
            "Rimefire Torque",
            "Sea Gate Stormcaller",
            "Sea Gate Stormcaller",
            "Season of the Bold",
            "Showdown of the Skalds",
            "Showdown of the Skalds",
            "Summon: Brynhildr",
            "Summon: Brynhildr",
            "Summon: Fenrir",
            "Summon: G.F. Cerberus",
            "Summon: G.F. Cerberus",
            "Summon: Good King Mog XII",
            "Summon: Good King Mog XII",
            "Sword of Wealth and Power",
            "Teach by Example",
            "The Clone Saga",
            "The Mirari Conjecture",
            "Twinferno",
            "Vivien, Monsters' Advocate",
            "Way of the Cryomancer",
        ],
    ),
    (
        6,
        &[
            "Aang, at the Crossroads",
            "Archangel Avacyn",
            "Firion, Wild Rose Warrior",
            "The Eagles Are Coming!",
            "Urza's Bauble",
        ],
    ),
    (
        7,
        &[
            "Alchemist's Gambit",
            "Coalstoke Gearhulk",
            "Come Back Wrong",
            "Dragonhawk, Fate's Tempest",
            "Esper Terra",
            "Esper Terra",
            "Esper Terra",
            "Foggy Swamp Visions",
            "Harried Dronesmith",
            "Mardu Siegebreaker",
            "Necropotence",
            "The Eternal Wanderer",
            "Will Riker, First in the Field",
        ],
    ),
    (
        8,
        &[
            "All-Out Assault",
            "Animate Dead",
            "Captain Howler, Sea Scourge",
            "Casey Jones, Vigilante",
            "Dalkovan Encampment",
            "Don't Move",
            "Dorothea's Retribution",
            "Dorothea, Vengeful Victim",
            "Feral Encounter",
            "Flitterwing Nuisance",
            "Flitterwing Nuisance",
            "Forth Eorlingas!",
            "Fortune, Loyal Steed",
            "Full Throttle",
            "Garruk, Curse Breaker",
            "Geist of Saint Traft",
            "Gnawing Crescendo",
            "Great Train Heist",
            "Hunter's Insight",
            "Jace, Reality Sculptor",
            "Kari Zev, Skyship Raider",
            "Kavaron Harrier",
            "Long River Lurker",
            "Lyra, Tolarian Archangel",
            "Mana Drain",
            "Mana Sculpt",
            "Mistway Spy",
            "Mysterio, Master of Illusion",
            "Necromancy",
            "Okoye, Mighty and Adored",
            "Pit Automaton",
            "Roads Go Ever, Ever On",
            "Stolen Uniform",
            "Summon: Leviathan",
            "Summon: Leviathan",
            "Tamiyo, Seasoned Scholar",
            "The Clone Saga",
            "The Inner Light",
            "The Last Ronin",
            "The Naked Time",
            "The Ring",
            "The Wrath of Khan",
            "Thunder of Unity",
            "Thunder of Unity",
            "Wall of Tears",
            "Waltz of Rage",
        ],
    ),
    (9, &["Pyre Rhymer"]),
    (11, &["High Tide"]),
];

/// Frozen v11 policy inputs number a waiting delayed trigger's event. Every
/// card whose watcher was a dedicated event before they all became trigger
/// conditions keeps its number. New generic watchers, including The Ring, use code 8.
#[test]
fn migrated_delayed_triggers_keep_their_v11_codes() {
    struct Watchers(Vec<u8>);
    impl Visitor for Watchers {
        fn node(&mut self, node: &dyn Any) {
            if let Some(Effect::CreateDelayedTrigger {
                event: DelayedEvent::Whenever(condition),
                ..
            }) = node.downcast_ref::<Effect>()
            {
                let event = DelayedTriggerEvent::Whenever(condition.clone());
                self.0.push(delayed_event_code(&event));
            }
        }
    }
    let mut by_code = BTreeMap::<u8, Vec<String>>::new();
    for definition in authored_definitions() {
        let mut watchers = Watchers(Vec::new());
        definition.walk(&mut watchers);
        for code in watchers.0 {
            by_code
                .entry(code)
                .or_default()
                .push(definition.name.to_string());
        }
    }
    for names in by_code.values_mut() {
        names.sort();
    }
    let expected = BTreeMap::from(
        V11_DELAYED_CODES
            .map(|(code, names)| (code, names.iter().map(|n| n.to_string()).collect())),
    );
    assert_eq!(by_code, expected);
}

/// CR 305.6: a land type carries its mana ability. The catalog authors it, so
/// a typed land without one taps for nothing.
#[test]
fn every_land_with_a_basic_land_type_has_a_mana_ability() {
    let silent: Vec<_> = authored_definitions()
        .filter(|card| {
            card.types.is_land()
                && card
                    .subtypes
                    .iter()
                    .any(|subtype| is_basic_land_type(subtype))
                && card.mana_abilities.is_empty()
                && !card
                    .activated_abilities
                    .iter()
                    .any(|ability| ability.is_mana_ability())
        })
        .map(|card| &card.name)
        .collect();
    assert!(silent.is_empty(), "{silent:?}");
}

#[test]
fn any_zone_restrictions_target_activations_of_matching_sources() {
    use managym::state::ability::Whose;
    let supported = |rule: &StaticRestriction| {
        !rule.any_zone
            || (matches!(
                rule.kind,
                Restriction::CantActivateAbilities | Restriction::CantActivateNonmanaAbilities
            ) && rule.scope.inclusive_predicate(Whose::ANY).is_some())
    };
    let matching_any = StaticScope::matching(Whose::ANY, Default::default(), false);
    assert!(supported(&StaticRestriction {
        any_zone: true,
        scope: matching_any.clone(),
        kind: Restriction::CantActivateAbilities,
        unless: None,
    }));
    assert!(!supported(&StaticRestriction {
        any_zone: true,
        scope: matching_any,
        kind: Restriction::DoesntUntap,
        unless: None,
    }));
    assert!(!supported(&StaticRestriction {
        any_zone: true,
        scope: StaticScope::Attached,
        kind: Restriction::CantActivateAbilities,
        unless: None,
    }));
    assert!(!supported(&StaticRestriction {
        any_zone: true,
        scope: StaticScope::Matching {
            whose: Whose::ANY,
            predicate: Default::default(),
            another: true,
        },
        kind: Restriction::CantActivateNonmanaAbilities,
        unless: None,
    }));
    struct Check<'a>(&'a dyn Fn(&StaticRestriction) -> bool);
    impl Visitor for Check<'_> {
        fn node(&mut self, node: &dyn Any) {
            if let Some(rule) = node.downcast_ref::<StaticRestriction>() {
                assert!(self.0(rule), "unsupported cross-zone restriction {rule:?}");
            }
        }
    }
    let mut check = Check(&supported);
    for definition in authored_definitions() {
        definition.walk(&mut check);
    }
}

/// `PlayerHas` rules read their amounts at layer-build time, where only
/// `Fixed` amounts exist (`statics.rs` falls back to 0 otherwise); only
/// `MaxHandSize::SetTo` evaluates its amount when asked (CR 402.2).
#[test]
fn player_has_modifications_carry_only_fixed_amounts() {
    use managym::state::effect::MaxHandSize;
    struct Check;
    impl Visitor for Check {
        fn node(&mut self, node: &dyn Any) {
            let Some(StaticAbility::PlayerHas { modification, .. }) =
                node.downcast_ref::<StaticAbility>()
            else {
                return;
            };
            if matches!(
                **modification,
                Modification::MaxHandSize(MaxHandSize::SetTo(_))
            ) {
                return;
            }
            let dynamic = modification
                .find_amount(|value| (!matches!(value, EffectValue::Fixed(_))).then_some(value));
            assert!(
                dynamic.is_none(),
                "PlayerHas amount {dynamic:?} would read as 0: {modification:?}"
            );
        }
    }
    for definition in authored_definitions() {
        definition.walk(&mut Check);
    }
}

#[test]
fn any_number_costs_have_one_supported_payment_per_face() {
    use managym::state::card::AdditionalCost;
    for face in authored_definitions() {
        let mut seen = false;
        for cost in &face.additional_costs {
            if let AdditionalCost::AnyNumber(payment) = cost {
                assert!(
                    !seen
                        && matches!(
                            payment,
                            PaymentCost::ExileFromHand(_) | PaymentCost::Sacrifice(_)
                        ),
                    "unsupported repeated cost on {}",
                    face.name
                );
                seen = true;
            }
        }
    }
}

#[test]
fn variable_counter_cost_preserves_source_json() {
    use managym_state::authoring::{Authoring, Json, Path};
    let json = Json::parse(r#"{"cost":"RemoveCountersX","kind":"plus_one_plus_one"}"#).unwrap();
    let cost = PaymentCost::from_json(json.clone(), &mut Path::default()).unwrap();
    assert!(matches!(
        cost,
        PaymentCost::RemoveCountersX {
            from: ObjectSelector::This,
            ..
        }
    ));
    assert_eq!(cost.to_json(), json);
}

/// CR 601.2i. Only spell instructions can read the cast-completion capture.
#[test]
fn as_cast_conditions_are_only_in_spell_effects() {
    #[derive(Default)]
    struct AsCast(Vec<Condition>);
    impl Visitor for AsCast {
        fn node(&mut self, node: &dyn Any) {
            if let Some(Condition::AsCast(inner)) = node.downcast_ref() {
                self.0.push((**inner).clone());
            }
        }
    }
    for face in authored_definitions() {
        let mut everywhere = AsCast::default();
        face.walk(&mut everywhere);
        if everywhere.0.is_empty() {
            continue;
        }
        let mut in_spell = AsCast::default();
        face.spell_effects.walk(&mut in_spell);
        assert_eq!(
            everywhere.0.len(),
            in_spell.0.len(),
            "{}: Condition::AsCast outside spell_effects is never judged",
            face.name
        );
    }
}

/// A face's `text_box` is its Oracle text (`conformance_tests` pins it to
/// Scryfall), so these lints compare that one field with the same face's AST.
mod oracle_lints {
    use super::*;
    use managym::state::ability::TargetSpec;

    /// What one face's own AST says, excluding its inset spell.
    #[derive(Default)]
    pub struct Facts {
        /// `applies_when_unpreventable` of every `ModifyDamage`.
        pub(super) unpreventable: Vec<bool>,
        pub(super) replacement: bool,
        pub(super) targets: bool,
        pub(super) self_exclusion: bool,
        pub(super) batch: bool,
    }

    impl Visitor for Facts {
        fn node(&mut self, node: &dyn Any) {
            if let Some(replacement) = node.downcast_ref::<ReplacementEffect>() {
                self.replacement = true;
                if let ReplacementEffect::ModifyDamage { transform, .. } = replacement {
                    self.unpreventable
                        .push(transform.applies_when_unpreventable());
                }
            }
            self.targets |= node.is::<TargetSpec>();
        }
        fn variant(&mut self, ty: &'static str, name: &'static str) {
            match (ty, name) {
                ("BoundController", "TargetPlayer") => self.targets = true,
                ("Modification", "ExileLibraryInsteadOfPayLife") => self.replacement = true,
                ("Except", "This")
                | ("SourceRelation", "Other")
                | ("EntryScope", "Matching")
                | (
                    "TargetRelation",
                    "DistinctFromEarlier" | "OtherThanHost" | "OtherThanTriggering",
                ) => self.self_exclusion = true,
                ("Per", "Batch") => self.batch = true,
                _ => {}
            }
        }
        fn field(&mut self, _owner: &'static str, field: &'static str, value: &dyn Any) {
            self.self_exclusion |= field == "another" && value.downcast_ref() == Some(&true);
        }
    }

    pub fn facts(face: &PrintedCharacteristics) -> Facts {
        let mut own = face.clone();
        own.inset = None;
        let mut facts = Facts::default();
        own.walk(&mut facts);
        facts
    }

    /// Lowercase text lines without reminder text or quoted granted abilities.
    fn lines(text: &str) -> Vec<String> {
        let mut out = String::new();
        let (mut parens, mut quoted) = (0usize, false);
        for ch in text.replace(['’', '‘'], "'").chars() {
            match ch {
                '(' if !quoted => parens += 1,
                ')' if !quoted => parens = parens.saturating_sub(1),
                '"' | '“' | '”' => quoted = !quoted,
                _ if parens == 0 && !quoted => out.extend(ch.to_lowercase()),
                _ => {}
            }
        }
        out.lines()
            .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
            .filter(|line| !line.is_empty())
            .collect()
    }

    fn has_any(text: &str, needles: &[&str]) -> bool {
        needles.iter().any(|needle| text.contains(needle))
    }

    const NON_TARGETING: &[&str] = &[
        "becomes the target",
        "become the target",
        "becomes a target",
        "can't be the target",
        "cannot be the target",
        "that targets",
        "that target",
        "change the target",
        "change a target",
        "new targets",
        "new target",
        "only target",
        "same target",
        "targets only",
        "target only",
        "single target",
        "legal target",
        "could target",
        "target of",
        "targeting",
        "was targeted",
        "is targeted",
        "are targeted",
        "targets a",
        "targets an",
        "targets you",
        "targets one",
        "target opponent's",
    ];

    const INHERENT_TARGETING: &[&str] = &[
        "enchant ",
        "equip",
        "bestow",
        "reconfigure",
        "modular",
        "backup",
        "mentor",
        "earthbend",
        "airbend",
        "support",
        "mutate",
        "fortify",
        "soulbond",
        "haunt",
        "reinforce",
        "scavenge",
        "outlast",
        "bolster",
        "partner with",
        "boast",
        "cleave",
        "overload",
    ];

    /// CR 615.12: replacement clauses about damage, and whether each applies
    /// when damage can't be prevented.
    fn expected_unpreventable(lines: &[String]) -> Vec<bool> {
        let mut expected = Vec::new();
        for line in lines.iter().filter(|line| line.contains("damage")) {
            if let Some(at) = line.find("prevent that damage") {
                let rest = &line[at + "prevent that damage".len()..];
                let sentence = rest.split('.').next().unwrap_or("");
                if sentence.contains("prevented this way") {
                    expected.push(false);
                } else if sentence.contains(" and ") {
                    expected.push(true);
                } else {
                    expected.push(false);
                }
            } else if line.contains("prevented this way") {
                expected.push(false);
            } else if line.contains("prevent") {
                expected.push(false);
            } else if has_any(line, &["would deal", "would be dealt", "double all damage"])
                && has_any(line, &["instead", "double all damage"])
            {
                expected.push(true);
            }
        }
        expected
    }

    fn trigger_phrase(line: &str) -> Option<&str> {
        let starts = ["when ", "whenever ", "at the beginning"];
        starts
            .iter()
            .any(|start| line.starts_with(start))
            .then(|| line.split(',').next().unwrap_or(line))
    }

    const BATCH_VERBS: &[&str] = &[
        " enter",
        " die",
        " leave",
        " sacrifice",
        " attack",
        " discard",
        " become tapped",
        " becomes tapped",
        " become untapped",
        " becomes untapped",
        " put into a graveyard",
        " are put into",
        " deal",
        " dealt",
    ];

    const NOT_BATCHED: &[&str] = &[
        "counter",
        "color",
        "with one or more",
        "targets one or more",
        "exile",
        "library",
    ];

    pub fn check(face: &PrintedCharacteristics) -> Vec<String> {
        check_text(&face.text_box, &facts(face))
    }

    pub fn check_text(text_box: &str, facts: &Facts) -> Vec<String> {
        let lines = lines(text_box);
        let mut failures = Vec::new();

        // Rule 1 (CR 615.12): `applies_when_unpreventable` follows the text.
        let expected = expected_unpreventable(&lines);
        if !expected.is_empty() {
            for actual in &facts.unpreventable {
                if !expected.contains(actual) {
                    failures.push(format!(
                        "damage text expects applies_when_unpreventable in {expected:?}, AST has {actual}"
                    ));
                }
            }
        }

        // Rule 2: "if ... would ... instead" is a replacement, not a trigger.
        if lines.iter().any(|line| {
            line.contains(" would ")
                && line.contains("instead")
                && line.starts_with("if ")
                && !line.contains("prevent")
                && !line.contains("damage")
        }) && !facts.replacement
        {
            failures.push("\"if ... would ... instead\" has no replacement in the AST".into());
        }

        // Rule 3: "target" is a `TargetSpec` and nothing else is.
        let joined = lines.join("\n");
        let mut mentions = joined.clone();
        for idiom in NON_TARGETING {
            mentions = mentions.replace(idiom, "");
        }
        let says_target = mentions.contains("target");
        if says_target && !facts.targets {
            failures.push("text says \"target\" but the AST has no target".into());
        }
        if !joined.contains("target") && !has_any(&joined, INHERENT_TARGETING) && facts.targets {
            failures.push("AST targets but the text never says \"target\"".into());
        }

        // Rule 4: "another"/"other" excludes the source; "one or more" batches.
        let excludes = lines.iter().any(|line| {
            trigger_phrase(line).is_some_and(|phrase| phrase.contains("another"))
                || line.starts_with("other ")
                || has_any(
                    line,
                    &[
                        "another target",
                        "other target",
                        "sacrifice another",
                        "tap another",
                        "exile another",
                    ],
                )
        });
        if excludes && !facts.self_exclusion {
            failures.push("\"another\"/\"other\" has no self-exclusion in the AST".into());
        }
        let batches = lines.iter().any(|line| {
            line.starts_with("whenever ")
                && trigger_phrase(line).is_some_and(|phrase| {
                    phrase.contains("one or more")
                        && has_any(phrase, BATCH_VERBS)
                        && !has_any(phrase, NOT_BATCHED)
                })
        });
        if batches && !facts.batch {
            failures.push("\"one or more\" trigger is not `Per::Batch`".into());
        }
        failures
    }
}

#[test]
fn oracle_text_phrasing_matches_the_ast() {
    let mut seen = 0;
    let mut failures = Vec::new();
    for face in authored_definitions() {
        if face.text_box.trim().is_empty() {
            continue;
        }
        seen += 1;
        for failure in oracle_lints::check(face) {
            failures.push(format!("{}: {failure}", face.name));
        }
    }
    assert!(seen > 5000, "linted only {seen} faces");
    assert!(
        failures.is_empty(),
        "{} failures:\n{}",
        failures.len(),
        failures.join("\n")
    );
}

#[test]
fn oracle_lints_reject_text_that_disagrees_with_the_ast() {
    use oracle_lints::{check_text, Facts};

    let none = Facts::default;
    let targets = || Facts {
        targets: true,
        ..Facts::default()
    };
    let unpreventable = |flag| Facts {
        unpreventable: vec![flag],
        ..Facts::default()
    };

    // Rule 1.
    let prevent = "If a source would deal damage to you, prevent that damage. You gain 1 life.";
    assert!(check_text(prevent, &unpreventable(true)).is_empty());
    assert_eq!(check_text(prevent, &unpreventable(false)).len(), 1);
    let this_way = "Prevent that damage. You gain life equal to the damage prevented this way.";
    assert!(check_text(this_way, &unpreventable(false)).is_empty());
    assert_eq!(check_text(this_way, &unpreventable(true)).len(), 1);
    let double = "If a source would deal damage to a player, it deals double that damage instead.";
    assert_eq!(check_text(double, &unpreventable(false)).len(), 1);

    // Rule 2.
    let instead = "If you would draw a card, exile the top card of your library instead.";
    assert_eq!(check_text(instead, &none()).len(), 1);
    assert!(check_text(
        instead,
        &Facts {
            replacement: true,
            ..none()
        }
    )
    .is_empty());

    // Rule 3, including a granted ability that names a target and keywords
    // that target without saying so.
    assert_eq!(check_text("Destroy target creature.", &none()).len(), 1);
    assert!(check_text("Destroy target creature.", &targets()).is_empty());
    assert_eq!(
        check_text("Choose a creature. Destroy it.", &targets()).len(),
        1
    );
    assert!(check_text("Equip {2}", &targets()).is_empty());
    assert!(check_text(
        "Creatures you control have \"{T}: Tap target creature.\"",
        &none()
    )
    .is_empty());
    assert!(check_text(
        "Whenever a creature becomes the target of a spell, draw a card.",
        &none()
    )
    .is_empty());

    // Rule 4.
    let another = "Whenever another creature you control dies, draw a card.";
    assert_eq!(check_text(another, &none()).len(), 1);
    assert!(check_text(
        another,
        &Facts {
            self_exclusion: true,
            ..none()
        }
    )
    .is_empty());
    let batch = "Whenever one or more creatures you control die, draw a card.";
    assert_eq!(check_text(batch, &none()).len(), 1);
    assert!(check_text(
        batch,
        &Facts {
            batch: true,
            ..none()
        }
    )
    .is_empty());
    assert!(check_text(
        "Whenever you put one or more +1/+1 counters on a creature, draw a card.",
        &none()
    )
    .is_empty());
}

#[test]
fn could_produce_takes_a_mana_type_and_does_not_read_the_cast_move() {
    use managym::state::{authoring::Definition, mana::Color};
    let mut card = catalog_definition("Divination").unwrap().clone();
    let mut each = managym::state::ability::EachSelector::new(ObjectClause::creature());
    each.could_produce = Some(Color::Generic);
    card.printed.spell_effects = vec![Effect::destroy(ObjectSelector::Each(Box::new(each)))].into();
    assert!(card.validate().unwrap_err().contains("could_produce"));

    let dragon = catalog_definition("Obsidian Charmaw").unwrap();
    let StaticAbility::CostModification(discount) = &dragon.printed.statics[0] else {
        panic!("expected Charmaw's discount")
    };
    assert!(!discount.reads_cast_move(ZoneType::Hand));
}
