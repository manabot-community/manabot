import managym as m
from managym._managym import _policy_input
E=m.GameStateEdit
A=m.ActionEnum
def start(seed,mode):
    deck={'Island':30,'Divination':5,'Cryptex':4,'Llanowar Elves':5}
    env=m.Env(seed=seed,skip_trivial=False)
    obs,_=env.reset(m.GameSetup([m.PlayerConfig(str(i),deck) for i in range(2)],mana_payment=(mode,mode)))
    for _ in range(12):
        if any(a.action_type==A.PRIORITY_PASS_PRIORITY for a in obs.action_space.actions): break
        obs=env.step(0)[0]
    obs=env.edit_game_state([E.move_to_battlefield(0,'Cryptex'), E.move_card(0,'Divination','graveyard'),E.move_card(0,'Cryptex','graveyard'),E.move_card(0,'Llanowar Elves','graveyard'),E.move_card(0,'Llanowar Elves','hand','library')])
    return env,obs
for mode in ['manual','auto']:
    for seed in [17,31,42]:
        env,obs=start(seed,mode)
        trace=[]
        picked=False
        for step in range(24):
            actions=obs.action_space.actions
            labels=[a.description or str(a.action_type) for a in actions]
            for frames in [False,True]:
                graph=_policy_input(env,card_frames=frames)
                assert graph.card_frames == frames and graph.nodes
                assert {e.offered for e in graph.edges if e.offered is not None} == set(range(len(actions)))
            if seed==17: print(mode,step,labels)
            if picked and any(a.action_type==A.PRIORITY_PASS_PRIORITY for a in actions): break
            def rank(i):
                a=actions[i]
                if 'Finish exiling' in labels[i]: return 0
                if 'Exile Divination' in labels[i]: return 1
                if a.action_type==A.PRIORITY_CAST_SPELL: return 2
                if a.action_type==A.TAP_FOR_COST: return 3
                if a.action_type==A.PRIORITY_PASS_PRIORITY: return 4
                return 5
            index=min(range(len(actions)),key=rank)
            picked |= 'Exile Divination' in labels[index]
            obs,_,done,cut,_=env.step(index)
            assert not done and not cut
            trace.append((index,env.state_digest()))
        else: raise AssertionError('missing cast')
        replay,_=start(seed,mode)
        for index,digest in trace:
            replay.step(index)
            assert replay.state_digest()==digest
        print(mode,seed,len(trace),'ok')
