from pathlib import Path
import re,sys,collections
for name in sys.argv[1:]:
 s=Path(name+'.sample').read_text()
 print(name,s.split('Call graph:')[1].splitlines()[1][:80])
 top=s.split('Sort by top of stack')[1].split('Binary Images')[0]
 for l in top.splitlines()[1:11]:
    if not l.strip(): break
    print(re.sub('::h[0-9a-f]+','',l.split('  (in ')[0].strip()).split('::')[-1][:70],l.split()[-1])
 c=collections.Counter()
 for l in s.split('Total number in stack')[0].splitlines():
    m=re.search(r'(\d+) (managym_engine::.*?|bench_states::.*?)  \(in ',l)
    if m:
        key=m[2].split('::h')[0].split('::')[-1]
        c[key]+=int(m[1])
 print(c.most_common(20))
