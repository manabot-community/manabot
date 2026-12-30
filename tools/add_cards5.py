import json
P='managym/cards/data/otj.json'
cards=json.load(open(P)); have={c['key'] for c in cards}
nc={"none_of":[{"card_type":"Creature"}]}
def trig(who):
    return {"Triggered":{"condition":{"when":"Casts","who":who,"predicate":nc},
     "program":[{"effect":"DealDamage","amount":{"value":"SpellsCastThisTurn","who":who,"predicate":nc},"what":{"Players":"TriggeringPlayer"}}]}}
c={"key":"otj.magebane_lizard","scryfall_id":"62e12566-375f-4f31-aa91-1b13a96d9ece","name":"Magebane Lizard","mana_cost":"{1}{R}","types":["Creature"],"subtypes":["Lizard"],"power":1,"toughness":4,
 "abilities":[trig("You"),trig("Opponent")],
 "text_box":"Whenever a player casts a noncreature spell, this creature deals damage to that player equal to the number of noncreature spells they've cast this turn."}
assert c['key'] not in have
cards.append(c); cards.sort(key=lambda c:c['key'])
json.dump(cards,open(P,'w'),indent=2,ensure_ascii=False)
