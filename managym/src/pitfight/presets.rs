//! The Round 1 and carryover Fights every host starts from.
use super::{BasicLand::*, Fight, SeatBuild, Upgrade, UpgradeKind};

pub const PRESETS: [&str; 2] = ["round1", "carryover"];

fn build(hand: &[&str], basics: [super::BasicLand; 3], sideboard: &str) -> SeatBuild {
    SeatBuild {
        hand: hand.iter().map(|&name| name.into()).collect(),
        basics,
        sideboard: vec![sideboard.into()],
        treasures: 0,
        poison: 0,
        upgrades: vec![],
    }
}

/// A named preset Fight, seat 0 first.
pub fn preset(name: &str) -> Option<Fight> {
    let mut builds = [
        build(
            &[
                "Bonecrusher Giant",
                "Lightning Bolt",
                "Captain Lannery Storm",
            ],
            [Mountain; 3],
            "Boros Charm",
        ),
        build(
            &["Mantis Rider", "Mother of Runes", "Voice of Victory"],
            [Plains, Island, Mountain],
            "Dovin's Veto",
        ),
    ];
    match name {
        "round1" => Some(Fight { stage: 3, builds }),
        "carryover" => {
            builds[0].hand.push("Goldspan Dragon".into());
            builds[0].upgrades.push(Upgrade {
                kind: UpgradeKind::MuzziosPreparations,
                chosen_name: "Goldspan Dragon".into(),
                revealed: true,
            });
            builds[0].poison = 3;
            builds[0].treasures = 2;
            builds[1] = SeatBuild {
                poison: 1,
                treasures: 1,
                upgrades: vec![Upgrade {
                    kind: UpgradeKind::ImmediateAction,
                    chosen_name: "Great Sable Stag".into(),
                    revealed: false,
                }],
                ..build(
                    &[
                        "Great Sable Stag",
                        "Kitchen Finks",
                        "Pugnacious Hammerskull",
                        "Prosperous Innkeeper",
                    ],
                    [Forest; 3],
                    "Living Wish",
                )
            };
            Some(Fight { stage: 4, builds })
        }
        _ => None,
    }
}
