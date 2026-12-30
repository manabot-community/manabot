import re,sys,json,collections
for f in sys.argv[1:]:
    print(f)
    for line in open(f+'.jsonl'):
        row=json.loads(line)
        if 'work' in row:
            print(row['state'],row['size'],row['checkpoint'],round(row['ms'],1),*(row['work'][k] for k in 'coupled_forks coupled_source_models plans calls states max_plan_calls cache_hits cache_misses'.split()))
    stack={}; counts=collections.Counter(); calls=collections.Counter()
    for line in open(f+'.sample'):
        if 'Total number in stack' in line:break
        m=re.match(r'([^0-9a-zA-Z]*)(\d+) (\S+)',line)
        if not m: continue
        depth=len(m[1]); n=int(m[2]); symbol=m[3].split('::h' if False else '  ')[0]
        symbol=re.sub('::h[0-9a-f]{16}$','',symbol)
        key=symbol.split('::')[-1]
        stack={d:k for d,k in stack.items() if d<depth}
        if key not in stack.values() and 'managym_engine::' in symbol:
            counts[key]+=n
            if '::mana::' in symbol and not any(k.startswith('mana.') for k in stack.values()):
                calls[key]+=n
                stack[depth-1]='mana.'+key
        stack[depth]=key
    print([(k,v) for k,v in counts.most_common() if any(w in k for w in "plan witness feasible payab reserv spend fork split model activation solve".split())][:22])
