import json
P='managym/cards/data/otj.json'
cards=json.load(open(P)); have={c['key'] for c in cards}
def trig(cond,prog,**kw):
    d={"condition":cond,"program":prog};d.update(kw);return {"Triggered":d}
def card(key,sid,name,cost,types,subs,p,t,text,sup=None,**kw):
    c={"key":"otj."+key,"scryfall_id":sid,"name":name,"mana_cost":cost}
    if sup:c["supertypes"]=sup
    c["types"]=types;c["subtypes"]=subs;c["power"]=p;c["toughness"]=t
    c.update(kw);c["text_box"]=text;return c
new=[
card("kaervek_the_punisher","7f3affc1-be42-48c7-89ff-b59550ff278c","Kaervek, the Punisher","{1}{B}{B}",["Creature"],["Human","Warlock"],3,3,
 "Whenever you commit a crime, exile up to one target black card from your graveyard and copy it. You may cast the copy. If you do, you lose 2 life. (Targeting opponents, anything they control, and/or cards in their graveyards is a crime. Copies of permanent spells become tokens.)",["Legendary"],
 abilities=[trig({"when":"CommitsCrime","who":"You"},[{"effect":"TargetClause","requirement":{"spec":{"zones":["Graveyard"],"whose":{"owned_by":"You"},"colors_any":["Black"]},"min":0,"max":1},"effects":[
  {"effect":"Move","what":"Targets","to":"Exile"},
  {"effect":"MayCast","from":{"CopiesOf":"Moved"},"cost":"Normal","if_cast":[{"effect":"LoseLife","player":"You","amount":2}]}]}])]),
card("lilah_undefeated_slickshot","e21f90ea-5934-4757-8515-38ef116afac1","Lilah, Undefeated Slickshot","{1}{U}{R}",["Creature"],["Human","Rogue"],3,3,
 "Prowess (Whenever you cast a noncreature spell, this creature gets +1/+1 until end of turn.)\nWhenever you cast a multicolored instant or sorcery spell from your hand, exile that spell instead of putting it into your graveyard as it resolves. If you do, it becomes plotted. (You may cast it as a sorcery on a later turn without paying its mana cost.)",["Legendary"],
 keywords=["prowess"],
 abilities=[trig({"when":"Casts","who":"You","predicate":{"card_types_any":["Instant","Sorcery"],"min_colors":2},"cast_from":"Hand"},[{"effect":"ApplyContinuous","affected":"Triggering","modification":{"Replacement":{"replace":"ExileOnResolve","plotted":True}},"duration":"Indefinite"}])]),
]
for c in new: assert c['key'] not in have,c['key']
cards+=new; cards.sort(key=lambda c:c['key'])
json.dump(cards,open(P,'w'),indent=2,ensure_ascii=False)
