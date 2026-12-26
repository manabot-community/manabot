import sys,re,collections,pathlib
for filename in sys.argv[1:]:
 s=pathlib.Path(filename).read_text().split('Call graph:')[1].split('Total number in stack')[0]
 pr=collections.Counter()
 path=[]
 for line in s.splitlines():
  m=re.match(r'^([ +!:|]*)\b(\d+) (\S+)',line)
  if not m:continue
  pad,n,frame=m.groups()
  while path and path[-1][0]>=len(pad):path.pop()
  name=frame.split('managym_engine')[-1]
  if name!=frame:
   name=re.sub(r'NtB\w*?_','',name)
   name=name.split('ENC')[0].split('RSNt')[0].split('NtNt')[0]
  if not any(p[1]==name for p in path):
   pr[name]+=int(n)
  path.append((len(pad),name))
 print(filename)
 for name,n in pr.most_common(28):print(n,name[:105])
 for match in ['stack_revealed_hand_objects','pending_public_objects','paid_as','flush_triggers','issued_grants','choose_trigger','cast_permission','trigger_description','effects_description_in','ProgramProjection','rules_tokens','TriggerDescriptions','15trigger_program','trigger_event_label','stacked_trigger_program','pending_trigger_program']:
  ss=[(n,name[:80]) for name,n in pr.items() if match in name]
  if ss:print(match,sorted(ss,reverse=True)[:5])
