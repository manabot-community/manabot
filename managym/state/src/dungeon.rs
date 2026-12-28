//! Dungeons (CR 309) as catalog room graphs, and a player's progress through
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
}

/// CR 309.2b. The first room is the entrance. Arrows are indices in this list.
#[derive(
    managym_state_derive::Authoring,
    crate::catalog_bin::CatalogBin,
    crate::walk::Walk,
    Clone,
    Debug,
    PartialEq,
    Eq,
)]
pub struct DungeonDefinition {
    pub id: DungeonId,
    pub rooms: Vec<DungeonRoomDefinition>,
}

/// CR 309.4. Entering the room triggers its program.
#[derive(
    managym_state_derive::Authoring,
    crate::catalog_bin::CatalogBin,
    crate::walk::Walk,
    Clone,
    Debug,
    PartialEq,
    Eq,
)]
pub struct DungeonRoomDefinition {
    pub name: &'static str,
    pub next: Vec<u8>,
    pub effects: Vec<crate::ability::Effect>,
}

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

const _: () = assert!(std::mem::size_of::<PlayerDungeon>() == 3);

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
    fn completing_clears_marker_and_remembers_dungeon() {
        let mut dungeon = PlayerDungeon {
            current: Some((DungeonId::TombOfAnnihilation, 4)),
            completed: 0,
        };
        dungeon.complete();
        assert!(dungeon.current.is_none() && dungeon.has_completed_any());
        assert!(dungeon.has_completed(DungeonId::TombOfAnnihilation));
        assert!(!dungeon.has_completed(DungeonId::LostMineOfPhandelver));
    }
}
