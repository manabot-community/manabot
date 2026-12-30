import json,sys
P='managym/cards/data/otj.json'
cards=json.load(open(P))
have={c['key'] for c in cards}
crime={"if":"Compare","left":{"value":"TurnHistory","who":"You","count":"CrimesCommitted"},"op":"Ge","right":1}
etb={"when":"EntersTheBattlefield","subject":"This"}
def trig(cond,prog,**kw):
    d={"condition":cond,"program":prog};d.update(kw);return {"Triggered":d}
second={"when":"Casts","who":"You","nth":2}
outlaws=["Assassin","Mercenary","Pirate","Rogue","Warlock"]
def card(key,sid,name,cost,types,subs,p,t,text,sup=None,**kw):
    c={"key":"otj."+key,"scryfall_id":sid,"name":name,"mana_cost":cost}
    if sup:c["supertypes"]=sup
    c["types"]=types;c["subtypes"]=subs;c["power"]=p;c["toughness"]=t
    c.update(kw);c["text_box"]=text;return c
new=[
card("kraum_violent_cacophony","958a3e6b-7e20-40ea-8b2c-7c728934b5e5","Kraum, Violent Cacophony","{2}{U}{R}",["Creature"],["Zombie","Horror"],2,3,
 "Flying\nWhenever you cast your second spell each turn, put a +1/+1 counter on Kraum and draw a card.",["Legendary"],
 keywords=["flying"],abilities=[trig(second,[{"effect":"PutCounters","on":"This","kind":"plus_one_plus_one","amount":1},{"effect":"DrawCards","count":1}])]),
card("malcolm_the_eyes","480de469-3fac-4a2b-8dec-7899ce00551e","Malcolm, the Eyes","{U}{R}",["Creature"],["Siren","Pirate"],2,2,
 "Flying, haste\nWhenever you cast your second spell each turn, investigate. (Create a Clue token. It's an artifact with \"{2}, Sacrifice this token: Draw a card.\")",["Legendary"],
 keywords=["flying","haste"],abilities=[trig(second,[{"effect":"Investigate","token":"token.clue"}])]),
card("iron_fist_pulverizer","cd7f984a-0b56-45df-958d-6178e4da61ed","Iron-Fist Pulverizer","{4}{R}",["Creature"],["Giant","Warrior"],4,5,
 "Reach\nWhenever you cast your second spell each turn, this creature deals 2 damage to target opponent. Scry 1. (Look at the top card of your library. You may put that card on the bottom.)",
 keywords=["reach"],abilities=[trig(second,[{"effect":"TargetClause","requirement":{"spec":{"players":"Opponent"},"min":1,"max":1},"effects":[{"effect":"DealDamage","amount":2,"what":"Target"}]},{"effect":"Scry","count":1}])]),
card("outlaw_medic","2feaa51e-47fb-4849-b420-ee7278f3489a","Outlaw Medic","{1}{W}",["Creature"],["Human","Rogue"],1,3,
 "Lifelink\nWhen this creature dies, draw a card.",keywords=["lifelink"],abilities=[trig({"when":"Dies","subject":"This"},[{"effect":"DrawCards","count":1}])]),
card("nezumi_linkbreaker","6dd0095b-6136-4368-94cb-4c82621aaf37","Nezumi Linkbreaker","{B}",["Creature"],["Rat","Warlock"],1,1,
 "When this creature dies, create a 1/1 red Mercenary creature token with \"{T}: Target creature you control gets +1/+0 until end of turn. Activate only as a sorcery.\"",
 abilities=[trig({"when":"Dies","subject":"This"},[{"effect":"CreateToken","token":"token.mercenary_1_1_r","count":1}])]),
card("oasis_gardener","ee0dc663-4bfb-46d4-af79-d0143c799487","Oasis Gardener","{3}",["Artifact","Creature"],["Scarecrow"],2,2,
 "When this creature enters, you gain 2 life.\n{T}: Add one mana of any color.",
 abilities=[trig(etb,[{"effect":"GainLife","amount":2}])],
 activated_abilities=[{"costs":[{"cost":"Object","what":"This","how":"Tapped"}],"mana_cost":"{0}","effects":[{"effect":"ChooseOne","options":[[{"effect":"AddMana","mana":"{%s}"%x}] for x in "WUBRG"]}]}]),
card("marauding_sphinx","34071884-c5b6-42c0-9eb3-9f32910c29d8","Marauding Sphinx","{3}{U}{U}",["Creature"],["Sphinx","Rogue"],3,5,
 "Flying, vigilance, ward {2}\nWhenever you commit a crime, surveil 2. This ability triggers only once each turn. (Targeting opponents, anything they control, and/or cards in their graveyards is a crime.)",
 keywords=["flying","vigilance"],abilities=[trig({"when":"OnceEachTurn","condition":{"when":"CommitsCrime","who":"You"}},[{"effect":"Surveil","count":2}])],statics=[{"Ward":{"Mana":"{2}"}}]),
card("omenport_vigilante","7ecd8b6f-b9aa-466a-909c-3209beef8244","Omenport Vigilante","{1}{W}",["Creature"],["Human","Mercenary"],2,2,
 "This creature has double strike as long as you've committed a crime this turn. (Targeting opponents, anything they control, and/or cards in their graveyards is a crime.)",
 statics=[{"static":"Continuous","scope":"This","condition":crime,"modifications":[{"AddKeywords":["double_strike"]}]}]),
card("mine_raider","19cfacff-e884-4954-aa6b-ed56ca942bf2","Mine Raider","{2}{R}",["Creature"],["Human","Rogue"],3,2,
 "Trample\nWhen this creature enters, if you control another outlaw, create a Treasure token. (Assassins, Mercenaries, Pirates, Rogues, and Warlocks are outlaws. A Treasure token is an artifact with \"{T}, Sacrifice this token: Add one mana of any color.\")",
 keywords=["trample"],abilities=[trig(etb,[{"effect":"CreateToken","token":"token.treasure","count":1}],intervening_if={"if":"Compare","left":{"value":"Objects","of":{"select":"Each","clause":{"zones":["Battlefield"],"whose":{"controlled_by":"You"},"subtypes_any":outlaws},"except":"This"}},"op":"Ge","right":1})]),
card("nimble_brigand","73c74d48-362d-4c3b-9ff7-39bdd19657a6","Nimble Brigand","{2}{U}",["Creature"],["Human","Rogue"],1,3,
 "This creature can't be blocked if you've committed a crime this turn. (Targeting opponents, anything they control, and/or cards in their graveyards is a crime.)\nWhenever this creature deals combat damage to a player, draw a card.",
 abilities=[trig({"when":"DealsCombatDamage","subject":"This","to":"AnyPlayer","per":"Object"},[{"effect":"DrawCards","count":1}])],
 statics=[{"static":"Restriction","scope":"This","kind":"CantBeBlocked","unless":{**crime,"op":"Lt"}}]),
card("loan_shark","49f12760-ff07-4c9f-a7a9-1e64bd3a9adf","Loan Shark","{3}{U}",["Creature"],["Shark","Rogue"],3,4,
 "When this creature enters, if you've cast two or more spells this turn, draw a card.\nPlot {3}{U} (You may pay {3}{U} and exile this card from your hand. Cast it as a sorcery on a later turn without paying its mana cost. Plot only as a sorcery.)",
 abilities=[trig(etb,[{"effect":"DrawCards","count":1}],intervening_if={"if":"Compare","left":{"value":"TurnHistory","who":"You","count":"SpellsCast"},"op":"Ge","right":2})],statics=[{"Plot":"{3}{U}"}]),
]
for c in new:
    assert c['key'] not in have,c['key']
cards+=new
cards.sort(key=lambda c:c['key'])
json.dump(cards,open(P,'w'),indent=2,ensure_ascii=False)
