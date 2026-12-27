//! The map behind `Map`: a balanced tree whose copies share their nodes.
//! Values never alias in Wasurena, so `book.entries.insert(k, v)` leaves `book` as it was. Sharing makes that cost a few nodes instead of the whole map. Nodes that nobody shares are changed in place.
use std::{cmp::Ordering::*, rc::Rc};
type Link<K, V> = Option<Rc<Node<K, V>>>;
#[derive(Clone, Debug)]
struct Node<K, V> { k: K, v: V, h: u8, l: Link<K, V>, r: Link<K, V> }
#[derive(Clone, Debug)]
pub struct PMap<K, V> { root: Link<K, V>, len: usize }
impl<K, V> Default for PMap<K, V> { fn default() -> Self { PMap { root: None, len: 0 } } }
fn h<K, V>(l: &Link<K, V>) -> u8 { l.as_ref().map_or(0, |n| n.h) }
fn fix<K, V>(n: &mut Node<K, V>) { n.h = 1 + h(&n.l).max(h(&n.r)) }
fn right<K: Clone, V: Clone>(t: &mut Rc<Node<K, V>>) { let n = Rc::make_mut(t); let mut l = n.l.take().unwrap(); n.l = Rc::make_mut(&mut l).r.take(); fix(n); std::mem::swap(t, &mut l); let n = Rc::make_mut(t); n.r = Some(l); fix(n) }
fn left<K: Clone, V: Clone>(t: &mut Rc<Node<K, V>>) { let n = Rc::make_mut(t); let mut r = n.r.take().unwrap(); n.r = Rc::make_mut(&mut r).l.take(); fix(n); std::mem::swap(t, &mut r); let n = Rc::make_mut(t); n.l = Some(r); fix(n) }
fn balance<K: Clone, V: Clone>(t: &mut Rc<Node<K, V>>) {
    let n = Rc::make_mut(t); let (a, b) = (h(&n.l), h(&n.r));
    if a > b + 1 { let l = n.l.as_mut().unwrap(); if h(&l.l) < h(&l.r) { left(l) } right(t) } else if b > a + 1 { let r = n.r.as_mut().unwrap(); if h(&r.r) < h(&r.l) { right(r) } left(t) } else { fix(n) }
}
fn put<K: Ord + Clone, V: Clone>(t: &mut Link<K, V>, k: K, v: V) -> Option<V> {
    let Some(rc) = t else { *t = Some(Rc::new(Node { k, v, h: 1, l: None, r: None })); return None }; let n = Rc::make_mut(rc);
    let old = match k.cmp(&n.k) { Equal => return Some(std::mem::replace(&mut n.v, v)), Less => put(&mut n.l, k, v), Greater => put(&mut n.r, k, v) }; if old.is_none() { balance(rc) } old
}
/// Takes out the smallest entry of a tree that has one.
fn pop_first<K: Clone, V: Clone>(t: &mut Link<K, V>) -> (K, V) { let rc = t.as_mut().unwrap(); if rc.l.is_none() { let n = t.take().unwrap(); let r = n.r.clone(); let kv = (n.k.clone(), n.v.clone()); *t = r; return kv } let kv = pop_first(&mut Rc::make_mut(rc).l); balance(rc); kv }
/// `k` must be present.
fn cut<K: Ord + Clone, V: Clone>(t: &mut Link<K, V>, k: &K) -> V {
    let rc = t.as_mut().unwrap(); let n = Rc::make_mut(rc);
    let old = match k.cmp(&n.k) { Less => cut(&mut n.l, k), Greater => cut(&mut n.r, k), Equal => { let v = n.v.clone(); if n.r.is_none() { *t = n.l.take(); return v } let (k, w) = pop_first(&mut n.r); n.k = k; n.v = w; v } }; balance(rc); old
}
impl<K: Ord + Clone, V: Clone> PMap<K, V> {
    pub fn new() -> Self { Self::default() } pub fn len(&self) -> usize { self.len } pub fn is_empty(&self) -> bool { self.len == 0 }
    pub fn get(&self, k: &K) -> Option<&V> { let mut t = &self.root; while let Some(n) = t { t = match k.cmp(&n.k) { Equal => return Some(&n.v), Less => &n.l, Greater => &n.r } } None }
    pub fn contains_key(&self, k: &K) -> bool { self.get(k).is_some() }
    pub fn insert(&mut self, k: K, v: V) -> Option<V> { let o = put(&mut self.root, k, v); self.len += o.is_none() as usize; o }
    pub fn remove(&mut self, k: &K) -> Option<V> { if !self.contains_key(k) { return None } self.len -= 1; Some(cut(&mut self.root, k)) }
    pub fn keys(&self) -> impl Iterator<Item = &K> { self.iter().map(|e| e.0) } pub fn values(&self) -> impl Iterator<Item = &V> { self.iter().map(|e| e.1) }
}
impl<K, V> PMap<K, V> { pub fn iter(&self) -> Iter<'_, K, V> { let mut i = Iter { up: vec![], left: self.len }; i.down(&self.root); i } }
pub struct Iter<'a, K, V> { up: Vec<&'a Node<K, V>>, left: usize }
impl<'a, K, V> Iter<'a, K, V> { fn down(&mut self, mut t: &'a Link<K, V>) { while let Some(n) = t { self.up.push(n); t = &n.l } } }
impl<'a, K, V> Iterator for Iter<'a, K, V> { type Item = (&'a K, &'a V); fn next(&mut self) -> Option<Self::Item> { let n = self.up.pop()?; self.left -= 1; self.down(&n.r); Some((&n.k, &n.v)) } fn size_hint(&self) -> (usize, Option<usize>) { (self.left, Some(self.left)) } }
impl<K: Ord + Clone, V: Clone> FromIterator<(K, V)> for PMap<K, V> { fn from_iter<I: IntoIterator<Item = (K, V)>>(i: I) -> Self { let mut m = Self::default(); for (k, v) in i { m.insert(k, v); } m } }
impl<K: Ord, V: Ord> Ord for PMap<K, V> { fn cmp(&self, o: &Self) -> std::cmp::Ordering { self.iter().cmp(o.iter()) } }
impl<K: Ord, V: Ord> PartialOrd for PMap<K, V> { fn partial_cmp(&self, o: &Self) -> Option<std::cmp::Ordering> { Some(self.cmp(o)) } }
impl<K: Ord, V: Ord> PartialEq for PMap<K, V> { fn eq(&self, o: &Self) -> bool { self.len == o.len && self.cmp(o) == Equal } } impl<K: Ord, V: Ord> Eq for PMap<K, V> {}

#[cfg(test)]
mod tests {
    use super::*; use std::collections::BTreeMap;
    fn sound(t: &Link<u32, u32>) -> (u8, usize) { let Some(n) = t else { return (0, 0) }; let (a, x) = sound(&n.l); let (b, y) = sound(&n.r); assert!(a.abs_diff(b) <= 1 && n.h == 1 + a.max(b)); (n.h, x + y + 1) }
    #[test]
    fn behaves_like_btreemap_and_copies_stay_as_they_were() {
        let mut s = 7u64; let mut r = |n: u64| { s = crate::host::mix(s); (s % n) as u32 }; let mut a = PMap::new(); let mut b = BTreeMap::new(); let mut old = vec![];
        for i in 0..40_000 { let k = r(700); if r(5) < 3 { assert_eq!(a.insert(k, i), b.insert(k, i)) } else { assert_eq!(a.remove(&k), b.remove(&k)) } if i % 997 == 0 { old.push((a.clone(), b.clone())); assert_eq!(sound(&a.root).1, a.len()) } assert_eq!(a.get(&k), b.get(&k)); assert_eq!(a.len(), b.len()) }
        old.push((a, b)); for (a, b) in &old { sound(&a.root); assert!(a.iter().eq(b.iter())); assert_eq!(a.iter().count(), a.len()) } assert!(old[3].0 < old[4].0 || old[3].0 > old[4].0);
    }
}
