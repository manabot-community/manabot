import subprocess,sys,os
name,seconds,binary,*args=sys.argv[1:]
root=".lf/scratch/"+name
with open(root+".jsonl","w") as out,open(root+".time","w") as err:
    with subprocess.Popen(["/usr/bin/time","-l","perl","-e",'alarm 290; print STDERR "$$\\n"; exec @ARGV',"--","managym/target/release/examples/bench_"+binary,*args],stdout=out,stderr=subprocess.PIPE) as p:
        pid=p.stderr.readline().decode().strip()
        if int(seconds) and pid.isdigit():
            subprocess.run(["sample",pid,seconds,"1","-file",root+".sample"])
        err.write(pid+"\n"+p.stderr.read().decode())
        sys.exit(p.wait())
