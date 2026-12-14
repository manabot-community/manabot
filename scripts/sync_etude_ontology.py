"""Declarative Manabot research ontology and idempotent sync to Etude Server.

Usage:
    # Preview the ontology and experiment links offline:
    uv run --no-sync python scripts/sync_etude_ontology.py --dry-run

    # Apply inquiries and experiment links to the configured Etude Server (requires admin key for
    # inquiry creation and deployed Etude Server with `/api/inquiries/<slug>/experiments/<exp>`):
    doppler run -p manabot -c prd -- uv run --no-sync python scripts/sync_etude_ontology.py
"""

from __future__ import annotations

import argparse
from dataclasses import dataclass
from pathlib import Path
from typing import Literal

ROOT = Path(__file__).resolve().parents[1]
type InquiryStatus = Literal["active", "answered", "parked"]


@dataclass(frozen=True)
class InquirySpec:
    slug: str
    title: str
    statement: str
    parent: str | None = None
    status: InquiryStatus = "active"
    owner: str | None = None
    body_file: str | None = None
    experiments: tuple[str, ...] = ()


INQUIRIES: tuple[InquirySpec, ...] = (
    InquirySpec(
        slug="self-play-recipe",
        title="Standing self-play recipe & optimization",
        statement=(
            "Find the strongest pure self-play training recipe, learning-rate schedule, "
            "batch closure, and regularization per training hour and dollar."
        ),
        owner="wave:self-play",
        body_file="experiments/reports/digest_tla_training_recipe.md",
        experiments=(
            "milestone_elemental_to_tla",
            "digest_tla_training_recipe",
            "elemental",
            "batched_baseline",
            "tla_trophies",
            "tla_trophies_colab",
            "tla_trophies_floor",
            "tla_trophies_kickstart",
            "tla_aligned_bf16",
            "tla_learning_utilization",
            "tla_teacher_actor_rows",
            "tla_frontier",
            "tla_frontier_snapshots",
            "mana_taps",
        ),
    ),
    InquirySpec(
        slug="batch-and-horizon",
        title="Batch closure, decision horizon, and epochs",
        statement=(
            "Understand how complete-game vs exact-quota collection, decisions per stream, "
            "and learner epochs trade throughput against playing strength."
        ),
        parent="self-play-recipe",
        owner="wave:self-play",
        experiments=(
            "tla_batch_closure_scene",
            "tla_quota_decision_horizon",
            "tla_learning_utilization",
        ),
    ),
    InquirySpec(
        slug="damping-and-schedules",
        title="KL damping, EMA, and learning-rate schedules",
        statement=(
            "Tune dual reverse-KL damping, logit z-loss, EMA export, and WSD learning-rate "
            "schedules for stable long-horizon self-play."
        ),
        parent="self-play-recipe",
        owner="wave:self-play",
        experiments=(
            "tla_trophies_floor",
            "tla_scene_ema_check",
            "wsd_schedule",
        ),
    ),
    InquirySpec(
        slug="scene-architecture",
        title="Scene representation & policy architecture",
        statement=(
            "Represent variable-sized Magic boards and card rules programs cleanly without "
            "opaque card-ID tables so policies scale with width and depth."
        ),
        owner="wave:ml-research",
        body_file="experiments/reports/digest_scene_architecture.md",
        experiments=(
            "milestone_scene_and_search",
            "digest_scene_architecture",
            "tla_scene_parity",
            "tla_scene_scale",
            "tla_scene_stabilized",
            "tla_scene_encoder_2x2",
            "tla_scene_object_stats",
            "tla_scene_allocation",
            "tla_scene_big_screen",
            "tla_scene_champion_u2000",
            "tla_scene_champion_u2000_b",
            "tla_scene_champion_u2000_c",
            "tla_scene_compiled_relu",
            "tla_scene_compiled_relu_v2",
            "tla_scene_compiled_swiglu",
            "tla_scene_compiled_swiglu_v2",
            "tla_scene_next_wave",
            "tla_scene_next_wave_r2",
            "tla_scene_p6_curve",
            "tla_scene_u500_eval",
            "tla_scene_u1400_eval",
            "tla_scene_u1500_peek",
            "tla_scene_u1600_check",
            "tla_scene_u2000_eval",
            "tla_scene_w384_mid_eval",
            "tla_scene_wave2_eval",
            "scene_mode_binding",
            "scene_memory_probe",
        ),
    ),
    InquirySpec(
        slug="credit-assignment",
        title="Credit assignment, patience, and calibrated V(s)",
        statement=(
            "Improve long-horizon credit flow across turns, row selection under advantage "
            "filtering, state forking, and critic calibration V(s) under hidden information."
        ),
        owner="wave:ml-research",
        body_file="experiments/reports/digest_snapshot_replay_and_forking.md",
        experiments=(
            "digest_snapshot_replay_and_forking",
            "tla_turn_lambda",
            "g4_champion_credit",
            "credit_assignment_forks",
            "state_reinjection",
        ),
    ),
    InquirySpec(
        slug="belief-modeling",
        title="Belief modeling & public history across decklists",
        statement=(
            "Infer opponent hidden hands and unseen decklists from revealed cards and public "
            "play history across open, closed Limited, and cross-set regimes."
        ),
        owner="wave:ml-research",
        body_file="experiments/reports/digest_belief_modeling.md",
        experiments=(
            "digest_belief_modeling",
            "belief",
            "deck_belief",
            "hand_belief",
            "cross_set_deck_belief",
            "opponent_memory",
        ),
    ),
    InquirySpec(
        slug="search-and-exit",
        title="Imperfect-information search & expert iteration",
        statement=(
            "Turn test-time search (magnetic-mirror and determinized rollouts) into stronger "
            "play at matched latency and close search back into self-play via hybrid ExIt."
        ),
        owner="wave:ml-research",
        body_file="experiments/reports/digest_search.md",
        experiments=(
            "milestone_scene_and_search",
            "digest_search",
            "search_beta_and_heuristic",
            "search_auto_mana",
            "search_filtering",
            "search_ladder",
            "search_sweep",
            "search_tree_architecture",
            "search_u1868_meta",
            "search_world_sampling",
            "jace_vs_manabot_search",
            "search_exit",
            "small_exit",
            "small_exit_v2",
            "post_plateau_exit",
        ),
    ),
    InquirySpec(
        slug="cross-set-generalization",
        title="Cross-set generalization, continual retention, and curricula",
        statement=(
            "Train one policy that transfers zero-shot to unseen cards and retains strength "
            "across multiple Limited sets without catastrophic forgetting."
        ),
        owner="wave:self-play",
        experiments=(
            "fdn_vs_fdn_tla",
            "tla_fdn_epoch_bracket",
            "fra_vow_curriculum",
            "four_set_curriculum",
            "curriculum_2x2",
            "curriculum_2x2_fill",
            "tla_nested_curriculum",
            "tla_nested_curriculum_v2",
            "tla_nested_curriculum_v3",
            "tla_nested_curriculum_v4",
            "big_scene_9set_jace",
            "big_scene_9set_jace_r2",
        ),
    ),
    InquirySpec(
        slug="drafting-and-deckbuilding",
        title="Drafting and 40-card deckbuilding RL",
        statement=(
            "Learn calibrated single-call pool/synergy valuation and RL agents for 8-seat "
            "booster drafting and 40-card Limited deck construction."
        ),
        owner="wave:ml-research",
        experiments=(),
    ),
    InquirySpec(
        slug="evaluation-and-benchmarking",
        title="Evaluation, arena ratings, and human-pace benchmarking",
        statement=(
            "Measure playing strength reliably under Magic's compressed Elo spread with "
            "paired deals, seat-aware Bradley-Terry ratings, replay integrity, and external "
            "bot/LLM/human benchmarks."
        ),
        owner="wave:self-play",
        experiments=(
            "native_heuristic_v4",
            "seat_comparison",
            "llm_claude",
            "eval_precision_profile",
            "eval_throughput",
        ),
    ),
    InquirySpec(
        slug="systems-and-throughput",
        title="Training & evaluation throughput and GPU packing",
        statement=(
            "Maximize replay-verified games per hour and per dollar through stream packing, "
            "compilation, hardware selection, and Etude execution."
        ),
        owner="wave:infra",
        body_file="experiments/reports/digest_throughput_and_infra.md",
        experiments=(
            "digest_throughput_and_infra",
            "gpu_packing_bench",
            "collection_overlap",
            "etude_execution",
            "mini_baseline_backends",
            "tla_compile",
            "tla_scene_throughput",
            "tla_scene_program_compile",
        ),
    ),
)

# Attach existing unlinked queue entries to their matching inquiry when present on server.
QUEUE_INQUIRY_BACKFILL: dict[str, str] = {
    "q_aa11a4f2ad": "batch-and-horizon",
    "q_76399b7c1b": "search-and-exit",
    "q_bcac39d7e2": "search-and-exit",
    "q_35560f855c": "cross-set-generalization",
}


def _load_body(spec: InquirySpec) -> str | None:
    if spec.body_file is None:
        return None
    path = ROOT / spec.body_file
    return path.read_text(encoding="utf-8") if path.is_file() else None


def sync(*, dry_run: bool = False) -> None:
    if dry_run:
        total_links = sum(len(spec.experiments) for spec in INQUIRIES)
        total_docs = sum(1 for spec in INQUIRIES if _load_body(spec) is not None)
        print(
            f"Manabot ontology: {len(INQUIRIES)} inquiries, {total_docs} living docs, "
            f"{total_links} experiment links"
        )
        for spec in INQUIRIES:
            indent = "  " if spec.parent else ""
            doc_note = f", doc={spec.body_file}" if _load_body(spec) is not None else ""
            print(f"{indent}- {spec.slug} ({len(spec.experiments)} exps{doc_note}): {spec.title}")
        return

    from urllib.parse import quote

    from etude.launch.client import server
    from etude.push import control_request

    client = server()
    signer = client.signer
    for spec in INQUIRIES:
        body = _load_body(spec)
        payload: dict[str, object] = {
            "title": spec.title,
            "statement": spec.statement,
            "parent": spec.parent,
            "status": spec.status,
            "owner": spec.owner,
        }
        if body is not None:
            payload["body"] = body
            payload["body_authorship"] = "agent"
        view = control_request(
            signer,
            "PUT",
            f"/api/inquiries/{quote(spec.slug, safe='')}",
            body=payload,
        )
        body_len = len(str(view.get("body") or ""))
        doc_tag = f"  doc={body_len}c" if body_len else ""
        print(f"inquiry  {spec.slug:28s}  {spec.title}{doc_tag}")
    for spec in INQUIRIES:
        for exp in spec.experiments:
            control_request(
                signer,
                "PUT",
                f"/api/inquiries/{quote(spec.slug, safe='')}/experiments/{quote(exp, safe='')}",
            )
        print(f"linked   {spec.slug:28s}  {len(spec.experiments)} experiments")

    board = client.queue_board()
    for entry in board.entries:
        target = QUEUE_INQUIRY_BACKFILL.get(entry.id)
        if target is not None and entry.inquiry is None:
            control_request(
                signer,
                "PUT",
                f"/api/queue/{quote(entry.id, safe='')}",
                body={"inquiry": target},
            )
            print(f"queue    {entry.id} -> {target}")


def main() -> None:
    parser = argparse.ArgumentParser(description="Sync Manabot research ontology to Etude Server.")
    parser.add_argument("--dry-run", action="store_true", help="Print the ontology without network calls.")
    args = parser.parse_args()
    sync(dry_run=args.dry_run)


if __name__ == "__main__":
    main()
