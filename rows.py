import json,re
from pathlib import Path
import sys
sys.path.insert(0,'.')
from scripts.judge_qa_census import LEDGER,load_index
questions={q.url.split('/')[-1]:q for q in load_index()[1] if q.anchor}
rows={r['url']:line for line in LEDGER.read_text().splitlines() if (r:=json.loads(line))}
def add(anchor,rule,test,summary):
 q=questions[anchor]
 row=dict(url=q.url,date=q.column.date,rule=rule,status="tested",test="cards::"+test,summary=summary)
 if q.cites: row["cites"]=q.cites
 source=Path('managym/cards/tests/cards/'+test.split('::')[0]+'.rs').read_text()
 assert 'fn '+test.split('::')[-1]+'(' in source
 rows[q.url]=json.dumps(row,separators=(',',':'),ensure_ascii=False)
def order(url):
 r=json.loads(rows[url])
 a,b,c=re.match(r'(\d+)\.(\d+)(.*)',r.get('rule','0.0')).groups()
 return int(a),int(b),c,url
add('3761#q2','122.1c','snc::disciplined_duelist_shield_absorbs_one_bolt_then_dies_to_the_next','Disciplined Duelist must lose its shield counter to prevent damage, leaving it vulnerable to the next hit.')
add('3761#q3','615.12','snc::stomp_removes_the_shield_even_though_it_deals_damage','Stomp removes the shield counter from Disciplined Duelist and deals two unpreventable damage, killing it.')
add('3761#q4','122.1c','snc::murder_removes_only_one_shield_counter','Murder removes just one shield counter from a creature with several, leaving the creature and its remaining counters in play.')
add('4235#q1','122.1c','snc::titan_of_industry::a_shield_does_not_save_deaths_shadow_from_already_marked_damage',"Titan of Industry’s life gain shrinks Death’s Shadow to 1/1. A new shield counter cannot save it from the state-based action for one damage already marked.")
add('4046#q10','615.12','ltr::the_one_ring_does_not_stop_unpreventable_damage','Questing Beast makes its combat damage unpreventable, so it damages a player protected by The One Ring.')
add('4075#q10','615.6','ltr::the_one_ring_prevents_ragavans_combat_damage_trigger','Protection from The One Ring prevents Ragavan’s combat damage, so the attacker gets neither a Treasure nor an exiled card.')
LEDGER.write_text(''.join(rows[url]+'\n' for url in sorted(rows,key=order)))
