use crate::printings::{resolve, Card, PrintingMap};
use managym::pitfight::{
    BasicLand, Fight, PoolCard, SeatBuild, Section, Slot, Upgrade, UpgradeKind,
};
use serde::Deserialize;
use serde_json::{json, Value};
use std::collections::BTreeSet;

const INVALID: &str = "invalid_build";
type Check<T> = Result<T, &'static str>;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Submission {
    pub stage: u8,
    builds: [Build; 2],
    #[serde(default)]
    printing_map: PrintingMap,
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

fn pool_card(id: &str, map: &PrintingMap) -> Check<PoolCard> {
    match resolve(id, map)?.1 {
        Card::Pool(c) => Ok(c),
        _ => Err(INVALID),
    }
}

fn extra<'a>(id: Option<&str>, key: Option<&'a str>, map: &PrintingMap) -> Check<&'a str> {
    match (id, key) {
        (Some(id), None) => match resolve(id, map)?.1 {
            Card::Extra(k) => Ok(k),
            _ => Err(INVALID),
        },
        (None, Some(k)) => Ok(k),
        _ => Err(INVALID),
    }
}

pub(crate) const KINDS: [(&str, UpgradeKind); 4] = [
    ("bragos_favor", UpgradeKind::BragosFavor),
    ("immediate_action", UpgradeKind::ImmediateAction),
    ("muzzios_preparations", UpgradeKind::MuzziosPreparations),
    ("unexpected_potential", UpgradeKind::UnexpectedPotential),
];

pub fn kind_key(kind: UpgradeKind) -> Option<&'static str> {
    KINDS.iter().find(|(_, k)| *k == kind).map(|(key, _)| *key)
}

impl Submission {
    pub fn admit(self) -> Check<(Fight, [Labels; 2])> {
        let mut seen = BTreeSet::new();
        let [first, second] = self.builds;
        let (a, x) = first.admit(0, &self.printing_map, &mut seen)?;
        let (b, y) = second.admit(1, &self.printing_map, &mut seen)?;
        Ok((
            Fight {
                stage: self.stage,
                builds: [a, b],
            },
            [x, y],
        ))
    }
}

impl Build {
    fn admit(
        self,
        seat: usize,
        map: &PrintingMap,
        seen: &mut BTreeSet<String>,
    ) -> Check<(SeatBuild, Labels)> {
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
                    let card = pool_card(&p.scryfall_id, map)?;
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
                Basic::Printing(p) => (p.instance_id, Some(p.scryfall_id), None),
                Basic::Land { instance_id, land } => (instance_id, None, Some(land)),
            };
            basics.push(match extra(printing.as_deref(), land.as_deref(), map)? {
                "Mountain" => BasicLand::Mountain,
                "Plains" => BasicLand::Plains,
                "Island" => BasicLand::Island,
                "Swamp" => BasicLand::Swamp,
                "Forest" => BasicLand::Forest,
                _ => return Err(INVALID),
            });
            basic_ids.push(label(id, printing, "basic", index)?);
        }
        let mut upgrades = Vec::new();
        let mut upgrade_ids = Vec::new();
        for (index, a) in self.upgrades.into_iter().enumerate() {
            let key = extra(a.scryfall_id.as_deref(), a.kind.as_deref(), map)?;
            let kind = KINDS.iter().find(|(k, _)| *k == key).ok_or(INVALID)?.1;
            let chosen_name = pool_card(&a.target_scryfall_id, map)?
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
