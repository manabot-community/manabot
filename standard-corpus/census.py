import re,json,sys,pathlib,collections,html
out=pathlib.Path(sys.argv[1])
names=set(json.load(open(sys.argv[2]))["names"])
low={n.lower():n for n in names}
faces={}
for n in names:
    for f in n.split(" // "): faces.setdefault(f.lower(),n)
BASIC={"plains","island","swamp","mountain","forest","wastes"}
def has(n):
    k=n.lower().strip()
    return k in low or k in faces or k.split(" / ")[0] in faces or k in BASIC
tier={"93781":("Worlds",4),"94246":("Showcase Challenge",2),"93995":("RC Super Qualifier",2),"95255":("Showcase Qualifier",2),"95486":("Challenge 32",1),"95253":("Challenge 32",1)}
decks=[]
for e,(label,w) in tier.items():
    t=(out/f"event_{e}.html").read_bytes().decode('latin-1')
    ids=list(dict.fromkeys(re.findall(rf'\?e={e}&d=(\d+)&f=ST',t)))[:16]
    for d in ids:
        m=re.search(rf'\?e={e}&d={d}&f=ST[^>]*>([^<]+)</a>',t)
        txt=(out/f"deck_{d}.txt").read_text(encoding='latin-1')
        main,side=txt.split("Sideboard") if "Sideboard" in txt else (txt,"")
        cards=lambda s:{m.group(2).strip():int(m.group(1)) for m in re.finditer(r'^(\d+) (.+)$',s,flags=re.M)}
        mc,sc=cards(main),cards(side)
        decks.append(dict(e=e,d=d,w=w,label=label,name=html.unescape(m.group(1)) if m else "?",main=mc,side=sc,miss=[c for c in mc if not has(c)],smiss=[c for c in sc if not has(c)],n=sum(mc.values())))
print(len(decks),"decks; maindeck sizes",collections.Counter(d["n"] for d in decks))
W=sum(d["w"] for d in decks)
for scope in ("main","main+side"):
    print(scope)
    for k in (0,1,2,4):
        ok=[d for d in decks if len(d["miss"])+(len(d["smiss"]) if scope!="main" else 0)<=k]
        print(f"  <={k} missing: {len(ok)}/{len(decks)} decks = {len(ok)/len(decks):.1%}; weighted {sum(d['w'] for d in ok)/W:.1%}")
mw=collections.Counter(); mc=collections.Counter()
for d in decks:
    for c in d["miss"]: mw[c]+=d["w"]; mc[c]+=1
print(len(mw),"distinct missing maindeck cards")
for c,w in mw.most_common(45): print(f"  {w/W:6.1%} w  {mc[c]:3d} decks  {c}")
print("playable today:",[(d["label"],d["name"]) for d in decks if not d["miss"]])
print("by event:",{l:(sum(1 for d in decks if d["label"]==l and not d["miss"]),sum(1 for d in decks if d["label"]==l)) for l in {d["label"] for d in decks}})
json.dump(decks,open(out/"sample_census.json","w"))
