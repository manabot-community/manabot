use managym::pitfight::{catalog_card, BasicLand, PoolCard, UpgradeKind};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use wasm_bindgen::prelude::*;

pub type PrintingMap = BTreeMap<String, String>;
const DATA: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/printings.bin"));
const EXTRAS: &str = include_str!("../data/extras.tsv");

fn uuid(id: &str) -> Option<[u8; 16]> {
    if id.len() != 36
        || !id.bytes().enumerate().all(|(i, b)| match i {
            8 | 13 | 18 | 23 => b == b'-',
            _ => b.is_ascii_hexdigit(),
        })
    {
        return None;
    }
    Some(
        u128::from_str_radix(&id.replace('-', ""), 16)
            .ok()?
            .to_be_bytes(),
    )
}

fn bundled(key: [u8; 16]) -> Option<String> {
    let (rows, _) = DATA.as_chunks::<32>();
    let i = rows.binary_search_by(|row| row[..16].cmp(&key)).ok()?;
    let hex = format!(
        "{:032x}",
        u128::from_be_bytes(rows[i][16..].try_into().ok()?)
    );
    Some(format!(
        "{}-{}-{}-{}-{}",
        &hex[..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..]
    ))
}

pub enum Card {
    Pool(PoolCard),
    Basic(BasicLand),
    Upgrade(UpgradeKind),
}

fn extra(name: &str) -> Option<Card> {
    name.parse()
        .map(Card::Basic)
        .or_else(|_| name.parse().map(Card::Upgrade))
        .ok()
}

fn printing_to_oracle(id: &str, map: &PrintingMap) -> Result<String, &'static str> {
    let error = "unmapped_scryfall_id";
    let key = uuid(id).ok_or(error)?;
    map.get(&id.to_ascii_lowercase())
        .cloned()
        .or_else(|| bundled(key))
        .filter(|oracle| uuid(oracle).is_some())
        .ok_or(error)
}

pub fn resolve(id: &str, map: &PrintingMap) -> Result<(String, Card), &'static str> {
    let oracle = printing_to_oracle(id, map)?;
    let card = EXTRAS
        .lines()
        .filter_map(|l| l.split_once('\t'))
        .find(|(o, _)| *o == oracle)
        .and_then(|(_, name)| extra(name))
        .or_else(|| catalog_card(&oracle).map(Card::Pool))
        .ok_or("unmapped_scryfall_id")?;
    Ok((oracle, card))
}

#[wasm_bindgen]
pub fn printing_count() -> usize {
    DATA.len() / 32
}

#[wasm_bindgen]
pub fn resolve_json(id: &str, map: &str) -> String {
    let Some((oracle, card)) = serde_json::from_str(map)
        .ok()
        .and_then(|m| resolve(id, &m).ok())
    else {
        return "null".into();
    };
    let mut entry = match card {
        Card::Pool(c) => json!({"kind":"pool","name":c.name,"faces":c.faces().collect::<Vec<_>>()}),
        Card::Basic(land) => json!({"kind":"basic","land":land.as_ref()}),
        Card::Upgrade(kind) => json!({"kind":"upgrade","upgradeKind":kind.as_ref()}),
    };
    entry["oracleId"] = Value::String(oracle);
    entry["scryfallId"] = json!(id);
    entry.to_string()
}

#[test]
fn paper_printings_cover_catalog() {
    use managym::pitfight::pool;
    use std::{collections::BTreeSet, fs};
    let rows: BTreeMap<_, _> = include_str!("../data/printings.tsv")
        .lines()
        .map(|l| l.split_once('\t').unwrap())
        .collect();
    let ids: BTreeSet<_> = rows.values().copied().collect();
    assert_eq!(
        ids,
        pool()
            .map(|c| c.oracle_id)
            .chain(EXTRAS.lines().map(|l| l.split_once('\t').unwrap().0))
            .collect()
    );
    for line in EXTRAS.lines() {
        let (oracle, name) = line.split_once('\t').unwrap();
        let id = rows.iter().find(|(_, value)| **value == oracle).unwrap().0;
        let info: Value = serde_json::from_str(&resolve_json(id, "{}")).unwrap();
        assert_eq!(info["oracleId"], oracle);
        assert!(info["land"] == name || info["upgradeKind"] == name);
    }
    for (&id, &oracle) in &rows {
        assert_eq!(bundled(uuid(id).unwrap()).as_deref(), Some(oracle));
    }
    let mut authored = BTreeSet::new();
    for path in fs::read_dir("../managym/cards/src/printings").unwrap() {
        let path = path.unwrap().path();
        if path.extension().is_none_or(|x| x != "tsv") {
            continue;
        }
        let data = fs::read_to_string(format!(
            "../managym/cards/data/{}.json",
            path.file_stem().unwrap().to_str().unwrap()
        ))
        .unwrap();
        let cards: Vec<Value> = serde_json::from_str(&data).unwrap();
        for line in fs::read_to_string(path).unwrap().lines() {
            let mut cols = line.split('\t');
            let key = cols.next().unwrap();
            let oracle = cols.next().unwrap();
            if ids.contains(oracle) {
                let card = cards.iter().find(|c| c["key"] == key).unwrap();
                assert_eq!(
                    rows.get(card["scryfall_id"].as_str().unwrap()),
                    Some(&oracle),
                    "{key}"
                );
                authored.insert(oracle.to_owned());
            }
        }
    }
    assert!(pool().all(|card| authored.contains(card.oracle_id)));
}
