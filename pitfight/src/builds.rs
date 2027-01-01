use crate::printings::{resolve, Card, PrintingMap};
use managym::pitfight::{
    CardPool, DecklistDisclosure, Fight, FightOptions, PoolCard, SeatBuild, Section, Slot, Upgrade,
};
use managym::state::player::GameSetup;
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeSet;

const INVALID: &str = "invalid_build";
type Check<T> = Result<T, &'static str>;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Submission {
    stage: u8,
    #[serde(default, deserialize_with = "explicit_pool")]
    card_pool: Option<Value>,
    #[serde(default = "closed")]
    build_visibility: DecklistDisclosure,
    builds: [Build; 2],
    #[serde(default)]
    printing_map: PrintingMap,
}

// Only an omitted pool selects Crucible. Explicit null is invalid.
fn explicit_pool<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(d).map(Some)
}

fn closed() -> DecklistDisclosure {
    DecklistDisclosure::Closed
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Build {
    hand: Vec<Printing>,
    basics: [Basic; 3],
    sideboard: Vec<Printing>,
    treasures: u8,
    poison: u8,
    upgrades: Vec<Agenda>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Printing {
    instance_id: String,
    scryfall_id: String,
}

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields, rename_all_fields = "camelCase")]
enum Basic {
    Printing(Printing),
    Land { instance_id: String, land: String },
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Agenda {
    instance_id: String,
    scryfall_id: Option<String>,
    kind: Option<String>,
    target_scryfall_id: String,
    #[serde(default)]
    target_face_index: usize,
    revealed: bool,
}

pub struct Labels {
    hand: Vec<Value>,
    basics: Vec<Value>,
    sideboard: Vec<Value>,
    upgrades: Vec<Value>,
}

impl Labels {
    pub fn get(&self, slot: Slot) -> &Value {
        match slot.section {
            Section::Hand => &self.hand,
            Section::Sideboard => &self.sideboard,
            Section::Basic => &self.basics,
            Section::Upgrade => &self.upgrades,
        }
        .get(slot.index)
        .unwrap_or(&Value::Null)
    }
}

impl Submission {
    pub fn admit(self) -> Check<(GameSetup, [Labels; 2])> {
        let pool = match self.card_pool {
            None => CardPool::crucible(),
            Some(entries) => CardPool::new(
                serde_json::from_value::<Vec<String>>(entries).map_err(|_| "invalid_pool")?,
            )
            .map_err(|_| "invalid_pool")?,
        };
        let options = FightOptions {
            pool,
            decklists: self.build_visibility,
        };
        admit(self.stage, self.builds, &self.printing_map, options)
    }

    pub fn replay(
        stage: u8,
        builds: &str,
        map: &str,
        build_visibility: DecklistDisclosure,
        pool: CardPool,
    ) -> Check<(GameSetup, [Labels; 2])> {
        let options = FightOptions {
            pool,
            decklists: build_visibility,
        };
        admit(
            stage,
            serde_json::from_str(builds).map_err(|_| INVALID)?,
            &serde_json::from_str(map).map_err(|_| INVALID)?,
            options,
        )
    }
}

fn admit(
    stage: u8,
    [first, second]: [Build; 2],
    map: &PrintingMap,
    options: FightOptions,
) -> Check<(GameSetup, [Labels; 2])> {
    let mut seen = BTreeSet::new();
    let (a, labels_a) = first.admit(0, map, &options.pool, &mut seen)?;
    let (b, labels_b) = second.admit(1, map, &options.pool, &mut seen)?;
    let fight = Fight {
        stage,
        builds: [a, b],
    };
    let setup = fight.setup_with(&options).map_err(|_| INVALID)?;
    Ok((setup, [labels_a, labels_b]))
}

impl Build {
    fn admit(
        self,
        seat: usize,
        map: &PrintingMap,
        pool: &CardPool,
        seen: &mut BTreeSet<String>,
    ) -> Check<(SeatBuild, Labels)> {
        let pool_card = |id: &str| -> Check<PoolCard> {
            let (oracle, _) = resolve(id, map)?;
            pool.resolve(&oracle).ok_or(INVALID)
        };
        let mut label = |id: String, printing: Option<String>, section: &str, index: usize| {
            if id.trim().is_empty() || !seen.insert(id.clone()) {
                return Err("duplicate_instance_id");
            }
            Ok(
                json!({"seat":seat,"index":index,"section":section,"instanceId":id,"scryfallId":printing}),
            )
        };
        let mut cards =
            |entries: Vec<Printing>, section: &str| -> Check<(Vec<String>, Vec<Value>)> {
                let mut rows = Vec::new();
                for (index, p) in entries.into_iter().enumerate() {
                    let card = pool_card(&p.scryfall_id)?;
                    rows.push((
                        card,
                        label(p.instance_id, Some(p.scryfall_id), section, index)?,
                    ));
                }
                // SeatBuild::admit stores the sideboard in a BTreeMap keyed by canonical printed name.
                if section == "sideboard" {
                    rows.sort_by_key(|(c, _)| c.name);
                }
                Ok(rows
                    .into_iter()
                    .map(|(c, v)| (c.oracle_id.to_owned(), v))
                    .unzip())
            };
        let (hand, hand_ids) = cards(self.hand, "hand")?;
        let (sideboard, side_ids) = cards(self.sideboard, "sideboard")?;
        let mut basics = Vec::new();
        let mut basic_ids = Vec::new();
        for (index, basic) in self.basics.into_iter().enumerate() {
            let (id, printing, land) = match basic {
                Basic::Printing(p) => {
                    let Card::Basic(land) = resolve(&p.scryfall_id, map)?.1 else {
                        return Err(INVALID);
                    };
                    (p.instance_id, Some(p.scryfall_id), land)
                }
                Basic::Land { instance_id, land } => {
                    (instance_id, None, land.parse().map_err(|_| INVALID)?)
                }
            };
            basics.push(land);
            basic_ids.push(label(id, printing, "basic", index)?);
        }
        let mut upgrades = Vec::new();
        let mut upgrade_ids = Vec::new();
        for (index, a) in self.upgrades.into_iter().enumerate() {
            let kind = match (&a.scryfall_id, &a.kind) {
                (Some(id), None) => {
                    let Card::Upgrade(kind) = resolve(id, map)?.1 else {
                        return Err(INVALID);
                    };
                    kind
                }
                (None, Some(key)) => key.parse().map_err(|_| INVALID)?,
                _ => return Err(INVALID),
            };
            let chosen_name = pool_card(&a.target_scryfall_id)?
                .faces()
                .nth(a.target_face_index)
                .ok_or(INVALID)?
                .to_owned();
            upgrades.push(Upgrade {
                kind,
                chosen_name,
                revealed: a.revealed,
            });
            upgrade_ids.push(label(a.instance_id, a.scryfall_id, "upgrade", index)?);
        }
        Ok((
            SeatBuild {
                hand,
                sideboard,
                basics: basics.try_into().map_err(|_| INVALID)?,
                upgrades,
                poison: self.poison,
                treasures: self.treasures,
            },
            Labels {
                hand: hand_ids,
                sideboard: side_ids,
                basics: basic_ids,
                upgrades: upgrade_ids,
            },
        ))
    }
}
