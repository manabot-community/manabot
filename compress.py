from pathlib import Path
p=Path("managym/tests/support/play.rs")
s=p.read_text().split('/// Drive a library search')[0]
p.write_text(s+'''/// Choose at most one card from a library search and return the ordered offers.
pub fn search_select(s: &mut Scenario, pick: impl Fn(&str) -> bool) -> Vec<String> {
    pass_until(s, ActionSpaceKind::LookAndSelect);
    let cards = offered_cards(s);
    let names: Vec<_> = cards.iter().map(|c| s.game().state[*c].name.clone()).collect();
    if let Some(i) = names.iter().position(|name| pick(name)) {
        select_card(s, cards[i]);
    } else {
        choose(s, |a| matches!(a, Action::Decline { .. }));
    }
    settle(s);
    names
}
''')
d=Path('managym/cards/tests/cards')
p=d/'mh1.rs'
s=p.read_text().split('use managym::state::zone::ZoneType as EngineerZone;')
a,b=s
a=a.replace('game::{five_color_setup, set_counters}', 'game::{five_color_setup, set_counters, put_onto_battlefield, Scenario, clear_summoning_sickness}').replace('play::{cast_card, cast_profile}', 'play::{cast_card, cast_profile, search_select, pass_until, select_card}').replace('game_object::{PlayerId, Target}', 'game_object::{PermanentId, PlayerId, Target}')
b=b[b.index('/// Sacrificing an artifact'):]
b=b[:b.index('    use crate::support')] + '''    use crate::support::{game::move_card, inspect::library_card};
    let (mut s, engineer) = goblin_engineer_ready(&["Dolmen Gate", "Hedron Archive", "Expedition Map"]);
    let map = ''' + b[b.index('s.force_permanent_on_battlefield'):]
b=b.replace('    let map = permanent_named(&s, "Expedition Map");\n','')
b=b[:b.index('fn goblin_engineer_ready')] + b[b.index('/// An {X}'):]
b=b.replace('EngineerZone','ZoneType').replace('crate::support::inspect::zone_of','zone_of').replace('stone','gate').replace('offered_targets, permanent_named','card_of').replace('        play::{activate, select_card, settle},\n','').replace('    s.force_permanent_on_battlefield(0, "Sol Ring");','    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");',1).replace('    let ring = permanent_named(&s, "Sol Ring");\n    let ring_object = s.game().state.permanents[ring].as_ref().unwrap().object;', '    let ring_object = card_of(&s, ring);')
p.write_text(a+'''#[test]
fn goblin_engineer_enter_trigger_puts_a_chosen_artifact_in_the_graveyard_or_skips_search() {
    let mut s = five_color_setup(&["Goblin Engineer", "Sol Ring", "Dolmen Gate"]);
    put_onto_battlefield(&mut s, 0, "Goblin Engineer");
    pass_until(&mut s, ActionSpaceKind::Modal);
    let before = library(&s, 0);
    let mut skip = s.clone();
    choose_mode(&mut skip, 1);
    settle(&mut skip);
    assert_eq!(library(&skip, 0), before);
    skip.assert_zone_size(0, ZoneType::Graveyard, 0);

    choose_mode(&mut s, 0);
    let offered = search_select(&mut s, |name| name == "Dolmen Gate");
    assert!(offered.iter().all(|name| name == "Sol Ring" || name == "Dolmen Gate"));
    s.assert_zone_size(0, ZoneType::Graveyard, 1);
    let gate = s.game().state.zones.zone_objects(ZoneType::Graveyard, PlayerId(0))[0];
    assert_eq!(s.game().state[gate].name, "Dolmen Gate");
    assert_eq!(library(&s, 0).len(), before.len() - 1);
}

fn goblin_engineer_ready(extra: &[&str]) -> (Scenario, PermanentId) {
    let mut names = vec!["Goblin Engineer"];
    names.extend_from_slice(extra);
    let mut s = five_color_setup(&names);
    let engineer = s.force_permanent_on_battlefield(0, "Goblin Engineer");
    clear_summoning_sickness(&mut s, engineer);
    (s, engineer)
}

'''+b)
p=d/'afr.rs'
s=p.read_text().replace('game::{five_color_setup, ready}', 'game::{five_color_setup, ready, Scenario}').replace('game_object::{PlayerId, Target}', 'game_object::{PlayerId, Target, PermanentId}').replace('activate_first, activate_named, cast,','activate_first, activate_named, cast, search_select, activate,')
a,b=s.split('fn oswald_sacrificing')
b=b[b.index('/// Oswald searches'):]
b=b.replace('let mut s = oswald_sacrificing("Sol Ring", &["Dolmen Gate", "Hedron Archive"]);\n    let offered = crate::support::play::search_select(&mut s, |_| true);','let (mut s, oswald) = oswald_ready(&["Sol Ring","Dolmen Gate", "Hedron Archive"]);\n    let ring = s.force_permanent_on_battlefield(0, "Sol Ring");\n    let offered = oswald_sacrifice_and_search(&mut s, oswald, ring);').replace('let mut s = oswald_sacrificing("Black Lotus", &["Sol Ring", "Dolmen Gate"]);\n    let offered = crate::support::play::search_select(&mut s, |_| true);','let (mut s, oswald) = oswald_ready(&["Black Lotus","Sol Ring", "Dolmen Gate"]);\n    let lotus = s.force_permanent_on_battlefield(0, "Black Lotus");\n    let offered = oswald_sacrifice_and_search(&mut s, oswald, lotus);')
b=b.replace('crate::support::game::Scenario','Scenario').replace('managym::state::game_object::PermanentId','PermanentId').replace('crate::support::play::activate','activate').replace('crate::support::play::search_select','search_select').replace('s.game().state.permanents[fodder].as_ref().unwrap().object','crate::support::inspect::card_of(s, fodder)').replace('    use crate::support::game::put_onto_battlefield;\n','').replace('    let _ = put_onto_battlefield;\n','')
b=b.replace('let mut s = oswald_sacrificing("Sol Ring", &["Dolmen Gate"]);','let (mut s, oswald) = oswald_ready(&["Sol Ring","Dolmen Gate"]);\n    s.force_permanent_on_battlefield(0, "Sol Ring");\n    activate(&mut s, oswald, 0);\n    crate::support::play::select_cost_cards(&mut s);')
p.write_text(a+b)
