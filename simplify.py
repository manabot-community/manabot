from pathlib import Path
import re,subprocess,json
def original(p,ref="8360a40457"):
 return subprocess.check_output(["git","show",ref+":"+str(p)],text=True)
p=Path('managym/cards/tests/cards/dsk.rs')
s=original(p)
base=s[:s.index('/// Duskmourn instants and sorceries, part 3')]
s=s[len(base):]
funcs={}
for m in re.finditer(r'^((?:    ///[^\n]*\n)*(?:    #\[test\]\n)?    fn (\w+)\(.*?^    })',s,re.M|re.S):
 f,n=m.groups()
 if n not in funcs: funcs[n]=f
assert sum('#[test]' in f for f in funcs.values())==s.count('#[test]')
header='''mod spells {
    use super::*;
    use crate::support::{
        game::{clear_hand, force_new_card_in_hand, move_card, plant_in_graveyard},
        inspect::{can_activate_card, card_of, has_action, library, now, offered_cards, top_spell, zone_of},
        play::{activate_card, cast, castable_with_pool, choose_mode, pay_or_decline, select_card, select_cost_cards, settle_answering_may, spend_colorless, tap},
    };
    use managym::state::{card::CardType, game_object::{ObjectId, Target}};

    const DELIRIUM: [&str; 4] = ["Hill Giant", "Lightning Bolt", "Plains", "Sol Ring"];

    fn setup(spell: &str, extra: &[&str]) -> Scenario {
        let mut names = vec![spell, "Gray Ogre"];
        names.extend_from_slice(&DELIRIUM);
        names.extend_from_slice(extra);
        five_color_setup(&names)
    }

    fn delirium(s: &mut Scenario) {
        for name in DELIRIUM {
            plant_in_graveyard(s, 0, name);
        }
    }

'''
def replacefunc(name,txt):
 key=next(k for k in funcs if k.startswith(name))
 funcs[key]=funcs[key].split('() {')[0]+'() {\n'+txt+'\n    }'
funcs['fizzled']=funcs['fizzled'].replace(', controller: usize','').replace('(controller,','(1,').replace('settle(&mut s);','''let before = library(&s, 0);
        resolve_top(&mut s);
        assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
        assert_eq!(library(&s, 0), before);''')
replacefunc('demonic_counsel_delirium','''        for enabled in [false, true] {
            let mut s = setup("Demonic Counsel", &["Abyssal Harvester"]);
            if enabled {
                delirium(&mut s);
            }
            cast(&mut s, "Demonic Counsel");
            spend_colorless(&mut s);
            pass_until(&mut s, ActionSpaceKind::LookAndSelect);
            let offered = offered_cards(&s);
            assert_eq!(has_action(&s, |a| matches!(a, Action::Decline { .. })), !enabled);
            assert_eq!(offered.iter().all(|&id| s.game().state[id].name == "Abyssal Harvester"), !enabled);
            let demon = offered.into_iter().find(|&id| s.game().state[id].name == "Abyssal Harvester").unwrap();
            select_card(&mut s, demon);
            settle(&mut s);
            assert_eq!(zone_of(&s, demon), Some(ZoneType::Hand));
            let view = Observation::for_player(s.game(), PlayerId(1));
            assert_eq!(view.opponent.known_hand.len(), usize::from(!enabled));
        }''')
replacefunc('final_vengeance','''        let mut s = setup("Final Vengeance", &["Serra Angel"]);
        let mine = s.force_permanent_on_battlefield(0, "Gray Ogre");
        let theirs = s.force_permanent_on_battlefield(1, "Serra Angel");
        let ogre = card_of(&s, mine);
        let angel = card_of(&s, theirs);
        cast(&mut s, "Final Vengeance");
        assert!(s.choose_target(Target::Permanent(theirs)));
        select_card(&mut s, ogre);
        assert_eq!(zone_of(&s, ogre), Some(ZoneType::Graveyard));
        assert_eq!(zone_of(&s, angel), Some(ZoneType::Battlefield));
        settle(&mut s);
        assert_eq!(zone_of(&s, angel), Some(ZoneType::Exile));''')
replacefunc('lets_play_a_game_offers','''        for types in 0..=4 {
            let mut s = setup("Let's Play a Game", &[]);
            for name in &DELIRIUM[..types] {
                plant_in_graveyard(&mut s, 0, name);
            }
            cast(&mut s, "Let's Play a Game");
            choose_mode(&mut s, 0);
            assert_eq!(has_action(&s, |a| matches!(a, Action::Decline { .. })), types == 4);
            if types == 4 {
                choose_mode(&mut s, 1);
                choose_mode(&mut s, 2);
            }
            settle(&mut s);
            s.assert_life(1, if types == 4 { 17 } else { 20 });
            s.assert_life(0, if types == 4 { 23 } else { 20 });
        }''')
funcs['one_mode_only']='''    fn one_mode_only(s: &mut Scenario) {
        choose_mode(s, 0);
        assert_ne!(s.action_space().kind, ActionSpaceKind::Modal);
        assert!(!has_action(s, |a| matches!(a, Action::ChooseMode { .. })));
    }'''
funcs['in_graveyard']='''    fn say_its_names(copies: usize) -> (Scenario, Vec<ObjectId>) {
        let mut s = five_color_setup(&["Say Its Name", "Gray Ogre"]);
        let ids = (0..copies).map(|_| plant_in_graveyard(&mut s, 0, "Say Its Name")).collect();
        s.game_mut().scenario_refresh_priority().unwrap();
        (s, ids)
    }'''
funcs['cast_emergence']='''    fn cast_emergence(s: &mut Scenario, victim: PermanentId, payment: ObjectId) {
        s.set_player_mana_pool(0, "GG");
        cast(s, "Monstrous Emergence");
        assert!(s.choose_target(Target::Permanent(victim)));
        select_card(s, payment);
    }'''
replacefunc('monstrous_emergence_revealed_card_survives','''        let mut s = setup("Monstrous Emergence", &[]);
        let ogre = s.force_permanent_on_battlefield(1, "Gray Ogre");
        let giant = force_new_card_in_hand(&mut s, 0, "Hill Giant");
        cast_emergence(&mut s, ogre, giant);
        s.assert_exact_restore(settle);''')
for n in ['setup','delirium','settle_until_select','three_say_its_names','demonic_counsel_demon_search_reveals_the_demon','demonic_counsel_offers_only_demons_unless_delirium','target_creature']:
 del funcs[n]
order=['cast_at','pt','fizzled']
pre={'lets_play_a_game':'one_mode_only','monstrous_emergence':'cast_emergence','say_its_name':'in_graveyard'}
renames={'the_source_cannot_be_one_of_the_two_other_copies':'say_its_name_requires_two_other_copies','all_three_copies_are_exiled_as_a_cost':'say_its_name_exiles_three_copies_as_a_cost','the_spell_mills_three_then_may_return_a_creature_or_land':'say_its_name_mills_three_then_may_return_a_creature_or_land','beastie_beatdown_does_nothing_when_a_target_is_gone':'beastie_beatdown_deals_no_damage_when_a_target_is_gone','don_t_make_a_sound':'dont_make_a_sound','rite_of_the_moth_returns_with_finality_and_flashes_back':'rite_of_the_moth_returns_with_finality','twist_reality_counters_or_manifests':'twist_reality_manifests','demonic_counsel_delirium_search_is_private_and_cannot_decline':'demonic_counsel_delirium_changes_eligibility_reveal_and_decline'}
def rename(s):
 for a,b in renames.items():s=s.replace(a,b)
 return s
for n in sorted([k for k,v in funcs.items() if '#[test]' in v],key=rename):
 for pref,helper in pre.items():
  if rename(n).startswith(pref) and helper not in order:order.append(helper)
 order.append(n)
assert set(order)==set(funcs)
s=rename('\n\n'.join(funcs[k] for k in order))
s=re.sub(r'        use crate::support::(?:[^;]+);\n','',s)
s=s.replace('        use managym::{agent::action::Action, flow::turn::StepKind};\n','')
s=re.sub('crate::support::(?:play|game|inspect)::','',s)
s=re.sub('managym::(?:state::(?:card|game_object|permanent)|agent::(?:action|observation)|flow::turn)::','',s)
s=re.sub(r'fizzled\((".*?"), 1\)',r'fizzled(\1)',s)
s=s.replace('assert_eq!(s.zone_size(1, ZoneType::Library), library(&s, 1).len());','')
s=s.replace('target_creature(&mut s, false)','s.force_permanent_on_battlefield(1,"Gray Ogre")').replace('target_creature(&mut s, true);','s.force_permanent_on_battlefield(1,"Gray Ogre"); tap(&mut s,ogre);').replace('target_creature(&mut s, tap);','s.force_permanent_on_battlefield(1,"Gray Ogre"); if tap { crate::support::play::tap(&mut s,ogre); }')
s=re.sub(r'        // Declining the optional discard.*?\n        while .*?\n        }','',s,flags=re.S)
s=re.sub(r'        while s.action_space\(\).kind != ActionSpaceKind::Priority \{\n            s.step_action\(0\);\n        }','',s)
s=s.replace('        pass_until(&mut s, ActionSpaceKind::Priority);\n        settle(&mut s);','')
s=s.replace('        resolve_top(&mut s);\n        settle(&mut s);\n        let faces','        let faces')
s=s.replace('let _ = s.choose_target(Target::GraveyardCard(ogre));','assert!(s.choose_target(Target::GraveyardCard(ogre)));')
s=s.replace('cast(&mut s, "Emerge from the Cocoon");\n        settle(&mut s);','cast(&mut s, "Emerge from the Cocoon");')
s=s.replace('let _ = force_new_card_in_hand','force_new_card_in_hand').replace('        let _ = hand(&s, 0);\n','')
s=s.replace('let _ = trial;','').replace('let trial = cast(', 'cast(')
s=s.replace('format!("{:?}", c.creature_types).contains','c.creature_types.contains')
s=s.replace('for reorder in [true] {','').replace('settle_answering_may(&mut s, reorder);','settle_answering_may(&mut s, true);').replace('assert_eq!(zone_of(&s, giant), Some(ZoneType::Library));\n        }','assert_eq!(zone_of(&s, giant), Some(ZoneType::Library));')
s=s.replace('settle_answering_may(&mut s, true);\n        assert_eq!(zone_of(&s, ring_card), Some(ZoneType::Library));\n    }','let before = library(&s, 0);\n        settle_answering_may(&mut s, true);\n        assert_ne!(library(&s,0),before);\n        assert_eq!(zone_of(&s, ring_card), Some(ZoneType::Library));\n    }')
s=s.replace('settle_until_select(&mut s);','resolve_top(&mut s);').replace('pin_library_top(&mut s, 0,','pin_top(&mut s,')
s=s.replace('NAME,','"Say Its Name",').replace(', NAME)',', "Say Its Name")')
s=re.sub(r'let mut s = setup\("Say Its Name", &\[\]\);\s*let ids = three_say_its_names\(&mut s\);\s*s.game_mut\(\).scenario_refresh_priority\(\).unwrap\(\);','let (mut s, ids) = say_its_names(3);',s)
s=s.replace(' = in_graveyard(', ' = say_its_names(')
s=s.replace('let mut s = setup(&["Gray Ogre", "Forest"', 'let mut s = setup("Grab the Prize", &["Gray Ogre", "Forest"').replace('let mut s = setup(&[','let mut s = setup("Monstrous Emergence", &[').replace(', SPELL)',', "Monstrous Emergence")')
s=re.sub(r'cast_emergence\(&mut s, (\w+), None\);',r'let payment = card_of(&s, mine); cast_emergence(&mut s, \1, payment);',s)
s=re.sub(r'cast_emergence\(&mut s, victim, Some\((\w+)\)\);',r'cast_emergence(&mut s, victim, \1);',s)
s=s.replace('let card = find_owned_card_off_battlefield(&s, 0, name);','let card = now(&s, fodder);')
s=s.replace('s.game_mut().move_object(giant_card, ZoneType::Exile);\n        s.game_mut().move_object(giant_card, ZoneType::Battlefield);','let exiled = move_card(&mut s, giant_card, ZoneType::Exile);\n        move_card(&mut s, exiled, ZoneType::Battlefield);\n        assert_eq!(s.battlefield_permanents_named(0, "Hill Giant").len(), 1);')
s=s.replace('"Gremlin").is_empty()', '"Gremlin Token").is_empty()')
s=re.sub(r'        s.pass_priority\(\);\n        s.pass_priority\(\);\n        if !s.choose_target.*?\n        }','        resolve_top(&mut s);\n        assert!(s.choose_target(Target::Permanent(second)));',s,flags=re.S)
s=re.sub(r'            for _ in 0..20 \{.*?assert_eq!\(surveil_offered_to_counter_controller, pays, "pays=\{pays\}"\);','''            pass_until(&mut s, ActionSpaceKind::PayOrNot);
            pay_or_decline(&mut s, pays);
            if pays {
                assert_eq!(s.action_space().player, Some(PlayerId(1)));
                assert_eq!(offered_cards(&s).len(), 2);
            } else {
                assert_eq!(s.action_space().kind, ActionSpaceKind::Priority);
            }''',s,flags=re.S)
s=re.sub(r'for name in \["Hill Giant", "Lightning Bolt", "Plains", "Sol Ring"\] \{\s*plant_in_graveyard\(&mut s, 0, name\);\s*}', 'delirium(&mut s);',s)
s=re.sub(r'(cast_at\(&mut s, [^;]+;|cast_at\(\s+&mut s,[^;]+;)\n        settle\(&mut s\);',r'\1',s)
s=re.sub(r'cast\(&mut s, ("[^"]+")\);\s*assert!\(s.choose_target\(Target::Permanent\((\w+)\)\)\);\s*(?:spend_colorless\(&mut s\);\s*)?settle\(&mut s\);',r'cast_at(&mut s, \1, &[Target::Permanent(\2)]);',s)
s=re.sub('setup\\(([^,]+), &\\["Sol Ring"\\]\\)','setup(\\1, &[])',s)
p.write_text(base+header+s+'\n}\n')
for f in ['oracle_rulings/dsk.jsonl','external_scenarios.jsonl']:
 p=Path('managym/tests/fixtures')/f
 s=original(p)
 if 'rulings' in f:
  old=original(p,'3ff111fc39')
  s=old+''.join(line for line in s.splitlines(True) if json.loads(line)['card'] not in {json.loads(l)['card'] for l in old.splitlines()})
 p.write_text(rename(re.sub(r'dsk3_\w+::','spells::',s)))
