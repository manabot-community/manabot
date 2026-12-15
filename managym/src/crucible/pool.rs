use std::{collections::HashMap, sync::LazyLock};

use crate::cards::content_pack::card_sets;

static NAMES: LazyLock<HashMap<&str, &str>> = LazyLock::new(|| {
    let sets = card_sets();
    let catalog = (sets.cards)();
    let mut names = HashMap::new();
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
        for alias in [oracle, name, printed] {
            names.insert(alias, printed);
        }
    }
    names
});

pub(super) fn resolve(alias: &str) -> Option<&'static str> {
    NAMES.get(alias).copied()
}

pub(super) fn is_face_name(name: &str) -> bool {
    include_str!("pool.tsv")
        .lines()
        .skip(1)
        .filter_map(|row| row.split_once("\t1\t"))
        .any(|(_, printed)| printed.split(" // ").any(|face| face == name))
}
