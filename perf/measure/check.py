from pathlib import Path
import re,json,collections
p=Path(__file__).resolve().parent
for kind in ('steps','search'):
 def rows(file):return [{k:v for k,v in json.loads(line).items() if not k.endswith('_s')} for line in file.read_text().splitlines()]
 ref=rows(p.parent/f'base.{kind}.jsonl')
 for side in ('base','head'):
  for file in [p.parent/f'{side}.{kind}.jsonl',p/f'{side}.{kind}.jsonl',p/f'{side}.{kind}.profile.out']+([p/f'{side}.repeat.jsonl'] if kind=='steps' else []):
   assert rows(file)==ref,file
 print('matches saved baseline',kind)
for file in sorted(p.glob('*.sample')):
 frames=collections.Counter()
 path=[]
 for line in file.read_text().split('Call graph:')[1].split('Total number in stack')[0].splitlines():
  m=re.match(r'^(\D*?)(\d+) (\S+)',line)
  if not m: continue
  pad,n,name=m.groups()
  while path and path[-1][0]>=len(pad):path.pop()
  for key in ['24permitted_priority_casts','22exile_playable_objects','27priority_actions_for_object','14flat_mc_scores','Thread_','3Env4step','4Game4step','11Observation9try_build','18project_permanents','16priority_actions','17run_payment_frame','11layer_board','stack_revealed_hand_objects','pending_public_objects','ProgramProjection2of','TriggerDescriptions8describe','12rules_tokens','29try_build_continuation_frames','23stacked_trigger_program','14flush_triggers','15cast_permission16CastPermissions5grant','15cast_permission15CastPermissions5grant']:
   if key in name and not any(key in frame for _,frame in path):frames[key]+=int(n)
  path.append((len(pad),name))
 print(file.name,dict(frames))
for n in (4,8,16):
 lines=(p/f'before.{n}.views').read_text().splitlines()
 assert len(lines)==14*n
 captured=collections.Counter()
 labels=collections.Counter()
 for j in range(0,len(lines),7):
  view=json.loads(lines[j+1])
  triggers=[a for a in view['action_space']['actions'] if a['type']==16]
  assert len({t['continuation_index'] for t in triggers})==len(triggers)
  stacked=view['stack_objects']
  programs=[m for m in re.findall(r'ContinuationFrame \{ program: (\[.*?\]), program_description: (.*?), effect_execution:',lines[j+2]) if m[0]!='[]']
  if j==0:print(n,'first frame',programs[0][1][:130],len(programs))
  if len(programs)<len(triggers)+len(stacked):raise AssertionError
  captured.update(programs[:len(triggers)+len(stacked)])
  labels.update(a['description'] for a in triggers+stacked)
 print(n,'unique bodies',len(captured),'total',captured.total(), 'labels',list(labels.values()))
