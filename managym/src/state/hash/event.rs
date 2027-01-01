//! Event slots and cold storage never enter a v61 replay.
use crate::flow::proposed_event::{EventGraph, ProposedEvent};
use crate::state::game_object::Exact;
use serde::{ser::SerializeMap, Serialize};

// compatibility: remove in 0.5.0 (v61 stores only live proposals in execution order)
impl Serialize for EventGraph {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.collect_seq((0..self.len()).map(|position| CanonicalEvent {
            graph: self,
            position,
        }))
    }
}

// compatibility: remove in 0.5.0 (v61 interleaves entry terms and prevention)
struct CanonicalEvent<'a> {
    graph: &'a EventGraph,
    position: usize,
}

impl Serialize for CanonicalEvent<'_> {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        let node = &self.graph[self.position];
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("event", &node.event)?;
        map.serialize_entry("ordinal", &node.ordinal)?;
        map.serialize_entry("sacrifice", &node.sacrifice)?;
        map.serialize_entry("applied", node.applied.as_slice())?;
        let extra = node.extras();
        if let Some(value) = &extra.selected_copy {
            map.serialize_entry("selected_copy", value)?;
        }
        if let Some(value) = &extra.copy_counters {
            map.serialize_entry("copy_counters", value)?;
        }
        if extra.riot_owed != 0 {
            map.serialize_entry("riot_owed", &extra.riot_owed)?;
        }
        if let Some(value) = &extra.second_card_first {
            map.serialize_entry("second_card_first", value)?;
        }
        if let Some(value) = &extra.entry_payment {
            map.serialize_entry("entry_payment", value)?;
        }
        if let Some(value) = &extra.entry_moved {
            map.serialize_entry("entry_moved", &Exact(&self.graph.taken()[value.clone()]))?;
        }
        if extra.entry_counter_placed {
            map.serialize_entry("entry_counter_placed", &extra.entry_counter_placed)?;
        }
        if let Some(value) = &extra.entry_otherwise {
            map.serialize_entry("entry_otherwise", value)?;
        }
        if node.suppressed {
            map.serialize_entry("prevented", &true)?;
        }
        // Preserve v61's single removal. Emit one sequence at version 62.
        match extra.counter_removals.as_slice() {
            [] => {}
            [one] => map.serialize_entry("counter_removal", one)?,
            many => map.serialize_entry("counter_removals", many)?,
        }
        // Destruction names its target. Damage prevention normally removes
        // counters from the replacement source itself, even after redirection.
        if extra.counter_removals.iter().any(|r| {
            r.target
                != match node.event {
                    ProposedEvent::Destroy { target, .. } => target,
                    ProposedEvent::ZoneMove { object_id, .. } => object_id,
                    _ => r.source,
                }
        }) {
            let targets: Vec<_> = extra.counter_removals.iter().map(|r| r.target).collect();
            map.serialize_entry("counter_removal_targets", &Exact(&targets))?;
        }
        if let Some(value) = &extra.regeneration {
            map.serialize_entry("regeneration", value)?;
        }
        if !extra.followups.is_empty() {
            map.serialize_entry("followups", &extra.followups)?;
        }
        let portions: Vec<_> = self
            .graph
            .redirected(self.position)
            .map(|child| (&child.event, child.applied.as_slice()))
            .collect();
        if !portions.is_empty() {
            map.serialize_entry("split_off", &portions)?;
        }
        if let Some(value) = &extra.heal_prior {
            map.serialize_entry("heal_prior", value)?;
        }
        if let Some(value) = &extra.instead {
            map.serialize_entry("instead", value)?;
        }
        if let Some(value) = &extra.reflexive {
            map.serialize_entry("reflexive", value)?;
        }
        if let Some(value) = &extra.exile_link {
            map.serialize_entry("exile_link", value)?;
        }
        map.end()
    }
}
