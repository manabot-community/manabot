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
    sync::{LazyLock, OnceLock, RwLock},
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

/// A whole printed or effective name. Only rules that ask for individual
/// names (CR 709.4a) need to look up the halves.
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct NameId(u32);

const _: () = assert!(std::mem::size_of::<NameId>() == 4);

type ObjectNames = smallvec::SmallVec<[NameId; 2]>;

#[derive(Default)]
struct Names {
    entries: Vec<(&'static str, ObjectNames)>,
    ids: HashMap<&'static str, NameId>,
}

static CATALOG: OnceLock<Names> = OnceLock::new();
static DYNAMIC: LazyLock<RwLock<Names>> = LazyLock::new(Default::default);

impl NameId {
    pub const EMPTY: Self = Self(0);

    /// Process-local equality key for temporary lookups. Intern order must
    /// never affect game ordering, serialized data, or state hashes.
    pub const fn raw(self) -> u32 {
        self.0
    }

    pub fn is_empty(self) -> bool {
        self == Self::EMPTY
    }

    /// Publish everything decoded so far, including fixture names created
    /// before the pack. Existing IDs and their spellings must never move apart.
    pub fn freeze_catalog() {
        let mut names = DYNAMIC.write().unwrap_or_else(|e| e.into_inner());
        CATALOG.get_or_init(|| std::mem::take(&mut *names));
    }

    fn entry<T>(self, read: impl FnOnce(&(&'static str, ObjectNames)) -> T) -> T {
        let index = self.0 as usize - 1;
        if let Some(entry) = CATALOG.get().and_then(|table| table.entries.get(index)) {
            return read(entry);
        }
        let names = DYNAMIC.read().unwrap_or_else(|e| e.into_inner());
        // Publication may have raced the first lookup.
        let prefix = CATALOG.get().map_or(&[][..], |table| &table.entries[..]);
        read(
            prefix
                .get(index)
                .unwrap_or_else(|| &names.entries[index - prefix.len()]),
        )
    }

    pub fn as_str(&self) -> &'static str {
        if self.is_empty() {
            ""
        } else {
            self.entry(|entry| entry.0)
        }
    }

    pub fn parts(self) -> impl Iterator<Item = Self> {
        let parts = if self.is_empty() {
            ObjectNames::new()
        } else {
            self.entry(|entry| entry.1.clone())
        };
        parts.into_iter()
    }
}

impl From<&str> for NameId {
    fn from(name: &str) -> Self {
        if name.is_empty() {
            return Self::EMPTY;
        }
        let frozen = || CATALOG.get().and_then(|table| table.ids.get(name)).copied();
        if let Some(id) = frozen() {
            return id;
        }
        // Intern halves outside the lock. Ordinary names point to themselves.
        let mut parts = ObjectNames::new();
        let split = name.contains(" // ");
        if split {
            parts.extend(name.split(" // ").filter(|s| !s.is_empty()).map(Self::from));
        }
        let mut names = DYNAMIC.write().unwrap_or_else(|e| e.into_inner());
        if let Some(id) = frozen().or_else(|| names.ids.get(name).copied()) {
            return id;
        }
        let offset = CATALOG.get().map_or(0, |table| table.entries.len());
        let id = Self((offset + names.entries.len() + 1) as u32);
        if !split {
            parts.push(id);
        }
        let name = Box::leak(name.to_owned().into_boxed_str());
        names.entries.push((name, parts));
        names.ids.insert(name, id);
        id
    }
}

impl PartialEq<NameId> for String {
    fn eq(&self, other: &NameId) -> bool {
        other == self
    }
}

impl From<String> for NameId {
    fn from(name: String) -> Self {
        name.as_str().into()
    }
}

/// CR 205.4. Preserve spelling and order separately from membership. Both
/// "legendary" and "Legendary" occur in the catalog and in replay hashes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SupertypeMask(u8);

impl SupertypeMask {
    pub const LEGENDARY: Self = Self(1);

    pub fn contains(self, kind: Supertype) -> bool {
        self.0 & kind.mask().0 != 0
    }
}

const SUPERTYPES: [&str; 10] = [
    "Legendary",
    "Basic",
    "Snow",
    "World",
    "Ongoing",
    "legendary",
    "basic",
    "snow",
    "world",
    "ongoing",
];
static EXTRA_SUPERTYPES: LazyLock<RwLock<SymbolInterner>> = LazyLock::new(Default::default);

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Supertype(u32);

impl Supertype {
    pub const LEGENDARY: Self = Self(0);

    pub fn mask(self) -> SupertypeMask {
        let index = self.0 as usize;
        if index < SUPERTYPES.len() {
            return SupertypeMask(1 << (index % 5));
        }
        let text = self.as_str();
        SUPERTYPES[..5]
            .iter()
            .position(|s| s.eq_ignore_ascii_case(text))
            .map_or(SupertypeMask::default(), |index| SupertypeMask(1 << index))
    }

    pub fn as_str(&self) -> &'static str {
        let index = self.0 as usize;
        SUPERTYPES.get(index).copied().unwrap_or_else(|| {
            EXTRA_SUPERTYPES
                .read()
                .unwrap_or_else(|e| e.into_inner())
                .names[index - SUPERTYPES.len()]
        })
    }
}

impl From<&str> for Supertype {
    fn from(text: &str) -> Self {
        if let Some(index) = SUPERTYPES.iter().position(|s| *s == text) {
            return Self(index as u32);
        }
        let mut extra = EXTRA_SUPERTYPES.write().unwrap_or_else(|e| e.into_inner());
        Self(SUPERTYPES.len() as u32 + extra.intern(text))
    }
}

type Spellings = smallvec::SmallVec<[Supertype; 2]>;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Supertypes {
    mask: SupertypeMask,
    ordered: Spellings,
}

impl Supertypes {
    pub fn mask(&self) -> SupertypeMask {
        self.mask
    }

    pub fn push(&mut self, kind: Supertype) {
        self.mask.0 |= kind.mask().0;
        self.ordered.push(kind);
    }

    pub fn remove_legendary(&mut self) {
        self.ordered
            .retain(|s| s.mask() != SupertypeMask::LEGENDARY);
        self.mask.0 &= !SupertypeMask::LEGENDARY.0;
    }

    pub fn union(&self, other: &Self) -> Self {
        let mut out: Self = self.iter().chain(other.iter()).copied().collect();
        out.ordered.sort_unstable();
        out.ordered.dedup();
        out
    }
}

impl FromIterator<Supertype> for Supertypes {
    fn from_iter<T: IntoIterator<Item = Supertype>>(items: T) -> Self {
        let mut out = Self::default();
        for item in items {
            out.push(item);
        }
        out
    }
}

impl std::ops::Deref for Supertypes {
    type Target = [Supertype];
    fn deref(&self) -> &[Supertype] {
        &self.ordered
    }
}

impl<const N: usize> PartialEq<[&str; N]> for Supertypes {
    fn eq(&self, other: &[&str; N]) -> bool {
        self.ordered.as_slice() == other
    }
}

impl serde::Serialize for Supertypes {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.ordered.as_slice().serialize(serializer)
    }
}

impl crate::walk::Walk for Supertypes {
    fn walk(&self, visitor: &mut dyn crate::walk::Visitor) {
        visitor.node(self);
        self.ordered.walk(visitor);
    }
}

impl CatalogBin for Supertypes {
    fn encode(&self, out: &mut Vec<u8>) {
        self.ordered.encode(out)
    }
    fn decode(input: &mut Reader) -> Self {
        Spellings::decode(input).into_iter().collect()
    }
}

#[cfg(feature = "authoring")]
impl crate::authoring::Authoring for Supertypes {
    fn to_json(&self) -> crate::authoring::Json {
        self.ordered.to_json()
    }
    fn from_json(
        value: crate::authoring::Json,
        at: &mut crate::authoring::Path,
    ) -> Result<Self, crate::authoring::AuthoringError> {
        Spellings::from_json(value, at).map(|items| items.into_iter().collect())
    }
    fn absent() -> Option<Self> {
        Some(Self::default())
    }
    fn is_author_default(&self) -> bool {
        self.is_empty()
    }
}

macro_rules! text_symbol {
    ($ty:ty) => {
        impl std::ops::Deref for $ty {
            type Target = str;
            fn deref(&self) -> &str {
                self.as_str()
            }
        }

        impl std::borrow::Borrow<str> for $ty {
            fn borrow(&self) -> &str {
                self.as_str()
            }
        }

        impl std::hash::Hash for $ty {
            fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
                self.as_str().hash(state)
            }
        }

        impl Ord for $ty {
            fn cmp(&self, other: &Self) -> Ordering {
                self.as_str().cmp(other.as_str())
            }
        }

        impl PartialOrd for $ty {
            fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
                Some(self.cmp(other))
            }
        }

        impl PartialEq<str> for $ty {
            fn eq(&self, other: &str) -> bool {
                self.as_str() == other
            }
        }

        impl PartialEq<&str> for $ty {
            fn eq(&self, other: &&str) -> bool {
                self.as_str() == *other
            }
        }

        impl PartialEq<String> for $ty {
            fn eq(&self, other: &String) -> bool {
                self.as_str() == other
            }
        }

        impl fmt::Debug for $ty {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                fmt::Debug::fmt(self.as_str(), f)
            }
        }

        impl fmt::Display for $ty {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str(self.as_str())
            }
        }

        impl serde::Serialize for $ty {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                serializer.serialize_str(self.as_str())
            }
        }

        impl<'de> serde::Deserialize<'de> for $ty {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                String::deserialize(deserializer).map(|s| s.as_str().into())
            }
        }

        impl CatalogBin for $ty {
            fn encode(&self, out: &mut Vec<u8>) {
                self.as_str().encode(out)
            }
            fn decode(input: &mut Reader) -> Self {
                <&'static str>::decode(input).into()
            }
        }
    };
}

text_symbol!(SubtypeId);
text_symbol!(NameId);
text_symbol!(Supertype);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::predicate::CardPredicate;

    #[test]
    fn name_ids_survive_catalog_publication_and_keep_lexical_order() {
        let joined = NameId::from("Z-test // A-test");
        let z = NameId::from("Z-test");
        NameId::freeze_catalog();
        let a = NameId::from("A-test");
        let late = NameId::from("New // Z-test");
        assert_eq!(joined.parts().collect::<Vec<_>>(), [z, a]);
        assert_eq!(late.parts().collect::<Vec<_>>(), ["New", "Z-test"]);
        assert!(NameId::EMPTY.parts().next().is_none());
        assert_eq!(joined, NameId::from(joined.as_str()));
        let named = |id| CardPredicate::default().with(|fields| fields.named = Some(id));
        assert!(named(a) < named(z));
        assert!(!named(NameId::EMPTY).accepts_name(NameId::EMPTY));
        let predicate =
            CardPredicate::supertype("Legendary").with(|fields| fields.named = Some(joined));
        let wire = r#"{"named":"Z-test // A-test","supertype":"Legendary","card_type":null,"card_types_any":[],"subtype":null,"max_power":null,"min_mana_value":null}"#;
        assert_eq!(serde_json::to_string(&predicate).unwrap(), wire);
        assert_eq!(
            serde_json::from_str::<CardPredicate>(wire).unwrap(),
            predicate
        );
        let mut bytes = Vec::new();
        joined.encode(&mut bytes);
        let mut expected = Vec::new();
        "Z-test // A-test".encode(&mut expected);
        assert_eq!(bytes, expected);
    }

    #[test]
    fn supertype_membership_ignores_case_but_wire_order_and_spelling_survive_copies() {
        use crate::{card::PrintedCharacteristics, effect::CopyException, game_object::ObjectKind};
        let original = PrintedCharacteristics {
            name: "Ice".into(),
            supertypes: ["Snow".into(), "legendary".into()].into_iter().collect(),
            ..Default::default()
        };
        let mut copy = original.clone();
        CopyException::Nonlegendary.apply(&mut copy);
        let matches = |face: &PrintedCharacteristics, kind| {
            CardPredicate::supertype(kind).matches_printed_spell(
                None,
                face,
                ObjectKind::Card,
                None,
                0,
                &[],
            )
        };
        assert!(matches(&original, "Legendary"));
        assert!(!matches(&copy, "legendary"));
        assert!(matches(&copy, "SNOW"));
        CopyException::Legendary.apply(&mut copy);
        assert!(matches(&copy, "legendary"));
        assert_eq!(
            serde_json::to_string(&original.supertypes).unwrap(),
            r#"["Snow","legendary"]"#
        );
        assert_eq!(
            serde_json::to_string(&copy.supertypes).unwrap(),
            r#"["Snow","Legendary"]"#
        );
    }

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
