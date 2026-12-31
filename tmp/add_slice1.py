import gzip,json
SNAP="/Users/jack/Library/Application Support/Manabot/coverage-inputs/default-cards-2026-12-18.jsonl.gz"
batch={l.split('\t')[3]:l.split('\t')[0] for l in open('.lf/scratch/batch.tsv').read().splitlines()[1:]}
sid={}
for l in gzip.open(SNAP,'rt'):
    c=json.loads(l)
    if c.get('set')=='lci' and c.get('oracle_id') in batch.values():
        sid.setdefault(c['name'],c['id'])
CD="Compare"
def desc_count():
    return {"value":"Objects","of":{"select":"Each","clause":{"zones":["Graveyard"],"whose":{"owned_by":"You"},"card_types_any":["Artifact","Battle","Creature","Enchantment","Land","Planeswalker"]}}}
def descend(n): return {"if":"Compare","left":desc_count(),"op":"Ge","right":n}
def mana(c): return {"effect":"AddMana","mana":c}
dsc=[{"cost":"Object","what":"This","how":"Discarded"}]
def land_cycling(sub):
    return {"costs":dsc,"zone":"Hand","cycling":True,"mana_cost":"{2}","effects":[{"effect":"SelectCards","from":{"Zone":"Library"},"predicate":{"subtype":sub},"max":1,"effects":[{"effect":"Move","what":"Selected","to":"Hand"},"ShuffleLibrary"],"if_declined":["ShuffleLibrary"]}]}
atk=lambda subj="This": {"when":"Attacks","subject":subj,"per":"Object","attackers":"Any"}
etb={"when":"EntersTheBattlefield","subject":"This"}
cards=[]
def add(name,mc,types,sub,p,t,text,**kw):
    d={"key":"lci."+name.lower().replace(",","").replace("'","").replace("-","_").replace(" ","_"),"scryfall_id":sid[name],"name":name,"mana_cost":mc,"types":types}
    if kw.pop("legend",False): d["supertypes"]=["Legendary"]
    d["subtypes"]=sub; d["power"]=p; d["toughness"]=t
    d.update(kw); d["text_box"]=text; cards.append(d)
add("Screaming Phantom","{2}{B}",["Creature"],["Spirit"],2,2,"Flying\nWhenever this creature attacks, mill a card. (Put the top card of your library into your graveyard.)",
    keywords=["flying"],abilities=[{"Triggered":{"condition":atk(),"program":[{"effect":"MillCards","count":1}]}}])
jock=lambda who,cond: {"Triggered":{"condition":{"when":"Casts","who":who},"intervening_if":cond,"program":[{"effect":"DealDamage","amount":4,"what":{"Players":"TriggeringPlayer"}}]}}
add("Scytheclaw Raptor","{2}{R}",["Creature"],["Dinosaur"],4,3,"Whenever a player casts a spell, if it's not their turn, this creature deals 4 damage to them.",
    notes=["\"if it's not their turn\": the caster is the controller (not YourTurn) or an opponent (YourTurn)."],
    abilities=[jock("You",{"Not":"YourTurn"}),jock("Opponent","YourTurn")])
add("Seeker of Sunlight","{G}",["Creature"],["Merfolk","Scout"],1,1,"{2}{G}: This creature explores. Activate only as a sorcery. (Reveal the top card of your library. Put that card into your hand if it's a land. Otherwise, put a +1/+1 counter on this creature, then put the card back or put it into your graveyard.)",
    activated_abilities=[{"mana_cost":"{2}{G}","restrictions":{"sorcery_timing":True},"effects":[{"effect":"Explore","what":"This"}]}])
add("Seismic Monstrosaur","{4}{R}{R}",["Creature"],["Dinosaur"],6,5,"Trample\n{2}{R}, Sacrifice a land: Draw a card.\nMountaincycling {2} ({2}, Discard this card: Search your library for a Mountain card, reveal it, put it into your hand, then shuffle.)",
    keywords=["trample"],activated_abilities=[{"costs":[{"cost":"Sacrifice","predicate":{"card_type":"Land"}}],"mana_cost":"{2}{R}","effects":[{"effect":"DrawCards","count":1}]},land_cycling("Mountain")])
add("Shipwreck Sentry","{1}{U}",["Creature"],["Human","Pirate"],3,3,"Defender\nAs long as an artifact entered the battlefield under your control this turn, this creature can attack as though it didn't have defender.",
    keywords=["defender"],statics=[{"static":"CreatureRule","scope":"This","rule":"AttacksDespiteDefender","condition":{"if":"Compare","left":{"value":"PermanentsEnteredThisTurn","predicate":{"card_type":"Artifact"}},"op":"Ge","right":1}}])
cave={"subtype":"Cave"}
add("Sinuous Benthisaur","{5}{U}",["Creature"],["Dinosaur"],4,4,"When this creature enters, look at the top X cards of your library, where X is the number of Caves you control plus the number of Cave cards in your graveyard. Put two of those cards into your hand and the rest on the bottom of your library in a random order.",
    abilities=[{"Triggered":{"condition":etb,"program":[{"effect":"SelectCards","from":{"LibraryTop":{"value":"Arithmetic","op":"Add",
      "left":{"value":"Objects","of":{"select":"Each","clause":{"zones":["Battlefield"],"whose":{"controlled_by":"You"},**cave}}},
      "right":{"value":"Objects","of":{"select":"Each","clause":{"zones":["Graveyard"],"whose":{"owned_by":"You"},**cave}}}}},
      "min":2,"max":2,"effects":[{"effect":"Move","unrevealed":True,"what":"Selected","to":"Hand"},{"effect":"Move","library_end":"BottomRandom","what":"Unselected","to":"Library"}]}]}}])
add("Skullcap Snail","{1}{B}",["Creature"],["Fungus","Snail"],1,1,"When this creature enters, target opponent exiles a card from their hand.",
    abilities=[{"Triggered":{"condition":etb,"program":[{"effect":"TargetClause","requirement":{"spec":{"players":"Opponent"},"min":1,"max":1},"effects":[{"effect":"ForPlayer","player":"Target","effects":[{"effect":"SelectCards","from":{"Zone":"Hand"},"min":1,"max":1,"effects":[{"effect":"Move","what":"Selected","to":"Exile"}]}]}]}]}}])
add("Soaring Sandwing","{4}{W}{W}",["Creature"],["Dinosaur"],3,5,"Flying\nWhen this creature enters, you gain 3 life.\nPlainscycling {2} ({2}, Discard this card: Search your library for a Plains card, reveal it, put it into your hand, then shuffle.)",
    keywords=["flying"],abilities=[{"Triggered":{"condition":etb,"program":[{"effect":"GainLife","amount":3}]}}],activated_abilities=[land_cycling("Plains")])
add("Soulcoil Viper","{2}{B}",["Creature"],["Snake"],2,3,"{B}, {T}, Sacrifice this creature: Return target creature card from your graveyard to the battlefield with a finality counter on it. Activate only as a sorcery. (If a creature with a finality counter on it would die, exile it instead.)",
    activated_abilities=[{"costs":[{"cost":"Object","what":"This","how":"Tapped"},{"cost":"Sacrifice","what":"This"}],"mana_cost":"{B}","restrictions":{"sorcery_timing":True},
      "effects":[{"effect":"TargetClause","requirement":{"spec":{"zones":["Graveyard"],"whose":{"owned_by":"You"},"card_type":"Creature"},"min":1,"max":1},"effects":[{"effect":"Move","what":"Target","to":"Battlefield","with_counters":[{"kind":"finality"}]}]}]}])
add("Staunch Crewmate","{1}{U}",["Creature"],["Human","Pirate"],2,1,"When this creature enters, look at the top four cards of your library. You may reveal an artifact or Pirate card from among them and put it into your hand. Put the rest on the bottom of your library in a random order.",
    abilities=[{"Triggered":{"condition":etb,"program":[{"effect":"SelectCards","from":{"LibraryTop":4},"predicate":{"any_of":[{"card_type":"Artifact"},{"subtype":"Pirate"}]},"max":1,
      "effects":[{"effect":"Reveal","what":"Selected"},{"effect":"Move","what":"Selected","to":"Hand"},{"effect":"Move","library_end":"BottomRandom","what":"Unselected","to":"Library"}],
      "if_declined":[{"effect":"Move","library_end":"BottomRandom","what":"Unselected","to":"Library"}]}]}}])
add("Stinging Cave Crawler","{2}{B}",["Creature"],["Insect","Horror"],1,3,"Deathtouch\nDescend 4 — Whenever this creature attacks, if there are four or more permanent cards in your graveyard, you draw a card and you lose 1 life.",
    keywords=["deathtouch"],abilities=[{"Triggered":{"condition":atk(),"intervening_if":descend(4),"program":[{"effect":"DrawCards","count":1},{"effect":"LoseLife","player":"You","amount":1}]}}])
add("Sunshot Militia","{1}{R}",["Creature"],["Human","Soldier"],1,3,"Tap two untapped artifacts and/or creatures you control: This creature deals 1 damage to each opponent. Activate only as a sorcery.",
    activated_abilities=[{"costs":[{"Tap":[{"predicate":{"card_types_any":["Artifact","Creature"]},"count":2},"Printed"]}],"mana_cost":"{0}","restrictions":{"sorcery_timing":True},"effects":[{"effect":"DealDamage","amount":1,"what":{"Players":"EachOpponent"}}]}])
add("Tendril of the Mycotyrant","{1}{G}",["Creature"],["Fungus","Wizard"],2,2,"{5}{G}{G}: Put seven +1/+1 counters on target noncreature land you control. It becomes a 0/0 Fungus creature with haste. It's still a land.",
    activated_abilities=[{"mana_cost":"{5}{G}{G}","effects":[{"effect":"TargetClause","requirement":{"spec":{"zones":["Battlefield"],"whose":{"controlled_by":"You"},"card_type":"Land","none_of":[{"card_type":"Creature"}]},"min":1,"max":1},"effects":[
      {"effect":"PutCounters","on":"Target","kind":"plus_one_plus_one","amount":7},
      {"effect":"ApplyContinuous","affected":"Target","modification":"BecomeCreature","duration":"Indefinite"},
      {"effect":"ApplyContinuous","affected":"Target","modification":{"AddSubtypes":["Fungus"]},"duration":"Indefinite"},
      {"effect":"ApplyContinuous","affected":"Target","modification":{"SetBasePt":{"power":0,"toughness":0}},"duration":"Indefinite"},
      {"effect":"ApplyContinuous","affected":"Target","modification":{"AddKeywords":["haste"]},"duration":"Indefinite"}]}]}])
add("The Ancient One","{U}{B}",["Creature"],["Spirit","God"],8,8,"Descend 8 — The Ancient One can't attack or block unless there are eight or more permanent cards in your graveyard.\n{2}{U}{B}: Draw a card, then discard a card. When you discard a card this way, target player mills cards equal to its mana value.",
    legend=True,statics=[{"static":"Restriction","scope":"This","kind":"CantAttackOrBlock","unless":descend(8)}],
    activated_abilities=[{"mana_cost":"{2}{U}{B}","effects":[{"effect":"DrawCards","count":1},{"effect":"Discard"},{"effect":"If","condition":{"if":"CardsThisWayMatch"},"then":[{"effect":"WhenYouDo","x":{"value":"Property","of":"CardsThisWay","property":"ManaValue"},"program":[{"effect":"TargetClause","requirement":{"spec":{"players":"AnyPlayer"},"min":1,"max":1},"effects":[{"effect":"MillCards","player":"Target","count":"X"}]}]}]}]}])
add("Thousand Moons Crackshot","{1}{W}",["Creature"],["Human","Soldier"],2,2,"Whenever this creature attacks, you may pay {2}{W}. When you do, tap target creature.",
    abilities=[{"Triggered":{"condition":atk(),"program":[{"effect":"OptionalPayment","cost":{"Mana":"{2}{W}"},"if_paid":[{"effect":"WhenYouDo","program":[{"effect":"TargetClause","requirement":{"spec":{"zones":["Battlefield"],"card_type":"Creature"},"min":1,"max":1},"effects":[{"effect":"Tap","what":"Target"}]}]}]}]}}])
p='managym/cards/data/lci.json'
d=json.load(open(p))
have={c['key'] for c in d}
for c in cards:
    assert c['key'] not in have,c['key']
d+=cards; d.sort(key=lambda c:c['key'])
json.dump(d,open(p,'w'),indent=1,ensure_ascii=False)
print(len(cards))
