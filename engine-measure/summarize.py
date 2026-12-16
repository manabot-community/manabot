from pathlib import Path
import re,collections
for f in sorted(Path(__file__).parent.glob('*.sample')):
    call=f.read_text().split('Call graph:')[1].split('Total number in stack')[0]
    rows=[]
    while_stack=[]
    for line in call.splitlines():
        m=re.match(r'^([ +!:|]*)(\d+) (\S+)',line)
        if not m:continue
        prefix,n,name=m.groups()
        while while_stack and while_stack[-1][0]>=len(prefix):while_stack.pop()
        if while_stack:rows[while_stack[-1][1]][1]-=int(n)
        while_stack.append((len(prefix),len(rows)))
        rows.append([int(n),int(n),name,tuple(rows[i][2] for _,i in while_stack[:-1])+(name,)])
    print(f.name,len(rows),'samples',sum(s for _,s,*_ in rows),'negative',sum(1 for _,s,*_ in rows if s<0))
    byname=collections.Counter()
    for _,s,name,_ in rows:byname[name]+=s
    for key in ['project_decision$','project_effect_execution$','17ReplacementEffect.*Serialize','7Hasher.*write','4step$', 'step_and_settle','try_build','permanent_data$', 'player_data$', 'damage_totals', 'targeted_by$', 'action_playout','priority_actions$', 'evaluate_board','payment_sources$', 'member_question','collect_replacements','damage_replacement_candidates','damage_replacements','damage_source_matches','damage_source_in_scope','bound_value','evaluate_value','fold_duplicate_candidates','ReplacementEffect.*clone','OrderReplacement','ReplacementCandidate','functioning_replacements','apply_replacement','matching_sources','_platform_memmove']:
        r=re.compile(key)
        inc=sum(s for _,s,_,path in rows if any(r.search(x) for x in path))
        if inc:print(key,inc,'self',sum(s for name,s in byname.items() if r.search(name)))
    print('top self')
    for name,n in byname.most_common(10): print(n,name[:145])
    if f.stem=='order':
        for sub in ('root choice','rollout'):
            counters=collections.Counter()
            for _,s,name,path in rows:
                if not any(x.endswith('action_playout') for x in path):continue
                if any(x.endswith('random_playout') for x in path)!=(sub=='rollout'):continue
                counters['samples']+=s
                for test in ('collect_replacements','damage_replacement_candidates','damage_transform_applies','bound_value','fold_duplicate_candidates','17ReplacementEffect.*clone','_platform_memmove','SpecFromIterNested','apply_replacement_order','fork_unobserved','reserve'):
                    if any(re.search(test,x) for x in path):
                        counters[test]+=s
                        if any(x.endswith('collect_replacements') for x in path): counters['in collect '+test]+=s
            print(sub,counters)
