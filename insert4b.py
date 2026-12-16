import json
sc={c['name'].split(' // ')[0]:c for c in json.load(open('.lf/scratch/slice4b_scryfall.json'))['data']}
def sid(n): return sc[n]['id']
you_creature={"zones":["Battlefield"],"whose":{"controlled_by":"You"},"card_type":"Creature"}
cards={}
cards['woe']=[
 {"key":"woe.hearth_elemental","scryfall_id":sid("Hearth Elemental"),"name":"Hearth Elemental","mana_cost":"{5}{R}","types":["Creature"],"subtypes":["Elemental"],"power":4,"toughness":5,
  "statics":[{"static":"CostModification","subject":"This","change":{"Reduce":{"amount":{"Generic":{"value":"Objects","of":{"select":"Each","clause":{"zones":["Graveyard"],"whose":{"owned_by":"You"},"any_of":[{"card_type":"Instant"},{"card_type":"Sorcery"},{"has_adventure":True}]}}}}}}}],
  "inset":{"Adventure":{"name":"Stoke Genius","mana_cost":"{1}{R}","types":["Sorcery"],"subtypes":["Adventure"],"spell_effects":[{"effect":"DiscardHand","who":"You"},{"effect":"DrawCards","count":2}],"text_box":"Discard your hand, then draw two cards. (Then exile this card. You may cast the creature later from exile.)"}},
  "text_box":"This spell costs {X} less to cast, where X is the number of cards in your graveyard that are instant cards, sorcery cards, and/or have an Adventure."},
 {"key":"woe.callous_sell_sword","scryfall_id":sid("Callous Sell-Sword"),"name":"Callous Sell-Sword","mana_cost":"{1}{B}","types":["Creature"],"subtypes":["Human","Soldier"],"power":2,"toughness":2,
  "replacement_effects":[{"replace":"EntersWithCounters","on":"This","kind":"plus_one_plus_one","count":{"value":"TurnHistory","who":"You","count":"CreaturesDied"}}],
  "inset":{"Adventure":{"name":"Burn Together","mana_cost":"{R}","types":["Sorcery"],"subtypes":["Adventure"],"spell_effects":[
     {"effect":"TargetClause","requirement":{"spec":dict(you_creature),"min":1,"max":1}},
     {"effect":"TargetClause","requirement":{"spec":{"zones":["Battlefield"],"players":"AnyPlayer","card_types_any":["Creature","Planeswalker","Battle"]},"min":1,"max":1,"relation":"DistinctFromEarlier"},"effects":[{"effect":"DealDamage","amount":{"value":"Property","of":{"ClauseTarget":0},"property":"Power"},"what":{"ClauseTarget":1},"by":{"ClauseTarget":0}}]},
     {"effect":"Sacrifice","what":{"ClauseTarget":0}}],
   "text_box":"Target creature you control deals damage equal to its power to any other target. Then sacrifice it. (Then exile this card. You may cast the creature later from exile.)"}},
  "text_box":"This creature enters with a +1/+1 counter on it for each creature that died under your control this turn."},
 {"key":"woe.scalding_viper","scryfall_id":sid("Scalding Viper"),"name":"Scalding Viper","mana_cost":"{1}{R}","types":["Creature"],"subtypes":["Elemental","Snake"],"power":2,"toughness":1,
  "abilities":[{"Triggered":{"condition":{"when":"Casts","who":"Opponent","predicate":{"max_mana_value":3}},"program":[{"effect":"DealDamage","amount":1,"what":{"Players":"TriggeringPlayer"}}]}}],
  "inset":{"Adventure":{"name":"Steam Clean","mana_cost":"{1}{U}","types":["Sorcery"],"subtypes":["Adventure"],"spell_effects":[{"effect":"TargetClause","requirement":{"spec":{"zones":["Battlefield"],"none_of":[{"card_type":"Land"}]},"min":1,"max":1},"effects":[{"effect":"Move","what":"Target","to":"Hand"}]}],
   "text_box":"Return target nonland permanent to its owner's hand. (Then exile this card. You may cast the creature later from exile.)"}},
  "text_box":"Whenever an opponent casts a spell with mana value 3 or less, this creature deals 1 damage to that player."},
]
cards['dsk']=[
 {"key":"dsk.get_out","scryfall_id":sid("Get Out"),"name":"Get Out","mana_cost":"{U}{U}","types":["Instant"],
  "spell_effects":{"Modes":{"modes":[
    [{"effect":"TargetClause","requirement":{"spec":{"zones":["Stack"],"card_types_any":["Creature","Enchantment"]},"min":1,"max":1},"effects":[{"effect":"Counter","what":"Target"}]}],
    [{"effect":"TargetClause","requirement":{"spec":{"zones":["Battlefield"],"whose":{"owned_by":"You"},"card_types_any":["Creature","Enchantment"]},"min":1,"max":2},"effects":[{"effect":"Move","what":"Targets","to":"Hand"}]}]],"min":1,"up_to":1}},
  "text_box":"Choose one —\n• Counter target creature or enchantment spell.\n• Return one or two target creatures and/or enchantments you own to your hand."},
 {"key":"dsk.turn_inside_out","scryfall_id":sid("Turn Inside Out"),"name":"Turn Inside Out","mana_cost":"{R}","types":["Instant"],
  "spell_effects":[{"effect":"TargetClause","requirement":{"spec":{"zones":["Battlefield"],"card_type":"Creature"},"min":1,"max":1},"effects":[{"effect":"ApplyContinuous","affected":"Target","modification":{"ModifyPt":{"power":3,"toughness":0}},"duration":"EndOfTurn"},{"effect":"CreateDelayedTrigger","event":"Dies","frequency":"Once","expiry":"ThisTurn","remember":"Target","program":["ManifestDread"]}]}],
  "text_box":sc["Turn Inside Out"]["oracle_text"]},
 {"key":"dsk.leyline_of_resonance","scryfall_id":sid("Leyline of Resonance"),"name":"Leyline of Resonance","mana_cost":"{2}{R}{R}","types":["Enchantment"],
  "statics":["BeginOnBattlefield"],
  "abilities":[{"Triggered":{"condition":{"when":"Casts","who":"You","predicate":{"card_types_any":["Instant","Sorcery"]},"targets":{"Matches":{"quantifier":"Only","permanent":{"Matching":{"whose":{"controlled_by":"You"},"predicate":{"card_type":"Creature"}}}}}},"program":[{"effect":"CopySpell","what":"Triggering","targets":"MayChooseNew"}]}}],
  "text_box":sc["Leyline of Resonance"]["oracle_text"]},
 {"key":"dsk.razorkin_needlehead","scryfall_id":sid("Razorkin Needlehead"),"name":"Razorkin Needlehead","mana_cost":"{R}{R}","types":["Creature"],"subtypes":["Human","Assassin"],"power":2,"toughness":2,
  "statics":[{"static":"Continuous","scope":"This","condition":"YourTurn","modifications":[{"AddKeywords":["first_strike"]}]}],
  "abilities":[{"Triggered":{"condition":{"when":"Draws","who":"Opponent"},"program":[{"effect":"DealDamage","amount":1,"what":{"Players":"TriggeringPlayer"}}]}}],
  "text_box":sc["Razorkin Needlehead"]["oracle_text"]},
]
cards['blb']=[
 {"key":"blb.eddymurk_crab","scryfall_id":sid("Eddymurk Crab"),"name":"Eddymurk Crab","mana_cost":"{5}{U}{U}","types":["Creature"],"subtypes":["Elemental","Crab"],"power":5,"toughness":5,"keywords":["flash"],
  "statics":[{"static":"CostModification","subject":"This","change":{"Reduce":{"amount":{"Generic":{"value":"Objects","of":{"select":"Each","clause":{"zones":["Graveyard"],"whose":{"owned_by":"You"},"card_types_any":["Instant","Sorcery"]}}}}}}}],
  "replacement_effects":[{"EntersTappedUnless":{"Condition":"YourTurn"}}],
  "abilities":[{"Triggered":{"condition":{"when":"EntersTheBattlefield","subject":"This"},"program":[{"effect":"TargetClause","requirement":{"spec":{"zones":["Battlefield"],"card_type":"Creature"},"max":2},"effects":[{"effect":"Tap","what":"Targets"}]}]}}],
  "text_box":sc["Eddymurk Crab"]["oracle_text"]},
]
cards['otj']=[
 {"key":"otj.lavaspur_boots","scryfall_id":sid("Lavaspur Boots"),"name":"Lavaspur Boots","mana_cost":"{1}","types":["Artifact"],"subtypes":["Equipment"],
  "activated_abilities":[{"equip":True,"mana_cost":"{1}","restrictions":{"sorcery_timing":True},"effects":[{"effect":"Attach","attachment":"This","what":{"select":"Target","zones":["Battlefield"],"whose":{"controlled_by":"You"},"card_type":"Creature"}}]}],
  "statics":[{"static":"Continuous","scope":"Attached","modifications":[{"ModifyPt":{"power":1,"toughness":0}},{"AddKeywords":["haste"]},{"GrantStatic":{"Ward":{"Mana":"{1}"}}}]}],
  "text_box":sc["Lavaspur Boots"]["oracle_text"]},
]
for s,new in cards.items():
    p=f'managym/cards/data/{s}.json'
    d=json.load(open(p))
    keys={c['key'] for c in d}
    for c in new:
        assert c['key'] not in keys, c['key']
    d=sorted(d+new,key=lambda c:c['key'])
    json.dump(d,open(p,'w'),indent=2,ensure_ascii=False); open(p,'a').write('\n')
