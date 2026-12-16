//! Dungeons (CR 309) as static room graphs, and a player's progress through
//! one (CR 701.49). A dungeon is not an object: the venture marker is a pair
//! of indices on the player, so forks copy three bytes and no zone changes.

/// The dungeons a player can enter by venturing (CR 309.2a, 701.49a).
/// Undercity is entered only by initiative and is not here.
#[derive(
    managym_state_derive::Authoring,
    managym_state_derive::CatalogBin,
    Clone,
    Copy,
    Debug,
    PartialEq,
    Eq,
    Hash,
    PartialOrd,
    Ord,
    serde::Serialize,
    serde::Deserialize,
    crate::walk::Walk,
)]
pub enum DungeonId {
    LostMineOfPhandelver,
    DungeonOfTheMadMage,
    TombOfAnnihilation,
}

impl DungeonId {
    /// Order in which venturing offers the dungeons (CR 701.49a).
    pub const ALL: [DungeonId; 3] = [
        DungeonId::LostMineOfPhandelver,
        DungeonId::DungeonOfTheMadMage,
        DungeonId::TombOfAnnihilation,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::LostMineOfPhandelver => "Lost Mine of Phandelver",
            Self::DungeonOfTheMadMage => "Dungeon of the Mad Mage",
            Self::TombOfAnnihilation => "Tomb of Annihilation",
        }
    }

    fn bit(self) -> u8 {
        1 << self as u8
    }

    /// The rooms, topmost first (CR 309.2b); room 0 is the entry room.
    pub fn rooms(self) -> &'static [Room] {
        match self {
            Self::LostMineOfPhandelver => &LOST_MINE,
            Self::DungeonOfTheMadMage => &MAD_MAGE,
            Self::TombOfAnnihilation => &TOMB,
        }
    }

    pub fn room(self, index: u8) -> Option<&'static Room> {
        self.rooms().get(index as usize)
    }
}

/// One room: its name and the rooms its arrows point to (CR 309.2c). A room
/// with no arrows is the bottommost room (CR 309.2b).
#[derive(Debug, PartialEq, Eq)]
pub struct Room {
    pub name: &'static str,
    pub next: &'static [u8],
}

const fn room(name: &'static str, next: &'static [u8]) -> Room {
    Room { name, next }
}

static LOST_MINE: [Room; 7] = [
    room("Cave Entrance", &[1, 2]),
    room("Goblin Lair", &[3, 4]),
    room("Mine Tunnels", &[4, 5]),
    room("Storeroom", &[6]),
    room("Dark Pool", &[6]),
    room("Fungi Cavern", &[6]),
    room("Temple of Dumathoin", &[]),
];

static MAD_MAGE: [Room; 9] = [
    room("Yawning Portal", &[1]),
    room("Dungeon Level", &[2, 3]),
    room("Goblin Bazaar", &[4]),
    room("Twisted Caverns", &[4]),
    room("Lost Level", &[5, 6]),
    room("Runestone Caverns", &[7]),
    room("Muiral's Graveyard", &[7]),
    room("Deep Mines", &[8]),
    room("Mad Wizard's Lair", &[]),
];

static TOMB: [Room; 5] = [
    room("Trapped Entry", &[1, 2]),
    room("Veils of Fear", &[3]),
    room("Oubliette", &[4]),
    room("Sandfall Cell", &[4]),
    room("Cradle of the Death God", &[]),
];

/// A player's venture marker and completed dungeons (CR 309.7).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct PlayerDungeon {
    /// The dungeon the player is in and the room their marker is on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub current: Option<(DungeonId, u8)>,
    /// Bit per `DungeonId`: dungeons this player has completed.
    #[serde(default, skip_serializing_if = "crate::is_zero")]
    pub completed: u8,
}

impl PlayerDungeon {
    pub fn is_empty(&self) -> bool {
        *self == Self::default()
    }

    pub fn has_completed(&self, dungeon: DungeonId) -> bool {
        self.completed & dungeon.bit() != 0
    }

    /// CR 309.7: "completed a dungeon" counts any dungeon.
    pub fn has_completed_any(&self) -> bool {
        self.completed != 0
    }

    /// CR 309.6: the marker is on the bottommost room.
    pub fn on_bottommost_room(&self) -> bool {
        self.current
            .and_then(|(dungeon, room)| dungeon.room(room))
            .is_some_and(|room| room.next.is_empty())
    }

    /// CR 704.5t / 701.49c: remove the dungeon, remembering it as completed.
    pub fn complete(&mut self) {
        if let Some((dungeon, _)) = self.current.take() {
            self.completed |= dungeon.bit();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_arrow_points_at_a_room_and_each_dungeon_ends_once() {
        for dungeon in DungeonId::ALL {
            let rooms = dungeon.rooms();
            for room in rooms.iter() {
                assert!(room.next.iter().all(|&next| (next as usize) < rooms.len()));
            }
            let bottom = rooms.iter().filter(|r| r.next.is_empty());
            assert_eq!(bottom.count(), 1, "{dungeon:?}");
        }
    }

    #[test]
    fn completing_clears_marker_and_remembers_dungeon() {
        let mut dungeon = PlayerDungeon {
            current: Some((DungeonId::TombOfAnnihilation, 4)),
            completed: 0,
        };
        assert!(dungeon.on_bottommost_room());
        dungeon.complete();
        assert!(dungeon.current.is_none() && dungeon.has_completed_any());
        assert!(dungeon.has_completed(DungeonId::TombOfAnnihilation));
        assert!(!dungeon.has_completed(DungeonId::LostMineOfPhandelver));
    }
}
