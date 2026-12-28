import re,sys,collections
for file in sys.argv[1:]:
 stack={}
 counts=collections.Counter()
 for line in open(file):
  if line.startswith('Total number'):break
  m=re.match(r'([ +!|:]*)(\d+) (\S+)  \(in ',line)
  if not m:continue
  depth=len(m[1])
  name=re.sub(r'::h[0-9a-f]+$','',m[3]).split('::')[-1]
  stack[depth]=name
  if re.search('evaluate_board|retain_remapped|^retain$|unsuspect|end_effects$|commit_zone_move|advance_event_batch',name):
   counts[' > '.join(stack[d] for d in sorted(stack) if depth-10<=d<=depth)]+=int(m[2])
 print(file)
 for key,n in counts.most_common(14): print(n,key)
