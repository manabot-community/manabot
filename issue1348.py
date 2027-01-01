import managym

deck = {
    "Forest": 12,
    "Island": 10,
    "Mountain": 10,
    "Dragonfly Swarm": 1,
    "Raucous Audience": 1,
    "Fire Nation Attacks": 1,
    "Opt": 5,
}
p0 = managym.PlayerConfig("p0", deck, {})
p1 = managym.PlayerConfig("p1", {"Forest": 40}, {})
env = managym.Env(seed=1, player_policies=("agent", "agent"))
obs, _ = env.reset(managym.GameSetup([p0, p1], decklists="open"))

while (
    obs.turn.turn_number < 1
    or str(obs.turn.phase) != "PhaseEnum.PrecombatMain"
    or obs.agent.player_index != 0
):
    obs, _, term, trunc, _ = env.step(0)

edits = [
    managym.GameStateEdit.clear_hand(0),
    managym.GameStateEdit.move_to_battlefield(0, "Dragonfly Swarm"),
    managym.GameStateEdit.move_to_battlefield(0, "Raucous Audience"),
    managym.GameStateEdit.move_to_battlefield(0, "Mountain"),
    *[managym.GameStateEdit.move_to_battlefield(0, "Forest") for _ in range(6)],
    managym.GameStateEdit.move_card(0, "Fire Nation Attacks", "graveyard"),
    *[managym.GameStateEdit.move_card(0, "Opt", "graveyard") for _ in range(3)],
]
obs = env.edit_game_state(edits)

for p in obs.agent_permanents:
    if p.characteristics.name == "Dragonfly Swarm":
        print(f"Dragonfly Swarm P/T before cast: {p.characteristics.power}/{p.characteristics.toughness}")

acts = list(obs.action_space.actions)
for i, a in enumerate(acts):
    print(f"  [{i}] {a.action_type} | {a.description}")

fb = next(
    i for i, a in enumerate(acts)
    if "Fire Nation Attacks" in (a.description or "") and "flashback" in (a.description or "")
)
print(f"\nStepping action [{fb}]: {acts[fb].description}")
env.step(fb)
