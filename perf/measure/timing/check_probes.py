from pathlib import Path
import re
q=Path(__file__).resolve().parent
old=q.parent/'grants'
for k in ['views','labels','actions','mixed']:
    total=0
    for size in (4,8,16):
        name=('after.' if k in ('actions','mixed') else '')+f'{size}.{k}'
        raw=(q/name).read_bytes()
        assert raw==(old/name).read_bytes(), name
        if k in ('actions','mixed'):
            lines=raw.splitlines()
            count=sum(1 for line in lines if re.match(rb'^\d+ ',line))
            assert count==(size+2 if k=='actions' else 2+size*3//4)
            total+=count
            print(name,count,lines[1].decode())
        elif k=='views':
            assert len(raw.splitlines())==size*14
            total+=size*2
        else:
            assert len(raw.splitlines())==size*2+1
            total+=size*2
    print(k,total)
