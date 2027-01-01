import json,sys
SCRY=json.load(open('.lf/scratch/scry.json'))
def add(setn,key,sid,types,spell_effects,statics=None,subtypes=None):
    s=SCRY[sid]
    c={"key":key,"scryfall_id":sid,"name":s['name']}
    if s['mana_cost']: c["mana_cost"]=s['mana_cost']
    c["types"]=types
    if subtypes: c["subtypes"]=subtypes
    c["spell_effects"]=spell_effects
    if statics: c["statics"]=statics
    c["text_box"]=s['oracle_text']
    p=f'managym/cards/data/{setn}.json'
    d=json.load(open(p))
    d=[x for x in d if x['key']!=key]+[c]
    d.sort(key=lambda x:x['key'])
    json.dump(d,open(p,'w'),indent=1,ensure_ascii=False)
def tc(spec,effects):
    return {"effect":"TargetClause","requirement":{"spec":spec,"min":1,"max":1},"effects":effects}
BF=["Battlefield"]
def dmg(n): return {"effect":"DealDamage","amount":n,"what":"Target"}
def ifm(pred,then,other=None):
    e={"effect":"If","condition":{"if":"TargetMatches","predicate":pred},"then":then}
    if other: e["otherwise"]=other
    return e
CP=["Creature","Planeswalker"]
add('ths','ths.anger_of_the_gods','90795891-5e67-47c0-8d52-a5e5c5a9ef81',["Sorcery"],[
 {"effect":"DealDamage","amount":3,"what":{"select":"Each","clause":{"zones":BF,"card_type":"Creature"}}},
 {"effect":"ApplyContinuous","affected":{"select":"Matching","of":"DamagedThisWay","predicate":{"card_type":"Creature"}},
  "modification":{"Replacement":{"replace":"GraveyardInstead","what":"ThisPermanent","to":"Exile"}},"duration":"EndOfTurn"}])
add('hou','hou.chandras_defeat','f38c6613-b1f7-4b38-b956-7860d041e593',["Instant"],[
 tc({"zones":BF,"colors_any":["Red"],"card_types_any":CP},[dmg(5),
  ifm({"card_type":"Planeswalker","subtype":"Chandra"},[{"effect":"May","effects":[{"effect":"Discard"},{"effect":"If","condition":{"if":"CardsThisWayMatch"},"then":[{"effect":"DrawCards","count":1}]}]}])])])
add('ori','ori.fiery_impulse','5b81a589-44bf-4441-9079-1ae66d067519',["Instant"],[
 tc({"zones":BF,"card_type":"Creature"},[{"effect":"If","condition":{"if":"Compare","left":{"value":"Objects","of":{"select":"Each","clause":{"zones":["Graveyard"],"whose":{"owned_by":"You"},"card_types_any":["Instant","Sorcery"]}}},"op":"Ge","right":2},"then":[dmg(3)],"otherwise":[dmg(2)]}])])
add('m20','m20.fry','070d7766-a662-443c-93c5-811dbdac2480',["Instant"],[
 tc({"zones":BF,"colors_any":["White","Blue"],"card_types_any":CP},[dmg(5)])],statics=["CantBeCountered"])
add('mom','mom.lithomantic_barrage','c45a5f4a-2174-4885-aa5a-c4c24cc732f0',["Sorcery"],[
 tc({"zones":BF,"card_types_any":CP},[ifm({"colors_any":["White","Blue"]},[dmg(5)],[dmg(1)])])],statics=["CantBeCountered"])
MOD=lambda p,t:{"effect":"ApplyContinuous","affected":"Target","modification":{"ModifyPt":{"power":p,"toughness":t}},"duration":"EndOfTurn"}
add('afr','afr.ray_of_enfeeblement','ff5d948b-fd89-4b90-9b63-ad7da13b5f0e',["Instant"],[
 tc({"zones":BF,"card_type":"Creature"},[ifm({"colors_any":["White"]},[MOD(-4,-4)],[MOD(-4,-1)])])])
add('stx','stx.go_blank','846e8657-7435-44c6-a997-b8b156d0cd2c',["Sorcery"],[
 {"effect":"ForPlayer","player":{"Target":{"players":"AnyPlayer"}},"effects":[{"effect":"Discard","count":2},
  {"effect":"Move","what":{"select":"ZoneOf","player":"Target","zone":"Graveyard"},"to":"Exile"}]}])
