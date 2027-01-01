//! Opt-in counts of mana payment search work, never enabled in wheels.
//! A plan counts an ordered `PaymentProblem::witness` request or a
//! feasibility check that needs a projected search. Direct affordability
//! proofs build no witness. A pool-only automatic spend records its step
//! without requesting a plan. A call is one `PaymentModel::search_path` entry.
//! A state passed the bounds and was new to the plan’s memo, so it expanded
//! successors. Counts are per-thread and deterministic for a fixed workload.
//! Cache hits reuse a witness without search calls in release builds; debug
//! builds count the invariant check's uncached search as well.

use std::cell::RefCell;

#[derive(Clone, Default, serde::Serialize)]
pub struct Metrics {
    /// Ordered first witnesses, including failed plans (FNV-1a over JSON).
    pub witness_digest: u64,
    pub plans: u64,
    pub cache_hits: u64,
    pub cache_misses: u64,
    pub calls: u64,
    pub states: u64,
    /// Most witness calls spent by a single plan.
    pub max_plan_calls: u64,
    /// Plans that spent at least 1,000 witness calls.
    pub plans_over_1k: u64,
    pub max_sources: u64,
    /// Game copies owned by the coupled transition search.
    pub coupled_forks: u64,
    /// Payment source models rebuilt on those forks.
    pub coupled_source_models: u64,
    pub supply_indexes: u64,
    pub reserved_source_copies: u64,
}

thread_local! {
    static METRICS: RefCell<(Metrics, u64)> = RefCell::new((Metrics::default(), 0));
}

pub fn reset() {
    METRICS.with(|m| *m.borrow_mut() = (Metrics::default(), 0));
}

/// Forget a game's cached payment answers so its next questions search, as
/// at a decision the game has not reached before.
pub fn clear_cache(game: &crate::Game) {
    game.payment_cache.borrow_mut().clear();
}

pub fn snapshot() -> Metrics {
    METRICS.with(|m| m.borrow().0.clone())
}

pub(crate) fn begin_plan(sources: usize) {
    METRICS.with(|m| {
        let (metrics, start) = &mut *m.borrow_mut();
        metrics.plans += 1;
        metrics.max_sources = metrics.max_sources.max(sources as u64);
        *start = metrics.calls;
    });
}

pub(crate) fn record_witness(witness: &impl serde::Serialize) {
    METRICS.with(|m| {
        let metrics = &mut m.borrow_mut().0;
        for byte in serde_json::to_vec(witness).unwrap() {
            metrics.witness_digest =
                (metrics.witness_digest ^ u64::from(byte)).wrapping_mul(1099511628211);
        }
    });
}

pub(crate) fn end_plan(witness: &impl serde::Serialize) {
    record_witness(witness);
    METRICS.with(|m| {
        let (metrics, start) = &mut *m.borrow_mut();
        let spent = metrics.calls - *start;
        metrics.max_plan_calls = metrics.max_plan_calls.max(spent);
        metrics.plans_over_1k += u64::from(spent >= 1000);
    });
}

pub(crate) fn call() {
    METRICS.with(|m| m.borrow_mut().0.calls += 1);
}

pub(crate) fn state() {
    METRICS.with(|m| m.borrow_mut().0.states += 1);
}

pub(crate) fn coupled_fork() {
    METRICS.with(|m| m.borrow_mut().0.coupled_forks += 1);
}

pub(crate) fn coupled_source_model() {
    METRICS.with(|m| m.borrow_mut().0.coupled_source_models += 1);
}

pub(crate) fn supply_index() {
    METRICS.with(|m| m.borrow_mut().0.supply_indexes += 1);
}

pub(crate) fn reserved_source_copy() {
    METRICS.with(|m| m.borrow_mut().0.reserved_source_copies += 1);
}

pub(crate) fn cache(hit: bool) {
    METRICS.with(|m| {
        let metrics = &mut m.borrow_mut().0;
        metrics.cache_hits += u64::from(hit);
        metrics.cache_misses += u64::from(!hit);
    });
}

/// Start the Kuruk recipes on Avatar Kuruk's face, after Ty Lee's optional
/// entry trigger has resolved on the opponent's only creature.
pub fn prepare_kuruk(game: &mut crate::Game) {
    use crate::state::{
        card::Restriction,
        effect::{Affected, EffectDuration, Modification},
        game_object::PlayerId,
    };
    let payer = PlayerId(0);
    let find = |name: &str| {
        game.state
            .zones
            .battlefield_objects(payer)
            .iter()
            .copied()
            .find(|object| game.state[*object].name == name)
    };
    let kuruk = find("The Legend of Kuruk").unwrap();
    let ty_lee = find("Ty Lee, Chi Blocker");
    game.transform_permanent(
        game.lookup_current_permanent(kuruk).unwrap(),
        crate::flow::zones::TransformCause::Instruction,
    );
    if let Some(source) = ty_lee {
        let [target] = *game.state.zones.battlefield_objects(PlayerId(1)) else {
            panic!("Kuruk recipe needs one opposing creature");
        };
        game.state
            .tap(game.lookup_current_permanent(target).unwrap());
        game.record_continuous(
            Some(source),
            Some(source),
            payer,
            [Affected::Object(target)],
            Modification::Restriction(Restriction::DoesntUntap),
            EffectDuration::WhileYouControlSource,
        );
    }
}
