import gzip,json
SNAP="/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"
batch={l.split('\t')[3]:l.split('\t')[0] for l in open('.lf/scratch/batch.tsv').read().splitlines()[1:]}
sid={}
for l in gzip.open(SNAP,'rt'):
    c=json.loads(l)
    if c.get('set')=='lci' and c.get('oracle_id') in batch.values():
        sid.setdefault(c['name'],c['id'])
def objs(clause): return {"value":"Objects","of":{"select":"Each","clause":clause}}
def desc_count(): return {"value":"Objects","of":{"select":"Each","clause":{"zones":["Graveyard"],"whose":{"owned_by":"You"},"card_types_any":["Artifact","Battle","Creature","Enchantment","Land","Planeswalker"]}}}
descend8={"if":"Compare","left":desc_count(),"op":"Ge","right":8}
descended={"if":"Compare","left":{"value":"TurnHistory","who":"You","count":"Descended"},"op":"Ge","right":1}
etb={"when":"EntersTheBattlefield","subject":"This"}
atk={"when":"Attacks","subject":"This","per":"Object","attackers":"Any"}
endstep={"when":"BeginningOf","step":"End","whose":"You"}
cards=[]
def add(name,mc,types,sub,p,t,text,**kw):
    d={"key":"lci."+name.lower().replace(",","").replace("'","").replace("-","_").replace(" ","_"),"scryfall_id":sid[name],"name":name,"mana_cost":mc,"types":types}
    if kw.pop("legend",False): d["supertypes"]=["Legendary"]
    d["subtypes"]=sub
    if p is not None: d["power"]=p; d["toughness"]=t
    d.update(kw); d["text_box"]=text; cards.append(d)
fungus_tok={"effect":"CreateToken","token":"token.fungus_1_1_b_cant_block","count":2}
add("Synapse Necromage","{2}{B}",["Creature"],["Fungus","Wizard"],3,1,"When this creature dies, create two 1/1 black Fungus creature tokens with \"This token can't block.\"",
    abilities=[{"Triggered":{"condition":{"when":"Dies","subject":"This"},"program":[fungus_tok]}}])
cnt=objs({"zones":["Battlefield"],"whose":{"controlled_by":"You"},"card_type":"Creature","subtypes_any":["Fungus","Saproling"]})
add("The Mycotyrant","{1}{B}{G}",["Creature"],["Elder","Fungus"],None,None,"Trample\nThe Mycotyrant's power and toughness are each equal to the number of creatures you control that are Fungi and/or Saprolings.\nAt the beginning of your end step, create X 1/1 black Fungus creature tokens with \"This token can't block,\" where X is the number of times you descended this turn. (You descend each time a permanent card is put into your graveyard from anywhere.)",
    legend=True,keywords=["trample"],
    statics=[{"static":"Continuous","scope":"This","characteristic_defining":True,"modifications":[{"SetBasePt":{"power":cnt,"toughness":cnt}}]}],
    abilities=[{"Triggered":{"condition":endstep,"program":[{"effect":"CreateToken","token":"token.fungus_1_1_b_cant_block","count":{"value":"TurnHistory","who":"You","count":"Descended"}}]}}])
add("Thousand Moons Infantry","{2}{W}",["Creature"],["Human","Soldier"],2,4,"Untap this creature during each other player's untap step.",statics=["UntapsDuringOtherUntapSteps"])
gnome={"effect":"CreateToken","token":"token.gnome_1_1_c_artifact","count":{"value":"Property","of":"This","property":"Power"}}
add("Threefold Thunderhulk","{7}",["Artifact","Creature"],["Gnome"],0,0,"This creature enters with three +1/+1 counters on it.\nWhenever this creature enters or attacks, create a number of 1/1 colorless Gnome artifact creature tokens equal to its power.\n{2}, Sacrifice another artifact: Put a +1/+1 counter on this creature.",
    replacement_effects=[{"replace":"EntersWithCounters","on":"This","kind":"plus_one_plus_one","count":3}],
    abilities=[{"Triggered":{"condition":{"AnyOf":[etb,atk]},"program":[gnome]}}],
    activated_abilities=[{"costs":[{"cost":"Sacrifice","predicate":{"card_type":"Artifact"},"another":True}],"mana_cost":"{2}","effects":[{"effect":"PutCounters","on":"This","kind":"plus_one_plus_one","amount":1}]}])
add("Uchbenbak, the Great Mistake","{3}{U}{B}",["Creature"],["Skeleton","Horror"],6,4,"Vigilance, menace\nDescend 8 — {4}{U}{B}: Return this card from your graveyard to the battlefield with a finality counter on it. Activate only if there are eight or more permanent cards in your graveyard and only as a sorcery. (If a creature with a finality counter on it would die, exile it instead.)",
    legend=True,keywords=["vigilance","menace"],
    activated_abilities=[{"zone":"Graveyard","mana_cost":"{4}{U}{B}","restrictions":{"sorcery_timing":True,"condition":descend8},"effects":[{"effect":"Move","what":"This","to":"Battlefield","with_counters":[{"kind":"finality"}]}]}])
eot=lambda who,mod:{"effect":"ApplyContinuous","affected":who,"modification":mod,"duration":"EndOfTurn"}
add("Vanguard of the Rose","{1}{W}",["Creature"],["Vampire","Knight"],3,1,"{1}, Sacrifice another creature or artifact: This creature gains indestructible until end of turn. Tap it.",
    activated_abilities=[{"costs":[{"cost":"Sacrifice","predicate":{"card_types_any":["Artifact","Creature"]},"another":True}],"mana_cost":"{1}","effects":[eot("This",{"AddKeywords":["indestructible"]}),{"effect":"Tap","what":"This"}]}])
add("Vito's Inquisitor","{3}{B}",["Creature"],["Vampire","Knight"],3,3,"{B}, Sacrifice another creature or artifact: Put a +1/+1 counter on this creature. It gains menace until end of turn.",
    activated_abilities=[{"costs":[{"cost":"Sacrifice","predicate":{"card_types_any":["Artifact","Creature"]},"another":True}],"mana_cost":"{B}","effects":[{"effect":"PutCounters","on":"This","kind":"plus_one_plus_one","amount":1},eot("This",{"AddKeywords":["menace"]})]}])
add("Vito, Fanatic of Aclazotz","{2}{W}{B}",["Creature"],["Vampire","Demon"],4,4,"Flying\nWhenever you sacrifice another permanent, you gain 2 life if this is the first time this ability has resolved this turn. If it's the second time, each opponent loses 2 life. If it's the third time, create a 4/3 white and black Vampire Demon creature token with flying.",
    legend=True,keywords=["flying"],
    abilities=[{"Triggered":{"condition":{"when":"Sacrificed","subject":{"Matching":{"whose":{"controlled_by":"You"},"another":True}}},"program":[
      {"effect":"OnNthResolutionThisTurn","n":1,"then":{"effect":"GainLife","amount":2}},
      {"effect":"OnNthResolutionThisTurn","n":2,"then":{"effect":"LoseLife","player":"EachOpponent","amount":2}},
      {"effect":"OnNthResolutionThisTurn","n":3,"then":{"effect":"CreateToken","token":"token.vampire_demon_4_3_wb_flying","count":1}}]}}])
add("Volatile Wanderglyph","{1}{R}",["Artifact","Creature"],["Golem"],2,2,"Whenever this creature becomes tapped, you may discard a card. If you do, draw a card.",
    abilities=[{"Triggered":{"condition":{"when":"BecomesTapped","subject":"This"},"program":[{"effect":"OptionalPayment","cost":"Discard","if_paid":[{"effect":"DrawCards","count":1}]}]}}])
add("Waterwind Scout","{2}{U}",["Creature"],["Merfolk","Scout"],2,2,"Flying\nWhen this creature enters, create a Map token. (It's an artifact with \"{1}, {T}, Sacrifice this token: Target creature you control explores. Activate only as a sorcery.\")",
    keywords=["flying"],abilities=[{"Triggered":{"condition":etb,"program":[{"effect":"CreateToken","token":"token.map","count":1}]}}])
add("Waylaying Pirates","{3}{U}",["Creature"],["Human","Pirate"],3,3,"When this creature enters, if you control an artifact, tap target artifact or creature an opponent controls and put a stun counter on it. (If a permanent with a stun counter would become untapped, remove one from it instead.)",
    abilities=[{"Triggered":{"condition":etb,"intervening_if":{"if":"Compare","left":objs({"zones":["Battlefield"],"whose":{"controlled_by":"You"},"card_type":"Artifact"}),"op":"Ge","right":1},"program":[
      {"effect":"TargetClause","requirement":{"spec":{"zones":["Battlefield"],"whose":{"controlled_by":"Opponent"},"card_types_any":["Artifact","Creature"]},"min":1,"max":1},"effects":[
        {"effect":"Tap","what":"Target"},{"effect":"PutCounters","on":"Target","kind":"stun","amount":1}]}]}}])
add("Zoyowa Lava-Tongue","{B}{R}",["Creature"],["Goblin","Warlock"],2,2,"Deathtouch\nAt the beginning of your end step, if you descended this turn, each opponent may discard a card or sacrifice a permanent of their choice. Zoyowa deals 3 damage to each opponent who didn't. (You descended if a permanent card was put into your graveyard from anywhere.)",
    legend=True,keywords=["deathtouch"],
    abilities=[{"Triggered":{"condition":endstep,"intervening_if":descended,"program":[{"effect":"ForPlayer","player":"EachOpponent","effects":[
      {"effect":"OptionalPayment","cost":{"AnyOf":[{"cost":"Sacrifice"},"Discard"]},"if_declined":[{"effect":"DealDamage","amount":3,"what":{"Players":"You"}}]}]}]}}])
p='managym/cards/data/lci.json'
d=json.load(open(p)); have={c['key'] for c in d}
for c in cards: assert c['key'] not in have,c['key']
d+=cards; d.sort(key=lambda c:c['key'])
json.dump(d,open(p,'w'),indent=1,ensure_ascii=False)
tp='managym/cards/data/tokens.json'
t=json.load(open(tp))
tok={"key":"token.fungus_1_1_b_cant_block","scryfall_id":"73ff66e3-ea24-4542-887f-c41abb1759e6","name":"Fungus Token","color_override":["Black"],"types":["Creature"],"subtypes":["Fungus"],"power":1,"toughness":1,"statics":[{"static":"Restriction","scope":"This","kind":"CantBlock"}],"text_box":"This token can't block."}
assert all(x['key']!=tok['key'] for x in t)
i=next(i for i,x in enumerate(t) if x['key']=="token.fungus_dinosaur_0_0_g"); t.insert(i,tok)
json.dump(t,open(tp,'w'),indent=1,ensure_ascii=False)
print(len(cards))
