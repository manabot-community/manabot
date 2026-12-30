from pathlib import Path
p=Path('managym/examples/bench_states/otj_creatures.rs')
s=p.read_text().replace("msh::choose","msh::{choose, permanent}").replace("advance_to, before_resolution","actions, advance_to, before_resolution")
a=s.index('fn attack(')
b=s.index('    before_resolution(e, false)',a)
s=s[:a]+'''
fn attack(root:&Env,name:&str)->Env{
    let mut e=root.fork().unwrap();
    let id=permanent(&mut e,name);
    let attacks=|a:&Action| matches!(a,Action::DeclareAttacker{permanent,attack:Some(_),..} if *permanent==id);
    e=until(e,name,|e|actions(e).iter().any(attacks));
    choose(&mut e,attacks);
    while e.action_space_kind()==Some(Kind::DeclareAttacker){
        choose(&mut e,|a|matches!(a,Action::DeclareAttacker{attack:None,..}));
    }
'''+s[b:]
s=s.replace('attack(&ready)','attack(&ready,if calamity {"Calamity, Galloping Inferno"} else {"Bounding Felidar"})').replace('attack(root);','attack(root,"Bonny Pall, Clearcutter");')
s=s.replace('let trigger = before_resolution(ready, false);','''let trigger = until(ready, "Sureshot trigger",|e|{
                    let g=e.fixture_game_mut();
                    g.state.turn.current_step_kind()==StepKind::BeginningOfCombat && !g.state.stack_objects.is_empty() && g.state.priority.consecutive_passes==1
                });''')
s=s.replace('let end = until(copies','let end = until(copies').replace('record("end", &end);','''record("end", &end);
                let last=before_resolution(end,false);
                record("resolution-trigger",&last);
                assert_eq!(hob::battlefield_named(&mut settle(last),0,"Gray Ogre"),r.size);''')
s=s.replace('for seat in (0..=usize::from(spell == "Arc Trail")).rev() {','for &seat in if spell=="Arc Trail" {&[1,0][..]}else{&[1][..]} {').replace('matches!(a,Action::ChooseTarget{target:Target::Player(PlayerId(p)),..} if *p==seat)','matches!(a, Action::ChooseTarget { target: Target::Player(PlayerId(p)), .. } if *p == seat)')
p.write_text(s)
p=Path('managym/examples/bench_states.rs')
s=p.read_text().replace('("journey-lands", "pick")\n                | ("vessel-grants", "granted")','''("journey-lands", "pick")
                | ("otj-jumper", "first" | "second")
                | ("otj-bonny", "land")
                | ("otj-akul", "hand")
                | ("vessel-grants", "granted")''').replace('let both_layouts = split\n','let both_layouts = split\n            || recipe.state == "otj-calamity"\n')
p.write_text(s)
