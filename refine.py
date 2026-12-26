from pathlib import Path
import re
p=Path('managym/cards/tests/cards/dsk.rs')
base,s=p.read_text().split('mod spells {')
def body(name,new):
 global s
 i=s.index('\n',s.index('fn '+name))
 j=s.index('\n    }',i)
 s=s[:i]+'\n'+new+s[j:]
def remove(name):
 global s
 i=s.rindex('    #[test]',0,s.index('fn '+name))
 j=s.index('\n    }',s.index('fn '+name))
 s=s[:i]+s[j+8:]
s=s.replace('assert_ne!(s.action_space().kind, ActionSpaceKind::Modal);\n        assert!(!has_action(s, |a| matches!(a, Action::ChooseMode { .. })));','assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);')
s=s.replace('s.set_player_mana_pool(0, "3RRBBB");\n        s.game_mut().scenario_refresh_priority().unwrap();','s.set_player_mana_pool(0, "3B");')
s=s.replace('cast(&mut s, "Let\'s Play a Game");','s.set_player_mana_pool(0, "3B");\n        cast(&mut s, "Let\'s Play a Game");')
s=s.replace('let mut s = setup("Let\'s Play a Game", &["Snapcaster Mage", "Lightning Bolt"]);','let mut s = setup("Let\'s Play a Game", &["Snapcaster Mage"]);')
s=s.replace('        assert_ne!(zone_of(&s, card), Some(ZoneType::Graveyard));','''        assert_eq!(zone_of(&s, card), Some(ZoneType::Battlefield));
        assert!(s.battlefield_permanents_named(1, "Gray Ogre").is_empty());
        s.advance_to_active_step(0, StepKind::End);
        settle(&mut s);
        assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
        assert!(s.battlefield_permanents_named(0, "Gray Ogre").is_empty());''')
s=s.replace('        settle(&mut s);\n        // The first priority', '        assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);\n        // The first priority')
remove('come_back_wrong_returns_under_your_control')
remove('coordinated_clobbering_ignores_a_target')
body('coordinated_clobbering_with_one_illegal','''        for removed in [false, true] {
            let mut s = setup("Coordinated Clobbering", &["Serra Angel"]);
            let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
            let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
            let angel = s.force_permanent_on_battlefield(1, "Serra Angel");
            cast(&mut s, "Coordinated Clobbering");
            for id in [ogre, giant, angel] {
                assert!(s.choose_target(Target::Permanent(id)));
            }
            spend_colorless(&mut s);
            if removed {
                let card = card_of(&s, ogre);
                move_card(&mut s, card, ZoneType::Exile);
            } else {
                tap(&mut s, ogre);
            }
            settle(&mut s);
            assert!(tapped(&s, giant));
            assert_eq!(permanent(&s, angel).damage, 3);
        }''')
body('coordinated_clobbering_taps_both','''        for (power_change, damage) in [(0, 5), (-3, 3)] {
            let mut s = setup("Coordinated Clobbering", &["Wall of Frost"]);
            let ogre = s.force_permanent_on_battlefield(0, "Gray Ogre");
            let giant = s.force_permanent_on_battlefield(0, "Hill Giant");
            let wall = s.force_permanent_on_battlefield(1, "Wall of Frost");
            until_end_of_turn(&mut s, ogre, Modification::pump(power_change, 0));
            cast_at(&mut s, "Coordinated Clobbering", &[ogre, giant, wall].map(Target::Permanent));
            assert!(tapped(&s, ogre) && tapped(&s, giant));
            assert_eq!(permanent(&s, wall).damage, damage);
        }''')
s=s.replace('cast_at(&mut s, "Enter the Enigma", &[Target::Permanent(mine)]);','cast_at(&mut s, "Enter the Enigma", &[Target::Permanent(mine)]);\n        assert!(s.game().cant_be_blocked(mine));')
body('give_in_to_violence_pumps','''        crate::support::cards::assert_targeted_pump("Give In to Violence", "Gray Ogre", 0, (4,4), &[Keyword::Lifelink], 0, 0);''')
body('horrid_vigor_grants','''        crate::support::cards::assert_targeted_pump("Horrid Vigor", "Gray Ogre", 0, (2,2), &[Keyword::Deathtouch, Keyword::Indestructible], 0, 0);''')
s=re.sub('    fn pt\\(.*?\n    }\n','',s,flags=re.S)
s=s.replace('pt(&s, mine).0','s.game().characteristics(mine).power').replace('pt(&s, mine)','s.game().characteristics(mine).pt()')
s=s.replace('let before = s.game().characteristics(mine).pt();','').replace('assert_eq!(s.game().characteristics(mine).pt(), (before.0 + 2, before.1 + 2));','assert_eq!(s.game().characteristics(mine).pt(), (4,4));')
s=s.replace('        clear_hand(&mut s, 0);\n','').replace('game::{clear_hand, force_new_card_in_hand','game::{force_new_card_in_hand')
s=s.replace('force_new_card_in_hand(&mut s, 0, "Lightning Bolt");\n        plant_in_graveyard','force_new_card_in_hand(&mut s, 0, "Sol Ring");\n        plant_in_graveyard').replace('Creature + the discarded instant','Creature + the discarded artifact')
s=s.replace('        let ogre = plant_in_graveyard(&mut s, 0, "Hill Giant");','        let giant = plant_in_graveyard(&mut s, 0, "Hill Giant");').replace('cast(&mut s, "Rite of the Moth");\n        assert!(s.choose_target(Target::GraveyardCard(ogre)));','cast(&mut s, "Rite of the Moth");\n        assert!(s.choose_target(Target::GraveyardCard(giant)));')
s=s.replace('            while s.action_space().kind != ActionSpaceKind::Priority {\n                s.step_action(0);\n            }','            assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);')
s=s.replace('let spell = force_new_card_in_hand(&mut s, 0, "Grab the Prize");\n            s.set_player_mana_pool(0, "RR");\n            cast_card(&mut s, spell);','s.set_player_mana_pool(0, "RR");\n            cast(&mut s, "Grab the Prize");')
s=s.replace('s.set_player_mana_pool(0, "2R");\n        assert!(castable(&mut s, top[0])','assert!(castable_with_pool(&mut s, "2R", top[0])').replace('s.set_player_mana_pool(0, "2R");\n        assert!(!castable(&mut s, top[0])','assert!(!castable_with_pool(&mut s, "2R", top[0])')
s=s.replace('for d in [false, true]', 'for enabled in [false, true]')
s=re.sub(r'\bd\b','enabled',s)
s=re.sub(r'assert_eq!\(s.battlefield_permanents_named\(([^\n]*?)\).len\(\), 0\);',r'assert!(s.battlefield_permanents_named(\1).is_empty());',s)
s=re.sub(r'\bsetup\(\s*("[^"]+"),\s*&\[(.*?)\],?\s*\)',lambda m:'setup('+m[1]+', &['+', '.join(x for x in m[2].split(', ') if x not in ['"Gray Ogre"','"Hill Giant"','"Plains"','"Lightning Bolt"','"Sol Ring"','"Forest"'])+'])',s)
s=s.replace('for (tap, pool) in','for (tapped, pool) in').replace('if tap {\n                crate::support::play::tap','if tapped {\n                tap')
s=s.replace('let _ = ','')
s=s.replace('        s.advance_until(\n            |s| s.action_space().kind == ActionSpaceKind::ChooseTarget,\n            "no new target".into(),\n        );','        resolve_top(&mut s);\n        assert_eq!(s.action_space().kind, ActionSpaceKind::ChooseTarget);')
p.write_text(base+'mod spells {'+s)
p=Path('managym/cards/tests/cards/m13.rs')
s=p.read_text().split('/// Murder destroys')[0]+'''#[test]
fn murder_destroys_target_creature() {
    crate::support::cards::check_targeted_removal("Murder", "Serra Angel", "Sol Ring", ZoneType::Graveyard);
}
'''
p.write_text(s)
p=Path('managym/cards/tests/cards/j22.rs')
s=p.read_text()
body('mild_mannered_librarian_still_draws','''    use crate::support::{inspect::zone_of, play::cast};
    use managym::state::game_object::Target;
    let mut s = five_color_unfunded_setup(&["Mild-Mannered Librarian", "Murder"]);
    let librarian = s.force_permanent_on_battlefield(0, "Mild-Mannered Librarian");
    let card = card_of(&s, librarian);
    let hand = s.zone_size(0, ZoneType::Hand);
    s.set_player_mana_pool(0, "3G");
    activate(&mut s, librarian, 0);
    s.set_player_mana_pool(0, "1BB");
    cast(&mut s, "Murder");
    assert!(s.choose_target(Target::Permanent(librarian)));
    settle(&mut s);
    assert_eq!(zone_of(&s, card), Some(ZoneType::Graveyard));
    assert_eq!(s.zone_size(0, ZoneType::Hand), hand + 1);''')
s=s.replace('/// Cranial Insertion 4318#q18: removing the Librarian (as Murder does) with\n/// its ability on the stack still draws, but puts no counters on it.','/// Cranial Insertion 4318#q18 (CR 113.7a).')
s=s.replace('            while s.action_space().kind != managym::agent::action::ActionSpaceKind::Priority {\n                s.step_action(0);\n            }','            assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);')
p.write_text(s)
