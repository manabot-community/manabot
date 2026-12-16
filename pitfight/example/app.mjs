import { initPitfight, PitfightMatch } from "../dist/index.js";
import { samples } from "./builds.mjs";

const el = id => document.getElementById(id);
const preset = () => samples[el("sample").value];
let match;

function attempt(action) {
  el("error").textContent = "";
  try { action(); }
  catch (error) { el("error").textContent = error.message; }
}

function replace(next) {
  match?.dispose();
  match = next;
  followChooser();
}

function followChooser() {
  el("seat").value = String(match.currentChooser() ?? 0);
  render();
}

function render() {
  const seat = Number(el("seat").value);
  const view = match.viewerState(seat);
  const { board, currentChooser, revision, decision } = view;
  const result = match.result();
  const status = result ? "Game over" : `Seat ${currentChooser} chooses`;
  el("status").textContent = `${status} · Revision ${revision} · Life ${board.agent.life} vs ${board.opponent.life}`;
  const hand = board.agent_cards.filter(c => c.zone === 1).map(c => c.name);
  const field = side => side.map(p => p.card.name).join(", ") || "empty";
  el("hand").textContent = `Hand · ${hand.join(", ") || "empty"}`;
  el("field").textContent = `Battlefield · ${field(board.agent_permanents)} vs ${field(board.opponent_permanents)}`;
  el("view").textContent = JSON.stringify(view, null, 2);
  el("heading").textContent = result ? "Outcome and carryover" : decision ? "Legal choices" : `Switch to seat ${currentChooser} to play`;
  el("result").textContent = result ? JSON.stringify(result, null, 2) : "";
  el("choices").replaceChildren();
  const names = new Map([[board.agent.id, "You"], [board.opponent.id, "Opponent"]]);
  for (const p of [...board.agent_permanents, ...board.opponent_permanents]) names.set(p.id, p.card.name);
  for (const c of [...board.agent_cards, ...board.opponent_cards]) names.set(c.id, c.name);
  for (const [index, offer] of (decision?.offers ?? []).entries()) {
    const button = document.createElement("button");
    const action = board.action_space.actions[index];
    const focus = action.focus.map(id => names.get(id) ?? `#${id}`).join(", ");
    const label = offer.public_commitment?.card ?? focus;
    const verb = offer.verb.replaceAll("_", " ");
    button.textContent = [action.declared === false ? "Skip" : verb, label, `· ${offer.id}`].join(" ");
    button.onclick = () => attempt(() => {
      match.applyCommand(seat, {
        commandId: `local-${revision}`, expectedRevision: revision, offerId: offer.id,
        objectPreconditions: decision.objectCandidates.filter(c => c.offerId === offer.id),
      });
      followChooser();
    });
    el("choices").append(button);
  }
}

try {
  await initPitfight();
  el("start").onclick = () => attempt(() => replace(PitfightMatch.create({ ...preset(), seed: el("seed").value })));
  el("seat").onchange = () => attempt(render);
  el("save").onclick = () => attempt(() => { el("replay").value = match.exportReplayJson(); });
  el("restore").onclick = () => attempt(() => replace(PitfightMatch.fromReplayJson(el("replay").value, preset().builds)));
  el("start").click();
} catch (error) {
  el("error").textContent = error.message;
}
