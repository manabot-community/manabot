from tests.semantic.test_text_observation import priority_root,capture_text_decision,managym
from hashlib import sha256
env=priority_root(("Forest",), ("Gray Ogre","Llanowar Elves"))
ids={p.characteristics.name:p.id for p in env.decision_observation().agent_permanents}
env.edit_game_state([managym.GameStateEdit.move_permanent(ids[name]) for name in ("Gray Ogre","Llanowar Elves")])
d=capture_text_decision(env)
print([l for l in d.text.splitlines() if 'graveyard' in l][:4])
for data in (env.decision_observation().toJSON(),d.text):
 print(sha256(data.encode()).hexdigest())
