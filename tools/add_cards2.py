import json
P='managym/cards/data/otj.json'
cards=json.load(open(P)); have={c['key'] for c in cards}
etb={"when":"EntersTheBattlefield","subject":"This"}
def trig(cond,prog,**kw):
    d={"condition":cond,"program":prog};d.update(kw);return {"Triggered":d}
def card(key,sid,name,cost,types,subs,p,t,text,sup=None,**kw):
    c={"key":"otj."+key,"scryfall_id":sid,"name":name,"mana_cost":cost}
    if sup:c["supertypes"]=sup
    c["types"]=types;c["subtypes"]=subs;c["power"]=p;c["toughness"]=t
    c.update(kw);c["text_box"]=text;return c
PLOT="(You may pay %s and exile this card from your hand. Cast it as a sorcery on a later turn without paying its mana cost. Plot only as a sorcery.)"
anyt={"select":"Target","players":"AnyPlayer","zones":["Battlefield"],"card_types_any":["Creature","Planeswalker","Battle"]}
anyspec={"players":"AnyPlayer","zones":["Battlefield"],"card_types_any":["Creature","Planeswalker","Battle"]}
def desert(): return {"value":"Objects","of":{"select":"Each","clause":{"zones":["Battlefield"],"whose":{"controlled_by":"You"},"subtype":"Desert"}}}
mv=lambda t:{"value":"Property","of":"Target","property":{"Counters":"plus_one_plus_one"}}
spells={"value":"TurnHistory","who":"You","count":"SpellsCast"}
new=[
card("irascible_wolverine","324c0af5-7cdf-4c71-84cc-6349f10e0d66","Irascible Wolverine","{2}{R}",["Creature"],["Wolverine"],3,2,
 "When this creature enters, exile the top card of your library. Until end of turn, you may play that card.\nPlot {2}{R} "+PLOT%"{2}{R}",
 abilities=[trig(etb,[{"effect":"Move","what":{"LibraryTop":1},"to":"Exile"},{"effect":"GrantPlay","what":"Moved","until":"ThisTurn","terms":{"play_lands":True}}])],statics=[{"Plot":"{2}{R}"}]),
card("jem_lightfoote_sky_explorer","e24fe6dc-662a-4abc-ad60-a1959b2be006","Jem Lightfoote, Sky Explorer","{2}{W}{U}",["Creature"],["Human","Scout"],3,3,
 "Flying, vigilance\nAt the beginning of your end step, if you haven't cast a spell from your hand this turn, draw a card.",["Legendary"],
 keywords=["flying","vigilance"],abilities=[trig({"when":"BeginningOf","step":"End","whose":"You"},[{"effect":"DrawCards","count":1}],
  intervening_if={"if":"Compare","left":{"value":"TurnHistory","who":"You","count":"SpellsCastFromHand"},"op":"Eq","right":0})]),
card("jolene_plundering_pugilist","fe30b5c8-4889-4350-bb1d-3e2a67d9dfb2","Jolene, Plundering Pugilist","{1}{R}{G}",["Creature"],["Human","Mercenary"],4,2,
 "Whenever you attack with one or more creatures with power 4 or greater, create a Treasure token.\n{1}{R}, Sacrifice a Treasure: Jolene deals 1 damage to any target.",["Legendary"],
 abilities=[trig({"when":"Attacks","subject":{"Matching":{"whose":{"controlled_by":"You"},"predicate":{"min_power":4,"card_type":"Creature"}}},"per":"Batch","attackers":"Any"},[{"effect":"CreateToken","token":"token.treasure","count":1}])],
 activated_abilities=[{"costs":[{"cost":"Sacrifice","predicate":{"subtype":"Treasure"}}],"mana_cost":"{1}{R}","effects":[{"effect":"DealDamage","amount":1,"what":anyt}]}]),
card("longhorn_sharpshooter","398d9a16-d72c-42e2-a0ea-d9da642ee046","Longhorn Sharpshooter","{2}{R}",["Creature"],["Minotaur","Rogue"],3,3,
 "Reach\nWhen this card becomes plotted, it deals 2 damage to any target.\nPlot {3}{R} "+PLOT%"{3}{R}",
 keywords=["reach"],abilities=[trig("BecomesPlotted",[{"effect":"TargetClause","requirement":{"spec":anyspec,"min":1,"max":1},"effects":[{"effect":"DealDamage","amount":2,"what":"Target"}]}])],statics=[{"Plot":"{3}{R}"}]),
card("marchesa_dealer_of_death","724309cd-fb05-4632-a7be-33a9ba024e4a","Marchesa, Dealer of Death","{U}{B}{R}",["Creature"],["Human","Rogue"],3,4,
 "Whenever you commit a crime, you may pay {1}. If you do, look at the top two cards of your library. Put one of them into your hand and the other into your graveyard. (Targeting opponents, anything they control, and/or cards in their graveyards is a crime.)",["Legendary"],
 abilities=[trig({"when":"CommitsCrime","who":"You"},[{"effect":"OptionalPayment","cost":{"Mana":"{1}"},"if_paid":[
  {"effect":"LookAt","what":{"LibraryTop":2}},
  {"effect":"SelectCards","from":{"LibraryTop":2},"min":1,"max":1,"effects":[{"effect":"Move","what":"Selected","to":"Hand"},{"effect":"Move","what":"Unselected","to":"Graveyard"}]}]}])]),
card("miriam_herd_whisperer","bfa7750a-7c32-4413-b762-62e24d992c6b","Miriam, Herd Whisperer","{G}{W}",["Creature"],["Human","Druid"],3,2,
 "During your turn, Mounts and Vehicles you control have hexproof.\nWhenever a Mount or Vehicle you control attacks, put a +1/+1 counter on it.",["Legendary"],
 abilities=[trig({"when":"Attacks","subject":{"Matching":{"whose":{"controlled_by":"You"},"predicate":{"subtypes_any":["Mount","Vehicle"]}}},"per":"Object","attackers":"Any"},[{"effect":"PutCounters","on":"Triggering","kind":"plus_one_plus_one","amount":1}])],
 statics=[{"static":"Continuous","scope":{"Matching":{"whose":{"controlled_by":"You"},"predicate":{"subtypes_any":["Mount","Vehicle"]}}},"condition":"YourTurn","modifications":[{"AddKeywords":["hexproof"]}]}]),
card("ornery_tumblewagg","0020c31b-002a-4121-bc61-2c2c16e9afc8","Ornery Tumblewagg","{2}{G}",["Creature"],["Brushwagg","Mount"],2,2,
 "At the beginning of combat on your turn, put a +1/+1 counter on target creature.\nWhenever this creature attacks while saddled, double the number of +1/+1 counters on target creature.\nSaddle 2 (Tap any number of other creatures you control with total power 2 or more: This Mount becomes saddled until end of turn. Saddle only as a sorcery.)",
 abilities=[trig({"when":"BeginningOf","step":"BeginningOfCombat","whose":"You"},[{"effect":"TargetClause","requirement":{"spec":{"zones":["Battlefield"],"card_type":"Creature"},"min":1,"max":1},"effects":[{"effect":"PutCounters","on":"Target","kind":"plus_one_plus_one","amount":1}]}]),
  trig({"when":"While","holds":"SourceSaddled","condition":{"when":"Attacks","subject":"This","per":"Object","attackers":"Any"}},[{"effect":"TargetClause","requirement":{"spec":{"zones":["Battlefield"],"card_type":"Creature"},"min":1,"max":1},"effects":[{"effect":"PutCounters","on":"Target","kind":"plus_one_plus_one","amount":mv(0)}]}])],
 activated_abilities=[{"costs":[{"cost":"TapPower","power":2,"toward":"Saddle"}],"mana_cost":"{0}","restrictions":{"sorcery_timing":True},"effects":[{"effect":"ApplyContinuous","affected":"This","modification":"Saddled","duration":"EndOfTurn"}]}]),
card("outcaster_greenblade","c9458f0f-5593-4ac9-934c-e215ef8093a7","Outcaster Greenblade","{2}{G}",["Creature"],["Human","Mercenary"],1,2,
 "When this creature enters, search your library for a basic land card or a Desert card, reveal it, put it into your hand, then shuffle.\nThis creature gets +1/+1 for each Desert you control.",
 abilities=[trig(etb,[{"effect":"SelectCards","from":{"Zone":"Library"},"predicate":{"any_of":[{"supertype":"basic","card_type":"Land"},{"subtype":"Desert"}]},"max":1,
   "effects":[{"effect":"Reveal","what":"Selected"},{"effect":"Move","what":"Selected","to":"Hand"},"ShuffleLibrary"],"if_declined":["ShuffleLibrary"]}])],
 statics=[{"static":"Continuous","scope":"This","modifications":[{"ModifyPt":{"power":desert(),"toughness":desert()}}]}]),
card("outlaw_stitcher","ba9584f0-55b8-448d-99a7-041934053f42","Outlaw Stitcher","{3}{U}",["Creature"],["Human","Warlock"],1,4,
 "When this creature enters, create a 2/2 blue and black Zombie Rogue creature token, then put two +1/+1 counters on that token for each spell you've cast this turn other than the first.\nPlot {4}{U} "+PLOT%"{4}{U}",
 abilities=[trig(etb,[{"effect":"CreateToken","token":"token.zombie_rogue_2_2_ub","count":1},
  {"effect":"PutCounters","on":"CreatedThisWay","kind":"plus_one_plus_one","amount":{"value":"Arithmetic","op":"Mul","left":2,"right":{"value":"Arithmetic","op":"Max","left":0,"right":{"value":"Arithmetic","op":"Sub","left":spells,"right":1}}}}])],statics=[{"Plot":"{4}{U}"}]),
]
for c in new: assert c['key'] not in have,c['key']
cards+=new; cards.sort(key=lambda c:c['key'])
json.dump(cards,open(P,'w'),indent=2,ensure_ascii=False)
