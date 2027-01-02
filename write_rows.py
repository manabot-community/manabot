import json,sys
rows=[json.loads(l) for l in open('.lf/scratch/stubs.jsonl')]
T={}
def t(card,h,test,summary=None): T[(card,h)]=('tested',test,summary)
def o(card,h,reason,summary): T[(card,h)]=('oos',reason,summary)
W='cards::afr::wish_offers_outside_game_plays_at_normal_cost_and_timing'
t('afr.wish','9b8bf4b7e8d3',W,'Playing a card from outside the game still requires paying its costs and following timing rules.')
t('afr.wish','cf4ac1f0999b',W,'The outside-the-game card is chosen when it is played, not when Wish resolves.')
o('afr.wish','d30d9f1d8a8a','table procedure: collection and sideboard sources','Outside-game cards come from a personal collection or the sideboard depending on event type.')
S={}
S['mh3.suppression_ray']='cards::mh3::suppression_ray_stuns_only_creatures_it_tapped'
t('mh3.suppression_ray','eb53c48cfdfa',S['mh3.suppression_ray'],'Only creatures tapped by the spell itself count as tapped this way.')
t('gtc.skullcrack','f1bd1147c850','cards::gtc::skullcrack_deals_three_and_stops_life_gain_this_turn','Life-gain spells still resolve but the gain does nothing.')
t('gtc.skullcrack','0e0887b839b5','cards::gtc::skullcrack_deals_three_and_stops_life_gain_this_turn','Replacement effects for gaining life do not apply because no life can be gained.')
t('isd.past_in_flames','67360013d83d','cards::isd::past_in_flames_does_not_reach_cards_that_arrive_later','Only cards in the graveyard as it resolves gain flashback.')
t('m10.silence','36292a57d973','cards::m10::silence_leaves_abilities_and_responses_alone','Silence stops only casting spells; abilities can still be activated.')
t('m10.silence','83a5bea5e22e','cards::m10::silence_leaves_abilities_and_responses_alone','Silence does not stop opponents casting spells in response before it resolves.')
H='cards::mom::halo_forager_casts_an_instant_from_a_graveyard'
t('mom.halo_forager','a4c655790e68',H,'The cast is chosen as the reflexive ability resolves and happens as part of it.')
t('mom.halo_forager','bf42bfef16f3',H,'The first trigger has no target; the reflexive trigger chooses the instant or sorcery.')
t('mom.surge_of_salvation','6dbee739dd86','cards::mom::surge_of_salvation_grants_hexproof_and_shields_creatures_from_red_and_black','Hexproof applies to permanents controlled as it resolves; prevention covers later creatures too.')
W2='cards::mom::wrenns_resolve_exiles_two_and_lets_you_play_them'
t('mom.wrenns_resolve','3f14679cf720',W2,'Unplayed cards stay in exile.')
t('mom.wrenns_resolve','5885b098302e',W2,'Exiled cards are played with normal timing and costs.')
t('nph.surgical_extraction','a2f10b13fd6e','cards::nph::surgical_extraction::phyrexian_mana_pays_life_and_zero_picks_leave_every_copy','Any number of cards includes none: copies may be left in place.')
t('znr.sea_gate_restoration','ca6088d58fff','cards::znr::sea_gate_restoration_with_an_empty_hand_draws_one','With no cards in hand it draws one card.')
t('wwk.searing_blaze','672191c4446a','cards::wwk::searing_blaze_cannot_be_cast_without_a_creature_to_target','Both a player and a creature that player controls must be chosen to cast it.')
t('zen.goblin_guide','dcc4d5e155a0','cards::zen::goblin_guide_gives_the_defender_a_revealed_land_only','A revealed nonland card remains on top of the library.')
# existing_tests: pick first
for r in rows:
  k=(r['card'],r['ruling_hash'])
  if k not in T and not r.get('status') and r.get('existing_tests'):
    T[k]=('tested',r['existing_tests'][0],r['summary'])
# prefilled rows
out={}
for r in rows:
  k=(r['card'],r['ruling_hash'])
  base={'card':r['card'],'published_at':r['published_at'],'ruling_hash':r['ruling_hash']}
  if k in T:
    st,x,sm=T[k]
    if st=='tested': base.update(status='tested',test=x,summary=sm or r.get('summary'))
    else: base.update(status='out-of-scope',reason=x,summary=sm)
  elif r.get('status'):
    base.update({a:b for a,b in r.items() if a not in('comment','existing_tests')})
  else: continue
  out[k]=base
by={}
for (c,h),b in out.items(): by.setdefault(c.split('.')[0],[]).append(b)
for st,bs in by.items():
  with open(f'managym/tests/fixtures/oracle_rulings/{st}.jsonl','a') as f:
    for b in bs: f.write(json.dumps(b,separators=(',',':'),ensure_ascii=False)+'\n')
print(len(out),'rows written; pending',len(rows)-len(out))
