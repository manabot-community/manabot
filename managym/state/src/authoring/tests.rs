use std::collections::BTreeSet;

use super::*;
use crate::{
    ability::{Effect, Program, TriggeredAbility},
    card::{
        CardDefinition, InsetSpell, PrintedCharacteristics, StaticAbility, StaticContinuous,
        StaticScope,
    },
    catalog_bin::{CatalogBin, Reader},
    permission::PlayCost,
    predicate::CardPredicate,
    walk::{Visitor, Walk},
};

const BOLT: &str = r#"{"effect": "DealDamage", "amount": 3, "what": {"select": "Target", "players": "AnyPlayer", "zones": ["Battlefield"], "card_types_any": ["Creature", "Planeswalker", "Battle"]}}"#;
const COUNTER: &str = r#"{"effect": "Counter", "what": {"select": "Target", "zones": ["Stack"]}}"#;

fn read<T: Authoring>(text: &str) -> T {
    T::from_str(text).unwrap_or_else(|error| panic!("{text}: {error}"))
}

fn rejects<T: Authoring + std::fmt::Debug>(text: &str) -> String {
    T::from_str(text).expect_err(text).to_string()
}

fn binary<T: CatalogBin>(value: &T) -> T {
    let mut bytes = Vec::new();
    1usize.encode(&mut bytes);
    value.encode(&mut bytes);
    let mut rows = Reader::new(bytes.leak()).rows::<T>();
    rows.pop().expect("one row")
}

fn card(body: &str) -> CardDefinition {
    read(&format!(
        r#"{{"key": "tst.card", "scryfall_id": "00000000-0000-0000-0000-000000000000", "name": "Card", {body}}}"#
    ))
}

#[test]
fn effects_have_one_flat_shape() {
    for text in [BOLT, COUNTER] {
        let effect: Effect = read(text);
        assert_eq!(effect.to_json().to_string(), text);
        assert_eq!(binary(&effect), effect);
    }
}

#[test]
fn predicate_damage_and_alternatives_survive_authoring_and_catalog_bytes() {
    let text = r#"{"any_of": [{"card_types_any": ["Land"]}, {"dealt_damage_this_turn": true}], "none_of": [{"has_dealt_damage_this_turn": true}]}"#;
    let compiled: CardPredicate = read(text);
    assert_eq!(binary(&compiled).to_json().to_string(), text);
}

#[test]
fn subtype_predicates_keep_authored_order_and_spelling_across_the_catalog() {
    let text = r#"{"subtypes_any": ["Time Lord", "Angel", "Time Lord"], "subtype": "Wizard"}"#;
    let predicate: CardPredicate = read(text);
    let decoded = binary(&predicate);
    assert_eq!(decoded.to_json().to_string(), text);
    assert!(decoded.matches_subtypes(&["Wizard".into(), "Angel".into()], false));
    assert!(!decoded.matches_subtypes(&["Angel".into()], false));
    assert!(decoded.matches_subtypes(&[], true));
    assert!(!CardPredicate::subtype("Equipment").matches_subtypes(&[], true));
}

#[test]
fn a_card_survives_json_and_the_catalog_unchanged() {
    let card = card(&format!(
        r#""mana_cost": "{{X}}{{2}}{{W/U}}{{2/R}}{{G/P}}{{R}}", "types": ["Creature"], "subtypes": ["Wizard"], "power": 0, "toughness": 3, "keywords": ["flying", "first_strike"], "spell_effects": [{BOLT}, {COUNTER}], "abilities": [{{"Triggered": {{"condition": {{"when": "Trains", "subject": "This"}}, "program": [{COUNTER}]}}}}], "inset": {{"Adventure": {{"name": "Side", "mana_cost": "{{0}}", "types": ["Instant"]}}}}, "back_face": {{"name": "Back", "types": ["Land"]}}"#
    ));
    card.validate().unwrap();
    assert!(matches!(
        &card.printed.abilities[0],
        TriggeredAbility {
            program: Program::Effects(effects),
            ..
        } if effects.len() == 1
    ));
    assert!(matches!(card.printed.inset, Some(InsetSpell::Adventure(_))));

    let written = card.to_json().pretty();
    assert_eq!(read::<CardDefinition>(&written), card, "{written}");
    assert_eq!(binary(&card), card);

    let authored = Authored {
        notes: vec!["CR 702.1".to_string()],
        definition: card,
    };
    assert_eq!(
        read::<Authored<CardDefinition>>(&authored.to_json().pretty()),
        authored
    );
}

#[test]
fn a_variant_holding_nothing_is_its_name() {
    for cost in [
        PlayCost::Sneak(None),
        PlayCost::Sneak(Some(ManaCost::parse("{1}"))),
    ] {
        let text = cost.to_json().to_string();
        assert_eq!(read::<PlayCost>(&text), cost);
        assert_eq!(binary(&cost), cost);
    }
    assert_eq!(PlayCost::Sneak(None).to_json().to_string(), r#""Sneak""#);
}

#[test]
fn defaults_are_omitted_and_read_back() {
    assert_eq!(read::<CardPredicate>("{}"), CardPredicate::default());
    assert_eq!(CardPredicate::default().to_json().to_string(), "{}");
    let creatures = r#"{"card_type": "Creature"}"#;
    assert_eq!(
        read::<CardPredicate>(creatures).to_json().to_string(),
        creatures
    );
}

#[test]
fn chosen_subtype_spending_requires_a_bindable_predicate_and_output() {
    let validate = |effect: &str| {
        card(&format!(
            r#""types": ["Instant"], "spell_effects": [{effect}]"#
        ))
        .validate()
    };
    let chosen = r#"{"Only":[{"Spell":{"source_relation":"ChosenSubtype"}}]}"#;
    let output = |restriction: &str| {
        format!(r#"{{"effect":"AddOneColorManaValue","amount":1,"restriction":{restriction}}}"#)
    };
    validate(&output(chosen)).unwrap();
    for effect in [
        r#"{"effect":"AddMana","mana":{"mana":"","classes":[[{"restriction":CHOICE},"{C}"]]}}"#,
        r#"{"effect":"AddManaCombination","amount":1,"colors":["Blue","Red"],"restriction":CHOICE}"#,
    ] {
        assert_eq!(
            validate(&effect.replace("CHOICE", chosen)).unwrap_err(),
            "ChosenSubtype spending requires AddOneColorManaValue"
        );
    }
    for restriction in [
        r#"{"Only":[{"Spell":{"source_relation":"ChosenSubtype","subtype":"Elf"}}]}"#,
        r#"{"Only":[{"Activated":{"source":{"source_relation":"ChosenSubtype","subtype":"Elf"}}}]}"#,
    ] {
        assert_eq!(
            validate(&output(restriction)).unwrap_err(),
            "ChosenSubtype spending cannot specify subtype"
        );
    }
    let namesake = r#"{"Only":[{"Activated":{"source":{"source_relation":"Namesake"}}}]}"#;
    assert!(validate(&output(namesake))
        .unwrap_err()
        .contains("activation spending"));
}

#[test]
fn mana_is_written_one_way() {
    for text in [
        r#""{0}""#,
        r#""{X}{X}{R}""#,
        r#""{15}{W}{W}""#,
        r#""{B/G}{2/W}""#,
    ] {
        let cost: ManaCost = read(text);
        assert_eq!(cost.to_json().to_string(), text);
        assert_eq!(binary(&cost), cost);
    }
    for text in [
        r#""""#,
        r#""R""#,
        r#""{R}{1}""#,
        r#""{0}{R}""#,
        r#""{Q}""#,
        r#""{2/P}""#,
    ] {
        rejects::<ManaCost>(text);
    }
    let mana: Mana = read(r#""{R}{R}""#);
    assert_eq!(mana.to_json().to_string(), r#""{R}{R}""#);
    rejects::<Mana>(r#""{2}""#);
    rejects::<Mana>(r#""{R}{W}""#);
}

#[test]
fn mistakes_are_reported_where_they_are() {
    let unknown = r#"{"name": "A", "spell_effects": [{"effect": "Counter", "what": {"select": "Target", "zone": ["Stack"]}}]}"#;
    assert_eq!(
        rejects::<PrintedCharacteristics>(unknown),
        r#"spell_effects[0].what: unknown field "zone""#
    );
    assert_eq!(
        rejects::<PrintedCharacteristics>(r#"{"name": "A", "name": "B"}"#),
        r#"duplicate field "name""#
    );
    assert_eq!(
        rejects::<Effect>(r#"{"effect": "DealDamage", "amount": 3}"#),
        r#"missing field "what""#
    );
    assert!(rejects::<PrintedCharacteristics>(r#"{"power": null}"#).contains("null"));
    assert!(rejects::<Effect>(r#""Nonsense""#).contains("Nonsense"));
    rejects::<CardPredicate>(r#"{"card_types_any": ["Creature", 3]}"#);
    rejects::<PrintedCharacteristics>(r#"{"keywords": ["flying", "flying"]}"#);
}

#[test]
fn validation_rejects_what_the_shape_allows() {
    let broken = |card: CardDefinition| card.validate().expect_err("invalid");

    let ward = StaticAbility::Ward(crate::ability::PaymentCost::Life(2));
    let mut doubled = card(r#""types": ["Creature"]"#);
    doubled.printed.statics = vec![ward.clone()];
    doubled.printed.abilities = ward.keyword_triggers();
    assert!(broken(doubled).contains("triggers"));

    let mut defining = card(r#""types": ["Creature"]"#);
    defining.printed.statics = vec![StaticAbility::Continuous(StaticContinuous {
        scope: StaticScope::AttackingEnchantedPlayer,
        condition: None,
        characteristic_defining: true,
        in_zone: None,
        modifications: Vec::new(),
    })];
    assert!(broken(defining).contains("characteristic-defining"));

    let mut unnamed = card("\"types\": [\"Land\"]");
    unnamed.printed.name = Default::default();
    assert!(broken(unnamed).contains("name"));

    let mut modal = card(r#""types": ["Land"]"#);
    modal.printed.modal_back = true;
    assert!(broken(modal).contains("back_face"));

    let mut keyed = card(r#""types": ["Land"]"#);
    keyed.key = "no_set";
    assert!(broken(keyed).contains("<set>.<card>"));
}

#[test]
#[should_panic(expected = "ends inside row 0")]
fn a_short_catalog_names_its_row() {
    let mut bytes = Vec::new();
    1usize.encode(&mut bytes);
    Reader::new(bytes.leak()).rows::<BTreeSet<u8>>();
}

#[test]
fn variable_kicker_minimum_requires_an_x_cost_without_replicate() {
    use crate::{card::AdditionalCost, mana::ManaCost};
    let mut spell =
        card(r#""mana_cost":"{1}{U}","x_min":1,"additional_costs":[{"Kicker":{"Mana":"{X}"}}]"#);
    spell.validate().unwrap();
    assert_eq!(binary(&spell), spell);
    spell
        .printed
        .additional_costs
        .push(AdditionalCost::Replicate(ManaCost::parse("{1}")));
    assert!(spell.validate().unwrap_err().contains("x_min"));
    spell.printed.additional_costs.clear();
    assert!(spell.validate().unwrap_err().contains("x_min"));
}

#[derive(Default)]
struct Events(Vec<(&'static str, &'static str)>);
impl Visitor for Events {
    fn field(&mut self, owner: &'static str, field: &'static str, _: &dyn std::any::Any) {
        self.0.push((owner, field));
    }
    fn variant(&mut self, ty: &'static str, variant: &'static str) {
        self.0.push((ty, variant));
    }
}

#[test]
fn triggered_ability_keeps_the_catalog_and_wire_spellings() {
    let text = r#"{"Triggered": {"condition": {"when": "Trains", "subject": "This"}, "intervening_if": "GiftPromised", "program": ["Learn"]}}"#;
    let ability: TriggeredAbility = read(text);
    assert_eq!(ability.to_json().to_string(), text);
    assert_eq!(binary(&ability), ability);
    assert_eq!(
        serde_json::to_value(&ability).unwrap(),
        serde_json::json!({
            "Triggered": {
                "condition": {"Trains": {"subject": "This"}},
                "intervening_if": "GiftPromised",
                "effects": ["Learn"]
            }
        })
    );
    let mut events = Events::default();
    ability.walk(&mut events);
    assert_eq!(events.0[0], ("Ability", "Triggered"));
    assert!(events.0.contains(&("Ability::Triggered", "effects")));
    assert!(events.0.contains(&("Effect", "Learn")));
}

#[test]
fn block_restriction_preserves_bare_self_wire_and_walk() {
    let bare = r#"{"BlockRestriction": {"CantBlock": {"card_type": "Creature"}}}"#;
    let scoped = r#"{"BlockRestriction": {"scope": "Attached", "restriction": {"CantBlock": {"card_type": "Creature"}}}}"#;
    for text in [bare, scoped] {
        let ability: StaticAbility = read(text);
        assert_eq!(ability.to_json().to_string(), text);
        assert_eq!(binary(&ability), ability);
        let StaticAbility::BlockRestriction(rule) = &ability else {
            panic!()
        };
        let mut actual = Events::default();
        rule.walk(&mut actual);
        if text == bare {
            assert!(rule.scope.is_this());
            assert_eq!(
                serde_json::to_vec(rule).unwrap(),
                serde_json::to_vec(&rule.restriction).unwrap()
            );
            let mut expected = Events::default();
            rule.restriction.walk(&mut expected);
            assert_eq!(actual.0, expected.0);
        } else {
            assert_eq!(
                serde_json::to_value(rule).unwrap(),
                serde_json::json!({"scope": "Attached", "restriction": rule.restriction})
            );
            assert!(actual.0.contains(&("StaticScope", "Attached")));
        }
    }
}

#[test]
fn runtime_choices_and_copy_projections_cannot_be_authored() {
    for text in [
        r#""Enlist""#,
        r#"{"effect":"Enlist"}"#,
        r#"{"effect":"BindColor","iterating":true}"#,
        r#"{"RestoreController":0}"#,
        r#"{"effect":"EnterRoom","dungeon":"LostMineOfPhandelver","room":0}"#,
        r#"{"effect":"ChooseRingBearer","what":"This"}"#,
    ] {
        assert!(rejects::<Effect>(text).contains("unknown or misshapen Effect variant"));
    }
    assert!(
        rejects::<crate::effect::Modification>(r#"{"SetLoyalty":3}"#)
            .contains("unknown or misshapen Modification variant")
    );
}

#[test]
fn listed_creature_types_preserve_printed_order_and_reject_invalid_domains() {
    let entry = |names: &str| {
        card(&format!(
            r#""replacement_effects": [{{"replace": "AsEntersChoose", "kind": {{"CreatureTypes": {names}}}}}]"#
        ))
    };
    let valid = entry(r#"["Human", "Merfolk", "Goblin"]"#);
    valid.validate().unwrap();
    assert_eq!(binary(&valid), valid);
    for names in [
        "[]",
        r#"["Merflok"]"#,
        r#"["Human", "Food"]"#,
        r#"["Human", "Goblin", "Human"]"#,
    ] {
        assert!(entry(names)
            .validate()
            .unwrap_err()
            .contains("CreatureTypes"));
    }
}

#[test]
fn secret_choices_require_a_stable_domain_and_private_consumer() {
    let choice = |kind: &str, effect: &str| {
        card(&format!(
            r#""spell_effects": [{{"effect": "ChooseValue", "secret": true, "kind": "{kind}", "effects": [{effect}]}}]"#
        ))
    };
    let remember = r#"{"effect": "RememberChoice", "on": "This"}"#;
    let valid = choice("CreatureType", remember);
    valid.validate().unwrap();
    assert_eq!(binary(&valid), valid);
    for invalid in [choice("LifeToPay", remember), choice("CreatureType", BOLT)] {
        assert!(invalid
            .validate()
            .unwrap_err()
            .contains("secret ChooseValue"));
    }
}
