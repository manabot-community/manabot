import json, statistics
def read(name):
    return [json.loads(line) for line in open(name)]
for suffix in ('times','alloc'):
    def work(rev):
        return [{k:v for k,v in row.items() if k not in ('allocated_bytes','allocations','ms')} for row in read(rev+'.'+suffix)]
    assert work('before')==work('index')
    for rev in ('before','index'):
        rows=read(rev+'.'+suffix)
        print(rev, set(r['digest'] for r in rows if 'digest' in r))
        for state in ('ray-stun','otj-carnage'):
            for size in (4,8,16,32,64):
                batch=[r for r in rows if r.get('state')==state and r['size']==size and r['checkpoint']=='resolve-batch' and r['layer']=='step:resolve']
                print(state,size,[r.get('ms',(r.get('allocations'),r.get('allocated_bytes'))) for r in batch])
