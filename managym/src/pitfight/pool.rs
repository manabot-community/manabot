use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, LazyLock},
};

use crate::{agent::action::AgentError, cards::content_pack::card_sets, state::card::InsetSpell};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PoolCard {
    pub oracle_id: &'static str,
    pub name: &'static str,
    faces: (&'static str, Option<&'static str>),
}

impl PoolCard {
    /// CR 201.4f permits choosing an individual face name.
    pub fn faces(self) -> impl Iterator<Item = &'static str> {
        std::iter::once(self.faces.0).chain(self.faces.1)
    }
}

#[derive(Debug, Default)]
struct PoolData {
    cards: Vec<PoolCard>,
    aliases: HashMap<String, usize>,
    faces: HashSet<&'static str>,
}

impl PoolData {
    fn insert(&mut self, card: PoolCard) {
        if self.aliases.contains_key(card.oracle_id) {
            return;
        }
        let index = self.cards.len();
        self.aliases.insert(card.oracle_id.into(), index);
        self.aliases.insert(card.name.into(), index);
        if let (first, Some(second)) = card.faces {
            self.aliases.insert(format!("{first} // {second}"), index);
        }
        self.faces.extend(card.faces());
        self.cards.push(card);
    }
}

static CATALOG: LazyLock<CardPool> = LazyLock::new(|| {
    let sets = card_sets();
    let mut data = PoolData::default();
    for card in (sets.cards)() {
        if card.printed.types.is_conspiracy() {
            continue;
        }
        let Some(oracle_id) = (sets.oracle_id_by_key)(card.key) else {
            continue;
        };
        let name = card.printed.name.as_str();
        let faces = match &card.printed.inset {
            Some(InsetSpell::Split { left, right }) => {
                (left.name.as_str(), Some(right.name.as_str()))
            }
            Some(InsetSpell::Adventure(f) | InsetSpell::Omen(f) | InsetSpell::Prepared(f)) => {
                (name, Some(f.name.as_str()))
            }
            _ => (name, card.back_face.as_ref().map(|f| f.name.as_str())),
        };
        data.insert(PoolCard {
            oracle_id,
            name,
            faces,
        });
    }
    CardPool(Arc::new(data))
});

static CRUCIBLE: LazyLock<CardPool> = LazyLock::new(|| {
    let mut data = PoolData::default();
    for row in include_str!("pool.tsv").lines().skip(1) {
        if let Some(card) = row.split_once('\t').and_then(|(id, _)| catalog_card(id)) {
            data.insert(card);
        }
    }
    CardPool(Arc::new(data))
});

/// A reusable set of eligible cards. Builds remain singleton.
#[derive(Clone, Debug)]
pub struct CardPool(Arc<PoolData>);

impl Default for CardPool {
    fn default() -> Self {
        Self::crucible()
    }
}

impl CardPool {
    pub fn crucible() -> Self {
        CRUCIBLE.clone()
    }
    pub fn catalog() -> Self {
        CATALOG.clone()
    }

    pub fn new(entries: impl IntoIterator<Item = impl AsRef<str>>) -> Result<Self, AgentError> {
        let mut data = PoolData::default();
        for entry in entries {
            let entry = entry.as_ref();
            data.insert(
                catalog_card(entry).ok_or_else(|| {
                    AgentError(format!("unsupported Pitfight pool card: {entry}"))
                })?,
            );
        }
        if data.cards.is_empty() {
            return Err(AgentError("Pitfight card pool must not be empty".into()));
        }
        Ok(Self(Arc::new(data)))
    }

    pub fn cards(&self) -> &[PoolCard] {
        &self.0.cards
    }
    pub fn len(&self) -> usize {
        self.cards().len()
    }
    pub fn is_empty(&self) -> bool {
        self.cards().is_empty()
    }
    pub fn resolve(&self, entry: &str) -> Option<PoolCard> {
        self.0.aliases.get(entry).map(|&i| self.0.cards[i])
    }
    pub fn is_face_name(&self, name: &str) -> bool {
        self.0.faces.contains(name)
    }
    pub fn reads_graveyard_order(&self) -> bool {
        self.cards().iter().any(|card| {
            crate::flow::history_reads::HistoryReads::card_name_reads_graveyard_order(card.name)
        })
    }
}

pub fn catalog_card(entry: &str) -> Option<PoolCard> {
    CATALOG.resolve(entry)
}

pub fn pool() -> impl Iterator<Item = PoolCard> {
    CRUCIBLE.cards().iter().copied()
}

/// Printed names of every card in the default pool, sorted.
pub fn names() -> &'static [&'static str] {
    static NAMES: LazyLock<Vec<&str>> = LazyLock::new(|| {
        let mut names: Vec<_> = pool().map(|card| card.name).collect();
        names.sort_unstable();
        names
    });
    &NAMES
}
