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
OUTLAWS=["Assassin","Mercenary","Pirate","Rogue","Warlock"]
tok=lambda who:{"Matching":{"whose":{"controlled_by":who},"predicate":{"token":True}}}
new=[
card("kambal_profiteering_mayor","8cfd5a0f-8859-4272-a08f-13b788422f4c","Kambal, Profiteering Mayor","{1}{W}{B}",["Creature"],["Human","Advisor"],2,4,
 "Whenever one or more tokens your opponents control enter, for each of them, create a tapped token that's a copy of it. This ability triggers only once each turn.\nWhenever one or more tokens you control enter, each opponent loses 1 life and you gain 1 life.",["Legendary"],
 abilities=[trig({"when":"OnceEachTurn","condition":{"when":"EntersTheBattlefield","subject":tok("Opponent"),"per":"Batch"}},[{"effect":"CreateTokenCopy","of":"Remembered","tapped":True}]),
  trig({"when":"EntersTheBattlefield","subject":tok("You"),"per":"Batch"},[{"effect":"LoseLife","player":"EachOpponent","amount":1},{"effect":"GainLife","amount":1}])]),
card("kellan_the_kid","04dfbc4c-ab21-45db-bbd9-b9d245d60015","Kellan, the Kid","{G}{W}{U}",["Creature"],["Human","Faerie","Rogue"],3,3,
 "Flying, lifelink\nWhenever you cast a spell from anywhere other than your hand, you may cast a permanent spell with equal or lesser mana value from your hand without paying its mana cost. If you don't, you may put a land card from your hand onto the battlefield.",["Legendary"],
 keywords=["flying","lifelink"],
 abilities=[trig({"when":"Casts","who":"You","cast_outside_hand":True},[{"effect":"MayCast","from":"Hand","predicate":{"permanent":True},
   "mana_value":{"Below":{"value":"Arithmetic","op":"Add","left":{"value":"Property","of":"Triggering","property":"ManaValue"},"right":1}},"cost":"WithoutPayingManaCost",
   "if_none_cast":[{"effect":"SelectCards","from":{"Zone":"Hand"},"predicate":{"card_type":"Land"},"max":1,"effects":[{"effect":"Move","what":"Selected","to":"Battlefield"}]}]}])]),
card("laughing_jasper_flint","5df7fadd-33ea-4bf4-9122-362821ef96dc","Laughing Jasper Flint","{1}{B}{R}",["Creature"],["Lizard","Rogue"],4,3,
 "Creatures you control but don't own are Mercenaries in addition to their other types.\nAt the beginning of your upkeep, exile the top X cards of target opponent's library, where X is the number of outlaws you control. Until end of turn, you may cast spells from among those cards, and mana of any type can be spent to cast those spells.",["Legendary"],
 abilities=[trig({"when":"BeginningOf","step":"Upkeep","whose":"You"},[{"effect":"TargetClause","requirement":{"spec":{"players":"Opponent"},"min":1,"max":1},"effects":[
   {"effect":"Move","what":{"select":"LibraryTopOf","player":"Target","count":{"value":"Objects","of":{"select":"Each","clause":{"zones":["Battlefield"],"whose":{"controlled_by":"You"},"subtypes_any":OUTLAWS}}}},"to":"Exile"},
   {"effect":"GrantPlay","what":"Moved","until":"ThisTurn","terms":{"spending":"AnyType"}}]}])],
 statics=[{"static":"Continuous","scope":{"Matching":{"whose":{"controlled_by":"You","owned_by":"Opponent"},"predicate":{"card_type":"Creature"}}},"modifications":[{"AddSubtypes":["Mercenary"]}]}]),
card("lazav_familiar_stranger","00293326-3eb2-492c-b565-7abafa037d8c","Lazav, Familiar Stranger","{1}{U}{B}",["Creature"],["Shapeshifter"],1,4,
 "Whenever you commit a crime, put a +1/+1 counter on Lazav. Then you may exile a card from a graveyard. If a creature card was exiled this way, you may have Lazav become a copy of that card until end of turn. This ability triggers only once each turn. (Targeting opponents, anything they control, and/or cards in their graveyards is a crime.)",["Legendary"],
 abilities=[trig({"when":"OnceEachTurn","condition":{"when":"CommitsCrime","who":"You"}},[{"effect":"PutCounters","on":"This","kind":"plus_one_plus_one","amount":1},
  {"effect":"SelectCards","from":{"select":"Each","clause":{"zones":["Graveyard"]}},"max":1,"effects":[{"effect":"Move","what":"Selected","to":"Exile"},
   {"effect":"If","condition":{"if":"Compare","left":{"value":"Objects","of":{"select":"Matching","of":"Moved","predicate":{"card_type":"Creature"}}},"op":"Ge","right":1},
    "then":[{"effect":"May","effects":[{"effect":"BecomeCopy","what":"This","of":"Moved","duration":"EndOfTurn"}]}]}]}])]),
]
for c in new: assert c['key'] not in have,c['key']
cards+=new; cards.sort(key=lambda c:c['key'])
json.dump(cards,open(P,'w'),indent=2,ensure_ascii=False)
