import json
P='managym/cards/data/blb.json'
d=json.load(open(P))
def T(cond,prog,**kw):
    t={"condition":cond,"program":prog}; t.update(kw); return {"Triggered":t}
OFF=T({"when":"EntersTheBattlefield","subject":"This"},[{"effect":"CreateTokenCopy","of":"This","exceptions":[{"SetBasePt":{"power":1,"toughness":1}}]}],intervening_if="OffspringPaid")
def offtext(c,rest):
    return f"Offspring {c} (You may pay an additional {c} as you cast this spell. If you do, when this creature enters, create a 1/1 token copy of it.)"+rest
def tc(spec,effects,**kw):
    r={"spec":spec,"min":kw.get("min",1),"max":1}
    if kw.get("another"): r["another"]=True
    return {"effect":"TargetClause","requirement":r,"effects":effects}
mine={"zones":["Battlefield"],"whose":{"controlled_by":"You"}}
def objs(clause): return {"value":"Objects","of":{"select":"Each","clause":clause}}
GL={"if":"Compare","left":{"value":"TurnHistory","who":"You","count":"LifeGained"},"op":"Gt","right":0}
LL={"if":"Compare","left":{"value":"TurnHistory","who":"You","count":"LifeLost"},"op":"Gt","right":0}
LIFE={"AnyOf":[GL,LL]}
END={"when":"BeginningOf","step":"End","whose":"You"}
bottom={"effect":"Move","library_end":"BottomRandom","what":"Unselected","to":"Library"}
def card(key,sid,name,cost,sub,p,t,text,keywords=None,sup=None,**kw):
    c={"key":"blb."+key,"scryfall_id":sid,"name":name,"mana_cost":cost}
    if sup: c["supertypes"]=sup
    c.update({"types":["Creature"],"subtypes":sub,"power":p,"toughness":t})
    if keywords: c["keywords"]=keywords
    c.update(kw); c["text_box"]=text; return c
new=[]
new.append(card("rust_shield_rampager","c96b01f5-83de-4237-a68d-f946c53e31a6","Rust-Shield Rampager","{3}{G}",["Raccoon","Warrior"],4,4,
 offtext("{2}","\nThis creature can't be blocked by creatures with power 2 or less."),
 additional_costs=[{"Offspring":{"Mana":"{2}"}}],abilities=[OFF],
 statics=[{"BlockRestriction":{"CantBeBlockedBy":{"card_type":"Creature","max_power":2}}}]))
new.append(card("splash_lasher","362ee125-35a0-46cd-a201-e6797d12d33a","Splash Lasher","{3}{U}",["Frog","Wizard"],3,3,
 offtext("{1}{U}","\nWhen this creature enters, tap up to one target creature and put a stun counter on it. (If a permanent with a stun counter would become untapped, remove one from it instead.)"),
 additional_costs=[{"Offspring":{"Mana":"{1}{U}"}}],abilities=[OFF,
 T({"when":"EntersTheBattlefield","subject":"This"},[tc({"zones":["Battlefield"],"card_type":"Creature"},[{"effect":"Tap","what":"Target"},{"effect":"PutCounters","on":"Target","kind":"stun","amount":1}],min=0)])]))
new.append(card("steampath_charger","03bf1296-e347-4070-8c6f-5c362c2f9364","Steampath Charger","{1}{R}",["Lizard","Warlock"],2,1,
 offtext("{2}","\nWhen this creature dies, it deals 1 damage to target player."),
 additional_costs=[{"Offspring":{"Mana":"{2}"}}],abilities=[OFF,
 T({"when":"Dies","subject":"This"},[tc({"players":"AnyPlayer"},[{"effect":"DealDamage","amount":1,"what":"Target","by":"Triggering"}])])]))
new.append(card("mistbreath_elder","e5246540-5a84-41d8-9e30-8e7a6c0e84e1","Mistbreath Elder","{G}",["Frog","Warrior"],2,2,
 "At the beginning of your upkeep, return another creature you control to its owner's hand. If you do, put a +1/+1 counter on this creature. Otherwise, you may return this creature to its owner's hand.",
 abilities=[T({"when":"BeginningOf","step":"Upkeep","whose":"You"},[
  {"effect":"Move","what":{"select":"Chosen","clause":dict(mine,card_type="Creature",source_relation="Other")},"to":"Hand"},
  {"effect":"If","condition":"Moved","then":[{"effect":"PutCounters","on":"This","kind":"plus_one_plus_one","amount":1}],
   "otherwise":[{"effect":"May","effects":[{"effect":"Move","what":"This","to":"Hand"}]}]}])]))
flick=lambda counters: [{"effect":"CreateDelayedTrigger","event":{"Whenever":{"when":"BeginningOf","step":"End"}},"frequency":"Once","expiry":"Never","remember":"Moved","program":[dict({"effect":"Move","what":"Remembered","to":"Battlefield","under":"Owner"},**({"with_counters":[{"kind":"flying"}]} if counters else {}))]}]
new.append(card("salvation_swan","b2656160-d319-4530-a6e5-c418596c3f12","Salvation Swan","{3}{W}",["Bird","Cleric"],3,3,
 "Flash\nFlying\nWhenever this creature or another Bird you control enters, exile up to one target creature you control without flying. Return it to the battlefield under its owner's control with a flying counter on it at the beginning of the next end step.",
 keywords=["flash","flying"],abilities=[T({"when":"EntersTheBattlefield","subject":{"ThisOr":{"Matching":{"whose":{"controlled_by":"You"},"predicate":{"subtype":"Bird"},"another":True}}}},
  [tc({"zones":["Battlefield"],"whose":{"controlled_by":"You"},"card_type":"Creature","none_of":[{"keyword":"flying"}]},[{"effect":"Move","what":"Target","to":"Exile"}]+flick(True),min=0)])]))
new.append(card("skyskipper_duo","d6844bad-ffbe-4c6e-b438-08562eccea52","Skyskipper Duo","{4}{U}",["Bird","Frog"],3,3,
 "Flying\nWhen this creature enters, exile up to one other target creature you control. Return it to the battlefield under its owner's control at the beginning of the next end step.",
 keywords=["flying"],abilities=[T({"when":"EntersTheBattlefield","subject":"This"},
  [tc({"zones":["Battlefield"],"whose":{"controlled_by":"You"},"card_type":"Creature"},[{"effect":"Move","what":"Target","to":"Exile"}]+flick(False),min=0,another=True)])]))
bats={"select":"Each","clause":dict(mine,subtype="Bat")}
new.append(card("moonstone_harbinger","59e4aa8d-1d06-48db-b205-aa2f1392bbcb","Moonstone Harbinger","{2}{B}",["Bat","Warrior"],1,3,
 "Flying, deathtouch\nWhenever you gain or lose life during your turn, Bats you control get +1/+0 and gain deathtouch until end of turn. This ability triggers only once each turn.",
 keywords=["flying","deathtouch"],abilities=[T({"when":"OnceEachTurn","condition":{"when":"While","holds":"YourTurn","condition":{"AnyOf":[{"when":"GainsLife","who":"You"},{"when":"LosesLife","who":"You"}]}}},
  [{"effect":"ApplyContinuous","affected":bats,"modification":{"ModifyPt":{"power":1,"toughness":0}},"duration":"EndOfTurn"},
   {"effect":"ApplyContinuous","affected":bats,"modification":{"AddKeywords":["deathtouch"]},"duration":"EndOfTurn"}])]))
new.append(card("star_charter","0e209237-00f7-4bf0-8287-ccde02ce8e8d","Star Charter","{3}{W}",["Bat","Cleric"],3,1,
 "Flying\nAt the beginning of your end step, if you gained or lost life this turn, look at the top four cards of your library. You may reveal a creature card with power 3 or less from among them and put it into your hand. Put the rest on the bottom of your library in a random order.",
 keywords=["flying"],abilities=[T(END,[{"effect":"SelectCards","from":{"LibraryTop":4},"predicate":{"card_type":"Creature","max_power":3},"max":1,
  "effects":[{"effect":"Reveal","what":"Selected"},{"effect":"Move","what":"Selected","to":"Hand"},bottom],"if_declined":[bottom]}],intervening_if=LIFE)]))
new.append(card("starlit_soothsayer","184c1eca-2991-438f-b5d2-cd2529b9c9b4","Starlit Soothsayer","{2}{B}",["Bat","Cleric"],2,2,
 "Flying\nAt the beginning of your end step, if you gained or lost life this turn, surveil 1. (Look at the top card of your library. You may put it into your graveyard.)",
 keywords=["flying"],abilities=[T(END,[{"effect":"Surveil","count":1}],intervening_if=LIFE)]))
NL={"zones":["Battlefield"],"whose":{"controlled_by":"You"},"none_of":[{"card_type":"Land"}]}
LOSE={"effect":"LoseLife","player":"You","amount":3}
opp_sac={"effect":"If","condition":{"if":"Compare","left":objs(NL),"op":"Ge","right":1},
 "then":[{"effect":"May","effects":[{"effect":"Sacrifice","what":{"select":"Chosen","clause":NL}}]},{"effect":"If","condition":{"Not":"Moved"},"then":[LOSE]}],"otherwise":[LOSE]}
opp_sac={"effect":"SelectCards","from":{"Zone":"Hand"},"max":0,"effects":[],"if_declined":[]} if False else opp_sac
new.append(card("starseer_mentor","6b2f6dc5-9fe8-49c1-b24c-1d99ce1da619","Starseer Mentor","{3}{W}{B}",["Bat","Warlock"],3,5,
 "Flying, vigilance\nAt the beginning of your end step, if you gained or lost life this turn, target opponent loses 3 life unless they sacrifice a nonland permanent of their choice or discard a card.",
 keywords=["flying","vigilance"],abilities=[T(END,[tc({"players":"Opponent"},[{"effect":"ForPlayer","player":{"TargetClause":0},"effects":[
  {"effect":"SelectCards","from":{"Zone":"Hand"},"max":1,"effects":[{"effect":"DiscardCards","what":"Selected"}],"if_declined":[opp_sac]}]}])],intervening_if=LIFE)]))
thr=lambda: {"if":"Compare","left":objs({"zones":["Graveyard"],"whose":{"owned_by":"You"}}),"op":"Ge","right":7}
new.append(card("nightwhorl_hermit","0928e04f-2568-41e8-b603-7a25cf5f94d0","Nightwhorl Hermit","{2}{U}",["Rat","Rogue"],1,4,
 "Vigilance\nThreshold — As long as there are seven or more cards in your graveyard, this creature gets +1/+0 and can't be blocked.",
 keywords=["vigilance"],statics=[{"static":"Continuous","scope":"This","condition":thr(),"modifications":[{"ModifyPt":{"power":1,"toughness":0}}]},
  {"static":"Restriction","scope":"This","kind":"CantBeBlocked","unless":{"Not":thr()}}]))
rats=lambda a: dict(mine,subtype="Rat",**({"source_relation":"Other"} if a else {}))
new.append(card("persistent_marshstalker","8b900c71-713b-4b7e-b4be-ad9f4aa0c139","Persistent Marshstalker","{1}{B}",["Rat","Berserker"],3,1,
 "This creature gets +1/+0 for each other Rat you control.\nThreshold — Whenever you attack with one or more Rats, if there are seven or more cards in your graveyard, you may pay {2}{B}. If you do, return this card from your graveyard to the battlefield tapped and attacking.",
 statics=[{"static":"Continuous","scope":"This","modifications":[{"ModifyPt":{"power":objs(rats(True)),"toughness":0}}]}],
 abilities=[T({"when":"InGraveyard","condition":{"when":"Attacks","subject":{"Matching":{"whose":{"controlled_by":"You"},"predicate":{"subtype":"Rat"}}},"per":"Batch","attackers":"Any"}},
  [{"effect":"OptionalPayment","cost":{"Mana":"{2}{B}"},"if_paid":[{"effect":"Move","what":"This","to":"Battlefield","tapped":True,"attacking":True}]}],intervening_if=thr())]))
new.append(card("muerra_trash_tactician","26b4e695-5ec4-4821-8637-8df501ba0653","Muerra, Trash Tactician","{1}{R}{G}",["Raccoon","Warrior"],2,4,
 "At the beginning of your first main phase, add {R} or {G} for each Raccoon you control.\nWhenever you expend 4, you gain 3 life. (You expend 4 as you spend your fourth total mana to cast spells during a turn.)\nWhenever you expend 8, exile the top two cards of your library. Until the end of your next turn, you may play those cards.",
 sup=["Legendary"],abilities=[
  T({"when":"BeginningOf","step":"FirstMain","whose":"You"},[{"effect":"AddManaCombination","amount":objs(dict(mine,subtype="Raccoon")),"colors":["Red","Green"]}]),
  T({"Expend":4},[{"effect":"GainLife","amount":3}]),
  T({"Expend":8},[{"effect":"Move","what":{"LibraryTop":2},"to":"Exile"},{"effect":"GrantPlay","what":"Moved","until":"ThroughYourNextTurn","terms":{"play_lands":True}}])]))
new.append(card("roughshod_duo","78cdcfb9-a247-4c2d-a098-5b57570f8cd5","Roughshod Duo","{2}{R}",["Mouse","Raccoon"],3,2,
 "Trample\nWhenever you expend 4, target creature you control gets +1/+1 and gains trample until end of turn. (You expend 4 as you spend your fourth total mana to cast spells during a turn.)",
 keywords=["trample"],abilities=[T({"Expend":4},[tc(dict(mine,card_type="Creature"),[
  {"effect":"ApplyContinuous","affected":"Target","modification":{"ModifyPt":{"power":1,"toughness":1}},"duration":"EndOfTurn"},
  {"effect":"ApplyContinuous","affected":"Target","modification":{"AddKeywords":["trample"]},"duration":"EndOfTurn"}])])]))
new.append(card("reptilian_recruiter","81dec453-c9d7-42cb-980a-c82f82bede76","Reptilian Recruiter","{3}{R}{R}",["Lizard","Warrior"],4,2,
 "Trample\nWhen this creature enters, choose target creature. If that creature's power is 2 or less or if you control another Lizard, gain control of that creature until end of turn, untap it, and it gains haste until end of turn.",
 keywords=["trample"],abilities=[T({"when":"EntersTheBattlefield","subject":"This"},[tc({"zones":["Battlefield"],"card_type":"Creature"},[
  {"effect":"If","condition":{"AnyOf":[{"if":"Compare","left":{"value":"Property","of":"Target","property":"Power"},"op":"Le","right":2},
    {"if":"Compare","left":objs(dict(mine,subtype="Lizard",source_relation="Other")),"op":"Ge","right":1}]},
   "then":[{"effect":"GainControl","player":"You","what":"Target","duration":"EndOfTurn"},{"effect":"Untap","what":"Target"},
    {"effect":"ApplyContinuous","affected":"Target","modification":{"AddKeywords":["haste"]},"duration":"EndOfTurn"}]}])])]))
new.append(card("seasoned_warrenguard","90873995-876f-4e89-8bc7-41a74f4d931f","Seasoned Warrenguard","{W}",["Rabbit","Warrior"],1,2,
 "Whenever this creature attacks while you control a token, this creature gets +2/+0 until end of turn.",
 abilities=[T({"when":"While","holds":{"if":"Compare","left":objs(dict(mine,token=True)),"op":"Ge","right":1},"condition":{"when":"Attacks","subject":"This","per":"Object","attackers":"Any"}},
  [{"effect":"ApplyContinuous","affected":"This","modification":{"ModifyPt":{"power":2,"toughness":0}},"duration":"EndOfTurn"}])]))
d.extend(new); d.sort(key=lambda c:c["key"])
json.dump(d,open(P,'w'),indent=2,ensure_ascii=False)
