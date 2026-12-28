exec(open('check.py').read().split('for name in')[0])
for name in ('states','alloc','restored-states','restored-alloc','hosts','hosts--allocations','bench_steps','bench_search'):
 ext='.log' if name.startswith('bench') else '.jsonl'
 a,b=[rows(prefix+name+ext) for prefix in ('new-','pass2-')]
 assert b and core(a)==core(b),name
 print(name,len(b),b[-1].get('digest'))
 if name.startswith(('restored','hosts')):
  for x,y in zip(a,b):
   if y.get('checkpoint')=='priority':
    def val(r):return round(1000*r['ms'],2) if 'ms' in r else r['allocations']
    print(y['state'],y['size'],val(x),val(y))
