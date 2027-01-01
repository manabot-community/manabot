from dataclasses import replace
from experiments import standard_warm_start as s
from etude.checkpoints import CheckpointRecord, PolicyKey
from etude.jobs import Checkpoints, ExperimentState, TrainingRunSummary
from etude.records import ArtifactRef
from hashlib import sha256
from itertools import product
from manabot.infra.identity import canonical_sha256

def state_for(updates):
    runs = []
    for i,(arm,seed) in enumerate(product(s.ARMS,s.SEEDS)):
        name=f"{arm}@{seed}"
        run=TrainingRunSummary.queued(name, "standard_warm_start", arm, seed)
        points=updates[i]
        records=Checkpoints(CheckpointRecord(experiment=run.experiment,run=name,policy=PolicyKey(job=arm,seed=seed),ordinal=j,at={"updates":u,"training_seconds":14400 if u==points[-1] else u*100},artifact=ArtifactRef(uri=f"file:///tmp/{name}/{u}.safetensors",sha256=f"{u:064x}", size_bytes=1)) for j,u in enumerate(points,1))
        runs.append(replace(run,state="finished",checkpoints=records))
    return ExperimentState(experiment="standard_warm_start",runs=tuple(runs))

for job in s.training_jobs():
    print(job.name,canonical_sha256([job.config.model_dump(mode="json"),job.smoke.model_dump(mode="json"),[i.model_dump(mode="json") for i in job.inputs]]))
for state in [ExperimentState(experiment='standard_warm_start',runs=()), state_for([[1]]*6),state_for([[50,100],[50,100,111,115],[50,100],[50,100,111,117],[50,100,111,118],[50,100,111,119]])]:
    for job in s.eval_jobs(state):
        seats=job.tournament.seatings
        h=sha256()
        for seat in seats:
            h.update(seat.model_dump_json().encode())
        print(job.name,len(seats),h.hexdigest())
print('audit',canonical_sha256([(g.seed,[d.deck_id for d in g.decks]) for g in s._audit_games(32,s.standard_corpus.admit_standard_corpus(s.load_standard_corpus()).admitted)]))
