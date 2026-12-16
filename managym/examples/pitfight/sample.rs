use managym::pitfight::{self, BasicLand::*, UpgradeKind};

pub fn fight(carry: bool) -> pitfight::Fight {
    let mut builds = [
        pitfight::SeatBuild {
            hand: [
                "Bonecrusher Giant",
                "Lightning Bolt",
                "Captain Lannery Storm",
            ]
            .map(String::from)
            .into(),
            basics: [Mountain; 3],
            sideboard: vec!["Boros Charm".into()],
            treasures: 0,
            poison: 0,
            upgrades: vec![],
        },
        pitfight::SeatBuild {
            hand: ["Mantis Rider", "Mother of Runes", "Voice of Victory"]
                .map(String::from)
                .into(),
            basics: [Plains, Island, Mountain],
            sideboard: vec!["Dovin's Veto".into()],
            treasures: 0,
            poison: 0,
            upgrades: vec![],
        },
    ];
    if carry {
        builds[0].hand.push("Goldspan Dragon".into());
        builds[0].upgrades.push(pitfight::Upgrade {
            kind: UpgradeKind::MuzziosPreparations,
            chosen_name: "Goldspan Dragon".into(),
            revealed: true,
        });
        builds[0].poison = 3;
        builds[0].treasures = 2;
        builds[1] = pitfight::SeatBuild {
            hand: [
                "Great Sable Stag",
                "Kitchen Finks",
                "Pugnacious Hammerskull",
                "Prosperous Innkeeper",
            ]
            .map(String::from)
            .into(),
            basics: [Forest; 3],
            sideboard: vec!["Living Wish".into()],
            poison: 1,
            upgrades: vec![pitfight::Upgrade {
                kind: UpgradeKind::ImmediateAction,
                chosen_name: "Great Sable Stag".into(),
                revealed: false,
            }],
            treasures: 1,
        };
    }
    pitfight::Fight {
        stage: if carry { 4 } else { 3 },
        builds,
    }
}
