import gzip,json,sys
ids={l.split('`')[3] if False else None for l in []}
want=set(sys.argv[1:])
out={}
for l in gzip.open('/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz','rt'):
    if not any(w in l for w in want): continue
    c=json.loads(l)
    if c['id'] in want: out[c['id']]=c
json.dump({k:{x:v.get(x) for x in ['name','mana_cost','type_line','oracle_text','card_faces']} for k,v in out.items()},open('.lf/scratch/scry.json','w'),indent=1)
