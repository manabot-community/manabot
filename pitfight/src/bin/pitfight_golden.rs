//! Stream the native sample, one JSON record per revision, for browser comparison.
#[path = "../../../managym/examples/pitfight/sample.rs"]
mod sample;

use managym::{
    agent::{heuristic::Heuristic, GameSnapshot},
    decision::Command,
    pitfight::{submitted_slots, FightResult, Outcome},
    Env,
};
use serde_json::{json, Value};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let carry = std::env::args().nth(1).ok_or("missing scenario")? == "carryover";
    let seed = std::env::args().nth(2).ok_or("missing seed")?.parse()?;
    let mut env = Env::new(seed, true, false);
    env.reset(sample::fight(carry).setup()?)?;
    let mut bots = [Heuristic::default(), Heuristic::default()];
    for step in 0..=512 {
        let mut views = Vec::new();
        for seat in 0..2 {
            let obs = env.semantic_observation(seat)?;
            let mut slots = json!({});
            for (id, slot) in submitted_slots(&env, seat) {
                slots[id.to_string()] = json!([
                    slot.seat,
                    format!("{:?}", slot.section).to_lowercase(),
                    slot.index
                ]);
            }
            views.push(json!({"board":obs.viewer_state,"decision":obs.decision,
                "revision":obs.identity.revision,"currentChooser":env.current_agent_index(),"slots":slots}));
        }
        let mut record = json!({"views":views,"digest":env.state_digest()?});
        if let Some(result) = FightResult::read(&env) {
            let replay = env.snapshot()?.to_replay_json()?;
            assert_eq!(
                GameSnapshot::from_replay_json(&replay)?.state_digest(),
                env.state_digest()?
            );
            let Outcome::Winner(winner) = result.outcome else {
                return Err("sample drew".into());
            };
            record["replay"] = Value::String(replay);
            record["result"] = json!({
                "outcome":{"kind":"winner","seat":winner},"lossReasons":result.loss_reasons,
                "finalPoison":result.final_poison,"survivingTreasures":result.surviving_treasures,
                "revealedUpgrades": result.revealed_upgrades.map(|list|
                    list.iter().map(|u|json!([u.slot.index,format!("{:?}",u.kind),u.chosen_name])).collect::<Vec<_>>())
            });
            println!("{record}");
            return Ok(());
        }
        if step == 512 {
            break;
        }
        let seat = env.current_agent_index().ok_or("missing chooser")?;
        let index = bots[seat].select_action(&env.decision_view(seat)?, None)?;
        let frame = env.semantic_decision_frame()?;
        let offer_id = frame.offers[index].id.0;
        let command = Command {
            command_id: format!("sample-{step}"),
            expected_revision: frame.revision,
            offer_id,
            object_preconditions: frame
                .object_candidates
                .into_iter()
                .filter(|c| c.offer_id == offer_id)
                .collect(),
        };
        record["command"] = json!({"commandId":command.command_id,"expectedRevision":frame.revision,"offerId":offer_id});
        env.execute_semantic_command(&command)?;
        println!("{record}");
    }
    Err("sample exceeded 512 decisions".into())
}
