//! Telling two saves apart. Loose bolts and puddles have no names of their own, only the numbers a
//! save gives them, so they are matched by what they are and where they lie before comparing.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};

use super::dto::{FastenerDto, HandsDto, Place, PuddleDto, SaveV1};
use super::walk::{Fields, Walk};

/// Every field in which the two differ, as `block.name.field: first != second`. Places and angles
/// may differ by `tolerance` (metres and radians); when the saves were made is not compared.
pub fn diff(a: &SaveV1, b: &SaveV1, tolerance: f32) -> Vec<String> {
    let (mut a, mut b) = (a.clone(), b.clone());

    let pairs = pair(&a.loose_fasteners, &b.loose_fasteners, |name_a, x, name_b, y| {
        (x.size == y.size).then(|| {
            let unlike = [
                x.count != y.count,
                x.place.as_ref().map(std::mem::discriminant) != y.place.as_ref().map(std::mem::discriminant),
                side(&a.hands, name_a) != side(&b.hands, name_b),
                matches!((&x.place, &y.place), (Some(p @ Place::Stowed { .. }), Some(q)) if p != q),
            ];
            let at = |bolts: &FastenerDto| bolts.place.as_ref().and_then(Place::pose).map(|at| at.translation());
            let apart = at(x).zip(at(y)).map_or(0.0, |(p, q)| p.distance(q));
            (unlike.iter().filter(|&&u| u).count(), apart)
        })
    });
    b.loose_fasteners = renamed(std::mem::take(&mut b.loose_fasteners), &pairs);
    if let Some(hands) = &mut b.hands {
        rename_hands(hands, &pairs);
    }

    let pairs = pair(&a.puddles, &b.puddles, |_, x: &PuddleDto, _, y| {
        let apart = x.pos.iter().zip(&y.pos).map(|(p, q)| (p - q).powi(2)).sum::<f32>().sqrt();
        (x.kind == y.kind).then_some((0, apart))
    });
    b.puddles = renamed(std::mem::take(&mut b.puddles), &pairs);

    let mut w = Walk::compare(tolerance);
    a.walk(&b, &mut w);
    w.out
}

fn side(hands: &Option<HandsDto>, id: &str) -> Option<usize> {
    let hands = hands.as_ref()?;
    [&hands.main, &hands.off, &hands.worn].iter().position(|hand| hand.as_deref() == Some(id))
}

/// Matches the two lists, nearest and most alike first: from each name of the second to the name
/// it gets, which is its partner's, or its own marked as the second's.
fn pair<T>(
    a: &BTreeMap<String, T>,
    b: &BTreeMap<String, T>,
    unlikeness: impl Fn(&str, &T, &str, &T) -> Option<(usize, f32)>,
) -> BTreeMap<String, String> {
    let mut candidates: Vec<(usize, f32, &String, &String)> = a
        .iter()
        .flat_map(|(name_a, x)| {
            let unlikeness = &unlikeness;
            b.iter().filter_map(move |(name_b, y)| {
                unlikeness(name_a, x, name_b, y).map(|(unlike, apart)| (unlike, apart, name_a, name_b))
            })
        })
        .collect();
    candidates.sort_by(|p, q| (p.0.cmp(&q.0)).then(p.1.total_cmp(&q.1)).then_with(|| (p.2, p.3).cmp(&(q.2, q.3))));
    let mut names: BTreeMap<String, String> = b.keys().map(|k| (k.clone(), format!("{k} (second)"))).collect();
    let (mut used_a, mut used_b) = (BTreeSet::new(), BTreeSet::new());
    for (_, _, name_a, name_b) in candidates {
        if !used_a.contains(name_a) && !used_b.contains(name_b) {
            used_a.insert(name_a);
            used_b.insert(name_b);
            names.insert(name_b.clone(), name_a.clone());
        }
    }
    names
}

fn renamed<T>(list: BTreeMap<String, T>, names: &BTreeMap<String, String>) -> BTreeMap<String, T> {
    list.into_iter().map(|(name, value)| (names.get(&name).cloned().unwrap_or(name), value)).collect()
}

fn rename_hands(hands: &mut HandsDto, names: &BTreeMap<String, String>) {
    for hand in [&mut hands.main, &mut hands.off, &mut hands.worn].into_iter().flatten() {
        if let Some(name) = names.get(hand) {
            hand.clone_from(name);
        }
    }
}

/// The order places come in when numbering: by kind, then container and slot, then position.
fn place_order(a: Option<&Place>, b: Option<&Place>) -> Ordering {
    let key = |place: Option<&Place>| match place {
        None => (0, String::new(), 0),
        Some(Place::Loose { .. }) => (1, String::new(), 0),
        Some(Place::Stood(_)) => (2, String::new(), 0),
        Some(Place::Cargo(_)) => (3, String::new(), 0),
        Some(Place::Stowed { container, slot, .. }) => (4, container.clone(), *slot),
        Some(other) => (5, format!("{other:?}"), 0),
    };
    let pos = |place: Option<&Place>| place.and_then(Place::pose).map_or([0.0; 3], |at| at.pos);
    key(a).cmp(&key(b)).then_with(|| pos_order(pos(a), pos(b)))
}

fn pos_order(a: [f32; 3], b: [f32; 3]) -> Ordering {
    a.iter().zip(&b).map(|(a, b)| a.total_cmp(b)).find(|o| o.is_ne()).unwrap_or(Ordering::Equal)
}

impl SaveV1 {
    /// Numbers the loose bolts and puddles by what and where they are, so that one world gives one
    /// file whatever order its entities came in. The hands follow the new numbers.
    pub fn renumber(&mut self) {
        let mut bolts: Vec<(String, FastenerDto)> = std::mem::take(&mut self.loose_fasteners).into_iter().collect();
        bolts.sort_by(|(name_a, a), (name_b, b)| {
            (a.size, a.count)
                .cmp(&(b.size, b.count))
                .then_with(|| place_order(a.place.as_ref(), b.place.as_ref()))
                .then_with(|| side(&self.hands, name_a).cmp(&side(&self.hands, name_b)))
        });
        let mut names = BTreeMap::new();
        for (number, (old, value)) in bolts.into_iter().enumerate() {
            let name = format!("bolt:{number:03}");
            names.insert(old, name.clone());
            self.loose_fasteners.insert(name, value);
        }
        if let Some(hands) = &mut self.hands {
            rename_hands(hands, &names);
        }

        let mut puddles: Vec<PuddleDto> = std::mem::take(&mut self.puddles).into_values().collect();
        puddles.sort_by(|a, b| {
            format!("{:?}", a.kind).cmp(&format!("{:?}", b.kind)).then_with(|| pos_order(a.pos, b.pos))
        });
        self.puddles = puddles.into_iter().enumerate().map(|(n, p)| (format!("puddle:{n:02}"), p)).collect();
    }
}
