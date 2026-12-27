//! Compact rule symbols. IDs are local to this process. The catalog, replays,
//! and comparisons that determine choice order use the original spelling.

use crate::{
    catalog_bin::{CatalogBin, Reader},
    subtype::{subtype_index, SubtypeCategory, SUBTYPES},
};
use std::{
    cmp::Ordering,
    collections::HashMap,
    fmt,
    sync::{LazyLock, RwLock},
};

/// Only names outside the immutable vocabulary need storage. A symbol can
/// outlive any game or pack, so each distinct spelling lives for the process.
#[derive(Default)]
struct SymbolInterner {
    names: Vec<&'static str>,
    indices: HashMap<&'static str, u32>,
}

impl SymbolInterner {
    fn intern(&mut self, name: &str) -> u32 {
        if let Some(&index) = self.indices.get(name) {
            return index;
        }
        let index = self.names.len() as u32;
        let name = Box::leak(name.to_owned().into_boxed_str());
        self.names.push(name);
        self.indices.insert(name, index);
        index
    }
}

static EXTRA_SUBTYPES: LazyLock<RwLock<SymbolInterner>> = LazyLock::new(Default::default);

/// CR 205.3. Catalog subtypes use the sorted rules table directly.
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct SubtypeId(u32);

const _: () = assert!(std::mem::size_of::<SubtypeId>() == 4);

impl SubtypeId {
    pub(crate) fn index(&self) -> Option<usize> {
        let index = self.0 as usize;
        (index < SUBTYPES.len()).then_some(index)
    }

    pub fn category(self) -> Option<SubtypeCategory> {
        self.index().map(|i| SUBTYPES[i].1)
    }

    pub fn is_creature_type(self) -> bool {
        self.category() == Some(SubtypeCategory::Creature)
    }

    pub fn corresponds_to(self, card_type: crate::card::CardType) -> bool {
        self.category()
            .is_some_and(|category| category.corresponds_to(card_type))
    }

    pub fn as_str(&self) -> &'static str {
        if let Some(index) = self.index() {
            return SUBTYPES[index].0;
        }
        EXTRA_SUBTYPES
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .names[self.0 as usize - SUBTYPES.len()]
    }
}

impl From<&str> for SubtypeId {
    fn from(name: &str) -> Self {
        if let Some(index) = subtype_index(name) {
            return Self(index as u32);
        }
        let mut extra = EXTRA_SUBTYPES.write().unwrap_or_else(|e| e.into_inner());
        Self(SUBTYPES.len() as u32 + extra.intern(name))
    }
}

impl std::ops::Deref for SubtypeId {
    type Target = str;
    fn deref(&self) -> &str {
        self.as_str()
    }
}

impl std::borrow::Borrow<str> for SubtypeId {
    fn borrow(&self) -> &str {
        self.as_str()
    }
}

impl std::hash::Hash for SubtypeId {
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        self.as_str().hash(state)
    }
}

impl Ord for SubtypeId {
    fn cmp(&self, other: &Self) -> Ordering {
        self.as_str().cmp(other.as_str())
    }
}

impl PartialOrd for SubtypeId {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

impl PartialEq<str> for SubtypeId {
    fn eq(&self, other: &str) -> bool {
        self.as_str() == other
    }
}

impl PartialEq<&str> for SubtypeId {
    fn eq(&self, other: &&str) -> bool {
        self.as_str() == *other
    }
}

impl PartialEq<String> for SubtypeId {
    fn eq(&self, other: &String) -> bool {
        self.as_str() == other
    }
}

impl fmt::Debug for SubtypeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Debug::fmt(self.as_str(), f)
    }
}

impl fmt::Display for SubtypeId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

impl serde::Serialize for SubtypeId {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(self.as_str())
    }
}

impl<'de> serde::Deserialize<'de> for SubtypeId {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer).map(|s| s.as_str().into())
    }
}

impl CatalogBin for SubtypeId {
    fn encode(&self, out: &mut Vec<u8>) {
        self.as_str().encode(out)
    }
    fn decode(input: &mut Reader) -> Self {
        <&'static str>::decode(input).into()
    }
}

#[cfg(feature = "authoring")]
impl crate::authoring::Authoring for SubtypeId {
    fn to_json(&self) -> crate::authoring::Json {
        crate::authoring::Json::str(self.as_str())
    }

    fn from_json(
        value: crate::authoring::Json,
        at: &mut crate::authoring::Path,
    ) -> Result<Self, crate::authoring::AuthoringError> {
        String::from_json(value, at).map(|s| s.as_str().into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::predicate::CardPredicate;

    #[test]
    fn subtype_order_and_wire_bytes_are_independent_of_intern_order() {
        let z = SubtypeId::from("Z-test");
        let a = SubtypeId::from("A-test");
        let mut ids = vec![z, "Goblin".into(), a, "Goblin".into()];
        ids.sort();
        ids.dedup();
        let names = ["A-test", "Goblin", "Z-test"];
        assert_eq!(ids, names);
        assert_eq!(
            serde_json::to_vec(&ids).unwrap(),
            serde_json::to_vec(&names).unwrap()
        );
        let mut bytes = Vec::new();
        ids.encode(&mut bytes);
        let mut expected = Vec::new();
        names.to_vec().encode(&mut expected);
        assert_eq!(bytes, expected);

        let first = CardPredicate::subtype("A-test");
        assert!(first < CardPredicate::subtype("Goblin"));
        assert!(first.matches_subtypes(&[a], false));
        assert!(!first.matches_subtypes(&[z], true));
        assert_eq!(
            serde_json::from_str::<CardPredicate>(r#"{"subtype":"A-test"}"#).unwrap(),
            first
        );
    }
}
