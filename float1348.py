from pathlib import Path
source = Path('.lf/scratch/issue1348.py').read_text()
exec(source.split("fb = next")[0].replace('decklists="open"', 'decklists="open", mana_floats=("all","off")'))
def step(idx):
    global obs, acts
    obs, _, term, trunc, _ = env.step(idx)
    assert not term and not trunc
    acts = list(obs.action_space.actions)
    print(obs.action_space.action_space_type if hasattr(obs.action_space,"action_space_type") else "choices", [(str(a.action_type),a.description) for a in acts],len(obs.stack_objects))
assert not any("Fire Nation Attacks" in (a.description or "") for a in acts)
step(next(i for i,a in enumerate(acts) if a.description == "Tap Raucous Audience for {G}{G}"))
step(next(i for i,a in enumerate(acts) if "Fire Nation Attacks" in (a.description or "") and "flashback" in a.description))
assert len(obs.stack_objects)==1 and obs.stack_objects[0].cast_from_graveyard
if "PayOrNot" in str(obs.action_space.action_space_type):
    step(next(i for i,a in enumerate(acts) if "PayCost" in str(a.action_type)))
assert not obs.stack_objects and any(c.characteristics.name=="Fire Nation Attacks" and "Exile" in str(c.zone) for c in obs.agent_cards)
print("After payment", [p.characteristics.name for p in obs.agent_permanents])
assert next(p.characteristics.power for p in obs.agent_permanents if p.characteristics.name=="Dragonfly Swarm")==3
print("Fire Nation Attacks paid, Swarm power 3")
