import re,html,time,sys,urllib.parse,collections,subprocess
UA="Mozilla/5.0 (research client)"
def post(params):
    time.sleep(5)
    return subprocess.run(["curl","-s","-m","40","-A",UA,"--data",urllib.parse.urlencode(params),"https://www.mtgtop8.com/search"],capture_output=True,check=True).stdout.decode('latin-1')
for lvl,start in (("P","01/09/2026"),("M","01/09/2026")):
    ev=collections.Counter(); page=1; total=None
    while True:
        s=post({"current_page":page,"format":"ST",f"compet_check[{lvl}]":1,"date_start":start})
        total=int(re.findall(r'(\d+) decks matching',s)[0])
        rows=re.findall(r'event\?e=(\d+)&f=ST>(.*?)</a>.*?(\d\d/\d\d/\d\d)',s,flags=re.S)
        for e,n,d in rows: ev[(e,html.unescape(n).strip(),d)]+=1
        if page*25>=total or not rows or page>=14: break
        page+=1
    print(lvl,total)
    for k,v in sorted(ev.items(),key=lambda kv:kv[0][2][6:]+kv[0][2][3:5]+kv[0][2][:2]): print("  ",k,v)
