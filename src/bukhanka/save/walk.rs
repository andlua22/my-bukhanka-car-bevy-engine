//! One list of fields per DTO, used both to compare two saves and to mend a file's numbers. The
//! lists take their structs apart, so a field added to one and not to its list does not compile.

use std::collections::{BTreeMap, BTreeSet};
use std::f32::consts::{PI, TAU};
use std::fmt::Debug;

use super::super::atmos_weather::WeatherPreset;
use super::super::assets::WheelCorner;
use super::super::cab_controls::WiperMode;
use super::super::engine_sim::DriveMode;
use super::super::fluids::{FluidKind, FuelTankSelect};
use super::super::tire_physics::TireCompound;

/// Further than anything in this world goes, and more than any gauge reads.
const FAR: f32 = 1e6;
/// How close two numbers must be that are neither places nor angles.
const CLOSE: f32 = 1e-3;

/// Finite, and not so large that the physics would choke on it.
pub(super) fn sane(value: f32) -> bool {
    value.is_finite() && value.abs() <= FAR
}

pub(super) struct Walk {
    path: String,
    /// `Some`: comparing, with this much slack for places (m) and angles (rad). `None`: mending.
    tolerance: Option<f32>,
    /// The differences found, or what had to be mended.
    pub out: Vec<String>,
}

impl Walk {
    pub fn compare(tolerance: f32) -> Self {
        Self { path: String::new(), tolerance: Some(tolerance), out: Vec::new() }
    }

    pub fn mend() -> Self {
        Self { path: String::new(), tolerance: None, out: Vec::new() }
    }

    pub fn mending(&self) -> bool {
        self.tolerance.is_none()
    }

    pub fn at<R>(&mut self, name: &str, inside: impl FnOnce(&mut Self) -> R) -> R {
        let back = self.path.len();
        if back > 0 {
            self.path.push('.');
        }
        self.path.push_str(name);
        let result = inside(self);
        self.path.truncate(back);
        result
    }

    pub fn say(&mut self, what: impl AsRef<str>) {
        self.out.push(format!("{}: {}", self.path, what.as_ref()));
    }

    /// `other` is the second save's value when comparing, and what stands in when mending.
    fn number(&mut self, value: &mut f32, other: f32, slack: f32) {
        if self.mending() {
            if !sane(*value) {
                *value = if sane(other) { other } else { 0.0 };
                self.say("not a usable number");
            }
        } else if *value != other && (*value - other).abs().partial_cmp(&slack).is_none_or(|o| o.is_gt()) {
            self.say(format!("{value} != {other}"));
        }
    }

    /// A distance or a height, metres.
    pub fn length(&mut self, value: &mut f32, other: &f32) {
        self.number(value, *other, self.tolerance.unwrap_or(0.0));
    }

    /// Radians: a whole turn more is the same direction.
    pub fn angle(&mut self, value: &mut f32, other: &f32) {
        // The turn between them is bracketed: added and taken away again, `PI` leaves a trace.
        let near = if self.mending() { *other } else { *value + ((*other - *value + PI).rem_euclid(TAU) - PI) };
        self.number(value, near, self.tolerance.unwrap_or(0.0));
    }

    pub fn point(&mut self, value: &mut [f32; 3], other: &[f32; 3]) {
        // Half of one position and half of another is nowhere in particular: take the whole.
        if self.mending() && !value.iter().all(|&v| sane(v)) && other.iter().all(|&v| sane(v)) {
            *value = *other;
            self.say("not a usable position");
            return;
        }
        for (name, (value, other)) in ["x", "y", "z"].into_iter().zip(value.iter_mut().zip(other)) {
            self.at(name, |w| w.length(value, other));
        }
    }

    /// A quaternion, which says the same turn with every sign the other way.
    pub fn rotation(&mut self, value: &mut [f32; 4], other: &[f32; 4]) {
        let Some(tolerance) = self.tolerance else {
            for (name, (value, other)) in ["x", "y", "z", "w"].into_iter().zip(value.iter_mut().zip(other)) {
                self.at(name, |w| w.number(value, *other, 0.0));
            }
            return;
        };
        let apart = |sign: f32| value.iter().zip(other).map(|(a, b)| (a - sign * b).powi(2)).sum::<f32>().sqrt();
        // For small turns the angle between them is twice this.
        let angle = 2.0 * apart(1.0).min(apart(-1.0));
        if angle.partial_cmp(&tolerance).is_none_or(|o| o.is_gt()) {
            self.say(format!("{value:?} != {other:?}"));
        }
    }

    pub fn exact<T: PartialEq + Debug + ?Sized>(&mut self, value: &T, other: &T) {
        if !self.mending() && value != other {
            self.say(format!("{value:?} != {other:?}"));
        }
    }
}

pub(super) trait Fields {
    fn walk(&mut self, other: &Self, w: &mut Walk);
}

impl Fields for f32 {
    fn walk(&mut self, other: &Self, w: &mut Walk) {
        w.number(self, *other, CLOSE);
    }
}

macro_rules! exact {
    ($($t:ty),+) => {$(
        impl Fields for $t {
            fn walk(&mut self, other: &Self, w: &mut Walk) {
                w.exact(self, other);
            }
        }
    )+};
}

exact!(bool, u8, u32, i32, i8, String, (i8, i8), [bool; 4], Vec<bool>, BTreeSet<String>);
exact!(DriveMode, FluidKind, FuelTankSelect, TireCompound, WeatherPreset, WheelCorner, WiperMode);

impl<T: Fields + Clone + Debug> Fields for Option<T> {
    fn walk(&mut self, other: &Self, w: &mut Walk) {
        match (self, other) {
            (Some(value), Some(other)) => value.walk(other, w),
            (Some(value), None) if w.mending() => value.walk(&value.clone(), w),
            (None, _) if w.mending() => {}
            (None, None) => {}
            (value, other) => w.say(format!("{value:?} != {other:?}")),
        }
    }
}

impl<T: Fields + Clone + Debug> Fields for BTreeMap<String, T> {
    fn walk(&mut self, other: &Self, w: &mut Walk) {
        for (name, value) in self.iter_mut() {
            w.at(name, |w| match other.get(name) {
                Some(other) => value.walk(other, w),
                None if w.mending() => value.walk(&value.clone(), w),
                None => w.say(format!("only in the first: {value:?}")),
            });
        }
        if !w.mending() {
            for (name, value) in other.iter().filter(|(name, _)| !self.contains_key(*name)) {
                w.at(name, |w| w.say(format!("only in the second: {value:?}")));
            }
        }
    }
}

/// `fields!(Type { plain, place as point, ... })`: the kinds are `Walk`'s methods.
macro_rules! fields {
    ($t:ty { $($f:ident $(as $kind:ident)?),+ $(,)? }) => {
        impl Fields for $t {
            fn walk(&mut self, other: &Self, w: &mut Walk) {
                let Self { $($f),+ } = self;
                $( w.at(stringify!($f), |w| fields!(@ $f, &other.$f, w $(, $kind)?)); )+
            }
        }
    };
    (@ $value:ident, $other:expr, $w:ident) => { Fields::walk($value, $other, $w) };
    (@ $value:ident, $other:expr, $w:ident, $kind:ident) => { $w.$kind($value, $other) };
}

pub(super) use fields;
