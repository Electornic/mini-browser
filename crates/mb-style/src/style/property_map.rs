//! The properties of a node by name, quick to say that one isn't there:
//! layout asks every box for dozens of properties, and most have few of them.
//! Quick to clone too: layout's boxes hold copies of their nodes.

use std::{
    collections::{BTreeMap, btree_map},
    ops::Deref,
    sync::Arc,
};

use crate::css::Value;

/// A sorted map of property names to values. Reads are the map's own; what
/// adds a name goes through here, for [`contains_key`](Self::contains_key)
/// and [`get`](Self::get) to know it.
#[derive(Debug, Clone, Default)]
pub struct PropertyMap {
    /// Shared by the copies until one is written to.
    values: Arc<BTreeMap<String, Value>>,
    /// A bit for each name that was ever in `values` (several share one): a
    /// name whose bit isn't set is not there.
    names: [u64; 4],
}

/// The word and the bit of `name` in [`PropertyMap::names`]. For a literal it
/// is known when the caller is compiled. (Without optimization it would only
/// make the caller's frame larger, and layout goes as deep as a page does.)
#[cfg_attr(not(debug_assertions), inline(always))]
fn place(name: &str) -> (usize, u64) {
    let bytes = name.as_bytes();
    let length = bytes.len();
    if length == 0 {
        return (0, 1);
    }
    let at = |index: usize| bytes[index] as u32;
    let mixed = at(0)
        .wrapping_mul(31)
        .wrapping_add(at(length / 2))
        .wrapping_mul(37)
        .wrapping_add(at(length - 1))
        .wrapping_mul(41)
        .wrapping_add(at(length * 3 / 4))
        .wrapping_mul(43)
        .wrapping_add(length as u32)
        .wrapping_mul(0x9E37_79B1)
        >> 24;
    ((mixed >> 6) as usize, 1 << (mixed & 63))
}

impl PropertyMap {
    pub fn new() -> Self {
        Self::default()
    }

    #[cfg_attr(not(debug_assertions), inline(always))]
    fn may_have(&self, name: &str) -> bool {
        let (word, bit) = place(name);
        self.names[word] & bit != 0
    }

    #[cfg_attr(not(debug_assertions), inline(always))]
    pub fn get(&self, name: &str) -> Option<&Value> {
        if !self.may_have(name) {
            return None;
        }
        self.find(name)
    }

    #[inline(never)]
    fn find(&self, name: &str) -> Option<&Value> {
        self.values.get(name)
    }

    #[cfg_attr(not(debug_assertions), inline(always))]
    pub fn contains_key(&self, name: &str) -> bool {
        self.get(name).is_some()
    }

    pub fn get_mut(&mut self, name: &str) -> Option<&mut Value> {
        self.own().get_mut(name)
    }

    pub fn insert(&mut self, name: String, value: Value) -> Option<Value> {
        self.note(&name);
        self.own().insert(name, value)
    }

    pub fn entry(&mut self, name: String) -> btree_map::Entry<'_, String, Value> {
        self.note(&name);
        self.own().entry(name)
    }

    pub fn remove(&mut self, name: &str) -> Option<Value> {
        if !self.contains_key(name) {
            return None;
        }
        self.own().remove(name)
    }

    pub fn retain(&mut self, keep: impl FnMut(&String, &mut Value) -> bool) {
        self.own().retain(keep);
    }

    pub fn values_mut(&mut self) -> btree_map::ValuesMut<'_, String, Value> {
        self.own().values_mut()
    }

    pub fn iter_mut(&mut self) -> btree_map::IterMut<'_, String, Value> {
        self.own().iter_mut()
    }

    fn own(&mut self) -> &mut BTreeMap<String, Value> {
        Arc::make_mut(&mut self.values)
    }

    fn note(&mut self, name: &str) {
        let (word, bit) = place(name);
        self.names[word] |= bit;
    }
}

impl Deref for PropertyMap {
    type Target = BTreeMap<String, Value>;

    fn deref(&self) -> &Self::Target {
        &self.values
    }
}

/// (What was in it once and isn't any more makes no difference.)
impl PartialEq for PropertyMap {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.values, &other.values) || self.values == other.values
    }
}

impl Extend<(String, Value)> for PropertyMap {
    fn extend<I: IntoIterator<Item = (String, Value)>>(&mut self, from: I) {
        for (name, value) in from {
            self.insert(name, value);
        }
    }
}

impl FromIterator<(String, Value)> for PropertyMap {
    fn from_iter<I: IntoIterator<Item = (String, Value)>>(from: I) -> Self {
        let values = BTreeMap::from_iter(from);
        let mut map = Self::new();
        for name in values.keys() {
            map.note(name);
        }
        map.values = Arc::new(values);
        map
    }
}

impl IntoIterator for PropertyMap {
    type Item = (String, Value);
    type IntoIter = btree_map::IntoIter<String, Value>;

    fn into_iter(self) -> Self::IntoIter {
        Arc::unwrap_or_clone(self.values).into_iter()
    }
}

impl<'a> IntoIterator for &'a PropertyMap {
    type Item = (&'a String, &'a Value);
    type IntoIter = btree_map::Iter<'a, String, Value>;

    fn into_iter(self) -> Self::IntoIter {
        self.values.iter()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_has_what_was_put_in_it() {
        let value = |n: u32| Value::Number(n as f32);
        let names: Vec<String> = (0..600)
            .map(|n| ["", "margin", "--x", "Ü", "border-"][n % 5].to_string() + &n.to_string())
            .chain([String::new(), "x".into(), "ab".into()])
            .collect();
        let mut map = PropertyMap::new();
        for (n, name) in names.iter().enumerate() {
            assert_eq!(map.get(name), None);
            match n % 3 {
                0 => drop(map.insert(name.clone(), value(n as u32))),
                1 => drop(map.entry(name.clone()).or_insert(value(n as u32))),
                _ => map.extend([(name.clone(), value(n as u32))]),
            }
            assert_eq!(map.get(name), Some(&value(n as u32)));
        }
        let again: PropertyMap = map.clone().into_iter().collect();
        assert_eq!(map, again);
        for name in &names {
            assert!(again.contains_key(name) && map.remove(name).is_some());
            assert!(!map.contains_key(name));
        }
        assert_eq!(map, PropertyMap::new());
        // A copy is a map of its own.
        let mut copy = again.clone();
        copy.insert("x".into(), value(7));
        assert_eq!(again.get("x"), Some(&value(601)));
        assert_ne!(copy, again);
    }
}
