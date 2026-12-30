from pathlib import Path
import json,re,collections,statistics
def read(p):
    return [json.loads(l) for l in p.read_text().splitlines()]
def stable(p):
    return [{k:v for k,v in r.items() if not k.endswith('_s')} for r in read(p)]
def retired(p):
    return int(re.search(r'(\d+) +instructions retired',p.read_text())[1])
for bench in ['steps','search']:
    saved=Path('../card-perf/base-'+bench+'.jsonl')
    baseline=stable(saved)
    for f in sorted([*Path().glob('*-'+bench+'*.jsonl'),*saved.parent.glob('*-'+bench+'*.jsonl')]):
        if f.stat().st_size:
            assert stable(f)==baseline,f
            print(f,end=' ')
            if f.with_suffix('.time').exists():
                print(retired(f.with_suffix('.time')),read(f)[-1].get('total_overall_s',read(f)[0].get('steps_per_s')))
            else:print('matches')
    if Path('base-'+bench+'.time').exists() and Path('base-'+bench+'.time').stat().st_size:
        print(bench,'delta',100*(retired(Path('head-'+bench+'.time'))/retired(Path('base-'+bench+'.time'))-1))
for f in sorted(Path().glob('*.sample')):
    s=f.read_text()
    top=s.split('Sort by top of stack, same collapsed (when >= 5):')[1].split('Binary Images:')[0]
    n=int(re.search(r'(\d+) Thread_',s)[1])
    print(f,n)
    symbols=['priority_actions','_platform_memmove','evaluate_board','advance_event_batch','perform_state_based_batch','drain_pending_events','priority_play_routes','stack_spell_has_added_subtypes','added_creature_types','off_battlefield_matcher','resolve_play_permission','play_routes','permission_permits_spell','priority_cast_choices','castable_mana_value','selected_priority_cast','route_mana_value']
    print('leaf',[(name,sum(int(line.split()[-1]) for line in top.splitlines() if name in line)) for name in symbols if name in top])
    parents=[]
    edges=collections.Counter()
    for line in s.split('Call graph:')[1].split('Total number in stack')[0].splitlines():
        m=re.search(r'(\d+) (\S+)',line)
        if not m: continue
        depth=m.start(1)
        while parents and parents[-1][0]>=depth: parents.pop()
        child=m[2]
        for key in ['stack_spell_has_added_subtypes','added_creature_types','drain_pending_events','resolve_play_permission','priority_play_routes']:
            if key in child:
                parent=parents[-1][1] if parents else '-'
                name=next((x for x in ['off_battlefield_matcher','priority_actions','perform_turn_based_actions','permitted_priority_casts','selected_priority_cast','unpriced_spell_cost_with','start_of_step','priority_play_routes','card_matcher'] if x in parent), parent.split('4Game')[-1][:42])
                edges[(key,name)]+=int(m[1])
        parents.append((depth,child))
    print([x for x in edges.most_common() if x[1]>2 or 'subtypes' in x[0][0] or 'creature_types' in x[0][0]])
if Path('states.jsonl').stat().st_size:
    data=read(Path('states.jsonl'))
    for path in [Path('../card-perf/final.jsonl'),Path('alloc.jsonl'),Path('../card-perf/alloc.jsonl')]:
        if not path.exists() or not path.stat().st_size:continue
        def normalize(rows):
            return [{k:v for k,v in r.items() if k not in ['ms','allocated_bytes','allocations']} for r in rows]
        alt=read(path)
        print(path, len(alt)-1,alt[-1],normalize(alt)==normalize(data))
    for r in data:
        if r.get('state')=='tomb-permissions' and r['size']==16 and r['layer'] in ['actions','search','observe']:
            print(r['checkpoint'],r['layer'],round(r['ms']*1000,2),r['work']['output'],r['work']['calls'],r['work']['boards'])
