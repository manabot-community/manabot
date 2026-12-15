use std::{
    collections::{HashMap, HashSet},
    sync::LazyLock,
};

use crate::cards::content_pack::card_sets;

#[derive(Default)]
struct Pool {
    aliases: HashMap<&'static str, &'static str>,
    faces: HashSet<&'static str>,
    names: Vec<&'static str>,
}

static POOL: LazyLock<Pool> = LazyLock::new(|| {
    let sets = card_sets();
    let catalog = (sets.cards)();
    let mut pool = Pool::default();
    for row in include_str!("pool.tsv").lines().skip(1) {
        let Some((oracle, name)) = row.split_once("\t1\t") else {
            continue;
        };
        let Some(key) = (sets.key_by_oracle_id)(oracle) else {
            continue;
        };
        let Ok(index) = catalog.binary_search_by_key(&key, |card| card.key) else {
            continue;
        };
        let printed = catalog[index].printed.name.as_str();
        pool.faces.extend(name.split(" // "));
        pool.names.push(printed);
        for alias in [oracle, name, printed] {
            pool.aliases.insert(alias, printed);
        }
    }
    pool.names.sort_unstable();
    pool
});

/// Printed names of every card in the pool, sorted.
pub fn names() -> &'static [&'static str] {
    &POOL.names
}

pub(super) fn resolve(alias: &str) -> Option<&'static str> {
    POOL.aliases.get(alias).copied()
}

pub(super) fn is_face_name(name: &str) -> bool {
    POOL.faces.contains(name)
}
