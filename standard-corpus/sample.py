import re,html,time,sys,json,pathlib,subprocess
out=pathlib.Path(sys.argv[1]); UA="Mozilla/5.0 (research client)"
def get(url,path):
    if path.exists(): return path.read_bytes().decode('latin-1')
    time.sleep(5)
    b=subprocess.run(["curl","-s","-m","40","-A",UA,url],capture_output=True,check=True).stdout
    path.write_bytes(b); return b.decode('latin-1')
events=sys.argv[2:]
for e in events:
    t=get(f"https://www.mtgtop8.com/event?e={e}&f=ST",out/f"event_{e}.html")
    ids=list(dict.fromkeys(re.findall(rf'\?e={e}&d=(\d+)&f=ST',t)))[:16]
    print(e,len(ids),flush=True)
    for d in ids:
        get(f"https://www.mtgtop8.com/mtgo?d={d}",out/f"deck_{d}.txt")
