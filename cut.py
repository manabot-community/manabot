import re,json
from pathlib import Path
p=Path('managym/cards/tests/cards/otj.rs')
head,s=p.read_text().split('fn cast_bear_cub(',1)
s='fn cast_bear_cub('+s
def drop(name):
 global s
 i=s.index('fn '+name+'(')
 start=s.rindex('\n\n',0,i)
 end=s.index('\n}',i)+2
 s=s[:start]+s[end:]
drop('irascible_wolverine_lets_you_play_the_exiled_land')
s=s.replace('    assert!(can_play_land(&s, top));','    assert_eq!(zone_of(&s, top), Some(ZoneType::Exile));\n    assert!(can_play_land(&s, top));')
drop('lazav_copy_reverts_at_end_of_turn')
s=s.replace('    assert_eq!(pt(&s, lazav), (3, 3));','''    assert_eq!(pt(&s, lazav), (3, 3));
    s.advance_to_active_step(1, StepKind::Upkeep);
    assert_eq!(counters(&s, lazav), 1);
    assert_eq!(pt(&s, lazav), (2, 5), "the copy ended with the turn");''')
s=s.replace('''/// Lazav's copy lasts until end of turn, a noncreature exile makes no copy
/// and the ability triggers once each turn.
''','').replace('lazav_copy_ends_with_the_turn_and_noncreature_exile_makes_no_copy','lazav_triggers_once_per_turn_and_does_not_copy_noncreatures').replace('visionary','wall')
s=s.replace('    use managym::flow::turn::StepKind;\n','').replace('    use managym::agent::action::ActionSpaceKind;\n','').replace('managym::agent::action::ActionSpaceKind','ActionSpaceKind').replace('use crate::support::play::{attack_with, resolve_everything};','use crate::support::play::resolve_everything;').replace('use crate::support::play::{attack_with, pass_until};','use crate::support::play::pass_until;')
drop('kambal_copies_opponent_tokens_tapped_and_drains')
drop('kambal_copy_is_tapped_without_copying_the_original_untapped_state')
s=s.replace('''    let mine = s.battlefield_permanents_named(0, "Zombie Rogue Token")[0];
    assert_eq!(counters(&s, mine), 0);
    assert_eq!(pt(&s, mine), (2, 2));''','''    assert!(!tapped(&s, theirs));
    assert_eq!(pt(&s, theirs), (4, 4));
    let mine = s.battlefield_permanents_named(0, "Zombie Rogue Token");
    assert_eq!(mine.len(), 1);
    assert!(tapped(&s, mine[0]));
    assert_eq!(counters(&s, mine[0]), 0);
    assert_eq!(pt(&s, mine[0]), (2, 2));
    assert_eq!(s.life(0), 21);
    assert_eq!(s.life(1), 19);''')
s=s.replace('''/// Kellan does not trigger on a spell cast from hand, and declining the free
/// permanent cast lets you put a land onto the battlefield instead.
''','')
s=s.replace('''    let souls = plant_in_graveyard(&mut s, 0, "Lingering Souls");
    s.advance_to_active_step(0, StepKind::Main);
    s.set_player_mana_pool(0, "1B");
    cast_card(&mut s, souls);
    spend_colorless(&mut s);
    resolve_top(&mut s);''','    flash_back_lingering_souls(&mut s);')
s=s.replace('/// Kellan: a spell','''fn flash_back_lingering_souls(s: &mut Scenario) {
    let souls = plant_in_graveyard(s, 0, "Lingering Souls");
    s.advance_to_active_step(0, StepKind::Main);
    s.set_player_mana_pool(0, "1B");
    cast_card(s, souls);
    spend_colorless(s);
    resolve_top(s);
}

/// Kellan: a spell''')
s=re.sub(r'    let (copy|offered)(?:: Vec<_>)? = s\n        \.action_space\(\)\n        \.actions\n        \.iter\(\)\n        \.(?:filter_map|find_map).*?\n        \.(?:collect\(\)|expect\("the copy is offered"\));',lambda m:'    let copy = offered_cards(&s)[0];' if m[1]=='copy' else '    let offered = offered_cards(&s);',s,flags=re.S)
s=re.sub(r'    let i = s\n        \.action_space.*?s.step_action\(i\);',lambda m: '    choose(&mut s, |a| matches!(a, Action::CastSpell { profile: SpellProfile::Adventure, .. }));' if 'Adventure' in m[0] else '    choose(&mut s, |a| matches!(a, Action::Decline { .. }));',s,flags=re.S)
s=s.replace('''    let offered = s
        .action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::SelectCard { .. }));
    assert!(!offered,''','''    assert!(offered_cards(&s).is_empty(),''').replace('''    assert!(!s
        .action_space()
        .actions
        .iter()
        .any(|a| matches!(a, Action::SelectCard { .. })));''','    assert!(offered_cards(&s).is_empty());')
s=re.sub(r'(?m)^( +)cast\(&mut s, "Disenchant"\);\n +target\(&mut s, &\[Target::Permanent\((ring2?)\)\]\);\n +spend_colorless\(&mut s\);',r'\1disenchant(&mut s, \2);',s)
s='''fn disenchant(s: &mut Scenario, permanent: PermanentId) {
    cast(s, "Disenchant");
    target(s, &[Target::Permanent(permanent)]);
    spend_colorless(s);
}

'''+s
s=re.sub(r'    let bear = \(0\.\.s.game.*?\.expect\("bear entered under your control"\);','''    let bear = permanent_of(&s, top[0]).unwrap();
    assert_eq!(s.game().state.permanents[bear].as_ref().unwrap().controller, PlayerId(0));''',s,flags=re.S)
s=s.replace('    use crate::support::game::pin_library_top;\n','')
s=re.sub(r'    s.advance_to_active_step\(1, StepKind::Upkeep\);\n    s.advance_to_active_step\(0, StepKind::Upkeep\);\n    let top = pin_library_top\(&mut s, 1, (.*?)\);\n    target_opponent\(&mut s\);',r'    let top = jasper_upkeep(&mut s, \1);',s)
s=s.replace('/// Laughing Jasper Flint exiles one opposing card per outlaw you control at\n/// upkeep and lets you cast it with any mana.','''fn jasper_upkeep(s: &mut Scenario, cards: &[&str]) -> Vec<ObjectId> {
    s.advance_to_active_step(1, StepKind::Upkeep);
    s.advance_to_active_step(0, StepKind::Upkeep);
    let top = crate::support::game::pin_library_top(s, 1, cards);
    target_opponent(s);
    top
}
''').replace('laughing_jasper_flint_exiles_one_card_per_outlaw_and_casts_it_with_any_mana','laughing_jasper_flint_exiles_one_card_per_outlaw')
i=s.index('    s.advance_to_active_step(0, StepKind::Main);',s.index('fn laughing_jasper_flint_exiled_creature'))
j=s.index('    s.advance_to_active_step(0, StepKind::Main);',i+1)
s=s[:i]+s[j:]
s=s.replace('''    assert!(s
        .game()
        .characteristics(medic)
        .keywords
        .has(Keyword::Lifelink));''','    assert!(keywords(&s, medic).has(Keyword::Lifelink));')
s=re.sub(r'    let double = .*?\n    };','    let double = |s: &Scenario| keywords(s, vigilante).has(Keyword::DoubleStrike);',s,flags=re.S)
s=re.sub(r'    let helix = force_new_card_in_hand\(&mut s, 0, "Lightning Helix"\);.*?while s.action_space\(\).kind == ActionSpaceKind::OrderTriggers \{\n +s.step_action\(0\);\n +\}', '    let helix = cast_helix(&mut s);',s,flags=re.S)
s=s.replace('/// Lilah exiles','''fn cast_helix(s: &mut Scenario) -> ObjectId {
    let helix = in_hand(s, 0, "Lightning Helix");
    cast_card(s, helix);
    target(s, &[Target::Player(PlayerId(1))]);
    spend_colorless(s);
    crate::support::play::pass_until(s, ActionSpaceKind::Priority);
    helix
}

/// Lilah exiles''')
s=re.sub(r'    while s.action_space\(\).kind == ActionSpaceKind::OrderTriggers \{\n +s.step_action\(0\);\n +\}\n +settle\(&mut s\);','    settle(&mut s);',s)
i=s.index('        let bolt = force_new_card_in_hand',s.index('fn magebane_lizard_counts_noncreature_spells_including'))
j=s.index('settle(&mut s);',i)
s=s[:i]+'        lizard_bolt(&mut s, 0);\n        '+s[j:]
s=s.replace('''    while s.action_space().kind == ActionSpaceKind::OrderTriggers {
        s.step_action(0);
    }''','')
s=re.sub(r'        for _ in 0\.\.60 \{.*?\n        \}\n        if pay \{','''        resolve_top(&mut s);
        crate::support::play::pay_or_decline(&mut s, pay);
        if pay {
            select_card(&mut s, top[0]);
        }
        settle(&mut s);
        if pay {''',s,flags=re.S)
s=re.sub(r'    for _ in 0\.\.60 \{.*?\n    \}\n    assert_eq!\(zone_of\(&s, only\)', '''    resolve_top(&mut s);
    crate::support::play::pay_or_decline(&mut s, true);
    settle(&mut s);
    assert_eq!(zone_of(&s, only)''',s,flags=re.S)
p.write_text(head+s)
p=Path('managym/tests/fixtures/oracle_rulings/otj.jsonl')
lines=p.read_text().splitlines()
for i in range(len(lines)-7,len(lines)):
 row=json.loads(lines[i])
 if row['ruling_hash']=='d53635b3aa73':row['test']='cards::otj::kambal_copy_ignores_counters_on_the_original_token'
 lines[i]=json.dumps(row,separators=(',',':'),ensure_ascii=False)
p.write_text('\n'.join(lines)+'\n')
