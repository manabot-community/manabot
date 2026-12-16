from collections import Counter
import re,pathlib
for f in ('head/bench_steps','head/bench_search','impending'):
    lines=pathlib.Path(f+'.sample').read_text().split('Call graph:')[1].split('Total number in stack')[0].splitlines()
    stack=[]
    inc=Counter()
    functions=['project_full_board','16priority_actions','priority','action_space','evaluate_board','layer_board','check_state_based_actions','trigger_index','drop_in_place','6layers','spell_storm_instances','explore','Impending','cast_with_keyword','spell_keyword_grants']
    for line in lines:
        m=re.match(r'^(\D*?)(\d+) (\S+)',line)
        if not m: continue
        depth=len(m[1])
        n=int(m[2])
        sym=m[3]
        while stack and stack[-1][0]>=depth:stack.pop()
        if (f=='impending' and sym.endswith('impending4main') and n==1128) or (f!='impending' and sym=='main'):
            stack.append((depth,['root']))
            inc['root']+=n
            continue
        if not stack:continue
        seen={k for _,names in stack for k in names}
        names=[k for k in functions if k in sym and k not in seen]
        if 'evaluate_board' in names and 'check_state_based_actions' in seen:
            inc['evaluate via SBA']+=n
        for k in names: inc[k]+=n
        stack.append((depth,names))
    print(f,inc,[(k,round(100*v/inc['root'],2)) for k,v in inc.most_common()])
