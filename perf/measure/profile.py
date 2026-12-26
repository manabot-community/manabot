from pathlib import Path
import subprocess,sys
p=Path(__file__).resolve().parent
name,filename,seconds,*args=sys.argv[1:]
with (p/(name+'.profile.out')).open("w") as out:
    with subprocess.Popen([filename,*args],stdout=out) as proc:
        subprocess.run(['/usr/bin/sample',str(proc.pid),seconds,'1','-mayDie','-file',str(p/(name+'.sample'))],check=True)
        assert proc.wait()==0
