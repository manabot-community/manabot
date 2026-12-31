import subprocess as sp,sys
from pathlib import Path
d=Path('.lf/scratch/perf')
name=sys.argv[1]
with (d/(name+'.out')).open('w') as out:
 with sp.Popen(['managym/target/release/examples/'+name,*sys.argv[2:]],stdout=out) as p:
  s=sp.run(['/usr/bin/sample',str(p.pid),'6','1','-file',str(d/(name+'.sample'))])
  assert p.wait()==0
  s.check_returncode()
