import managym
for mode in ("auto","manual"):
    deck={"Swamp":16, "Diregraf Ghoul":6, "Vampire Nighthawk":6,"Corpse Dance":6,"Shallow Grave":6}
    players=[managym.PlayerConfig(name,deck) for name in ("A","B")]
    names=set()
    for seed in (419,420,421):
        env=managym.Env(seed=seed,skip_trivial=False)
        bots=[managym.Heuristic(),managym.Heuristic()]
        obs,_=env.reset(managym.GameSetup(players,mana_payment=(mode,mode)))
        for i in range(6000):
            action=bots[env.current_agent_index()].select_action(obs)
            for j,a in enumerate(obs.action_space.actions):
                if a.action_type == managym.ActionEnum.PRIORITY_CAST_SPELL and any(c.id in a.focus and c.characteristics.name in ("Corpse Dance","Shallow Grave") for c in obs.agent_cards):
                    action=j
                    break
            obs,_,done,cut,_=env.step(action)
            names.update(x.characteristics.name for x in obs.stack_objects if x.characteristics)
            if done or cut:
                print(mode,seed,obs.turn.turn_number,i+1,done,cut,sorted(names),flush=True)
                assert done
                break
        else: raise AssertionError((mode,seed,obs.turn.turn_number,names))
    print("observed",mode,names)
