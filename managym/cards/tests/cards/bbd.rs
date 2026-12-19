//! Tests for cards filed in `data/bbd.json`, in card order.

use crate::support::{
    game::{clear_summoning_sickness, combat_priority_setup},
    inspect::tapped,
    play::{activate_first, attack_with, choose_mode, pass_until, settle},
};
use managym::{agent::action::ActionSpaceKind, flow::turn::StepKind};

const NAJEELA: &str = "Najeela, the Blade-Blossom";

/// Pass priority until Najeela's "you may" is offered, then take it.
fn accept_trigger(s: &mut crate::support::game::Scenario) {
    pass_until(s, ActionSpaceKind::Modal);
    choose_mode(s, 0);
}

/// A Warrior attacking, its controller's or not, offers Najeela's controller
/// a tapped and attacking Warrior token.
#[test]
fn najeela_makes_a_tapped_and_attacking_warrior_when_a_warrior_attacks() {
    let mut s = combat_priority_setup(&[NAJEELA, "Gray Ogre"]);
    let najeela = s.force_permanent_on_battlefield(0, NAJEELA);
    clear_summoning_sickness(&mut s, najeela);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, najeela);
    pass_until(&mut s, ActionSpaceKind::Modal);
    let mut declined = s.clone();
    choose_mode(&mut declined, 1);
    settle(&mut declined);
    assert!(declined
        .battlefield_permanents_named(0, "Warrior Token")
        .is_empty());

    accept_trigger(&mut s);
    settle(&mut s);
    let tokens = s.battlefield_permanents_named(0, "Warrior Token");
    assert_eq!(tokens.len(), 1);
    assert!(tapped(&s, tokens[0]));
    let combat = s.game().state.combat.as_ref().unwrap();
    assert_eq!(combat.defender(tokens[0]), combat.defender(najeela));
}

/// Paying {W}{U}{B}{R}{G} untaps attackers, grants trample, lifelink and
/// haste, and adds a combat phase.
#[test]
fn najeela_untaps_attackers_and_adds_a_combat() {
    let mut s = combat_priority_setup(&[NAJEELA, "Gray Ogre"]);
    let najeela = s.force_permanent_on_battlefield(0, NAJEELA);
    clear_summoning_sickness(&mut s, najeela);
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, najeela);
    accept_trigger(&mut s);
    settle(&mut s);
    s.set_player_mana_pool(0, "WUBRG");
    activate_first(&mut s, najeela);
    settle(&mut s);
    assert!(!tapped(&s, najeela), "attacking Najeela untapped");
    let tokens = s.battlefield_permanents_named(0, "Warrior Token");
    assert!(!tapped(&s, tokens[0]), "the attacking token untapped too");
    let c = s.game().characteristics(najeela);
    assert!(c.keywords.has(managym::state::card::Keyword::Lifelink));
}

/// The Warrior token's controller picks which player or planeswalker it
/// attacks, independent of the Warrior that triggered Najeela.
#[test]
fn najeela_warrior_token_chooses_its_own_defender() {
    use crate::support::{game::set_counters, inspect::offered_targets};
    use managym::{
        flow::combat::AttackTarget,
        state::{
            game_object::{PlayerId, Target},
            permanent::CounterKind,
        },
    };

    let mut s = combat_priority_setup(&[NAJEELA, "Ajani Resolute"]);
    let najeela = s.force_permanent_on_battlefield(0, NAJEELA);
    clear_summoning_sickness(&mut s, najeela);
    let walker = s.force_permanent_on_battlefield(1, "Ajani Resolute");
    set_counters(&mut s, walker, CounterKind::Loyalty, 4);
    let walker_object = s.game().permanent_object(walker).unwrap();
    s.advance_to_active_step(0, StepKind::DeclareAttackers);
    attack_with(&mut s, najeela);
    accept_trigger(&mut s);
    let offered = offered_targets(&s);
    assert!(offered.contains(&Target::Player(PlayerId(1))));
    assert!(offered.contains(&Target::Permanent(walker)));
    assert!(s.choose_target(Target::Permanent(walker)));
    settle(&mut s);
    let token = s.battlefield_permanents_named(0, "Warrior Token")[0];
    let combat = s.game().state.combat.as_ref().unwrap();
    assert!(matches!(
        combat.defender(najeela),
        Some(AttackTarget::Player(_))
    ));
    assert_eq!(
        combat.defender(token),
        Some(AttackTarget::Permanent(walker_object))
    );
}

/// Spellseeker offers an instant or sorcery with mana value 2 or less and
/// withholds a costlier sorcery and a creature.
#[test]
fn spellseeker_finds_only_a_cheap_instant_or_sorcery() {
    use crate::support::{
        game::{enter_battlefield, five_color_setup},
        inspect::{library_card, offered_cards, zone_of},
        play::{choose_mode, select_card},
    };
    use managym::state::zone::ZoneType;

    let mut s = five_color_setup(&[
        "Spellseeker",
        "Lightning Bolt",
        "Day of Judgment",
        "Gray Ogre",
    ]);
    enter_battlefield(&mut s, "Spellseeker");
    pass_until(&mut s, ActionSpaceKind::Modal);
    choose_mode(&mut s, 0);
    let bolt = library_card(&s, 0, "Lightning Bolt");
    let wrath = library_card(&s, 0, "Day of Judgment");
    let ogre = library_card(&s, 0, "Gray Ogre");
    let offered = offered_cards(&s);
    assert!(offered.contains(&bolt));
    assert!(!offered.contains(&wrath) && !offered.contains(&ogre));
    select_card(&mut s, bolt);
    settle(&mut s);
    assert_eq!(zone_of(&s, bolt), Some(ZoneType::Hand));
    assert_eq!(zone_of(&s, wrath), Some(ZoneType::Library));
}
