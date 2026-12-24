//! Every word the player reads, in Ukrainian and in English. The game says what to show as a
//! [`Msg`]; the words are looked up in `assets/i18n` when it is drawn.

use std::collections::HashMap;

use bevy::prelude::*;

use super::input::Hints;
pub use super::loc_keys::LocKey;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub enum Lang {
    #[default]
    Uk,
    En,
}

impl Lang {
    pub const ALL: [Self; 2] = [Self::Uk, Self::En];
}

/// What goes into a `{0}` of a text.
#[derive(Debug, Clone, PartialEq)]
pub enum Arg {
    /// Already as it reads in any language: a number.
    Text(String),
    Msg(Box<Msg>),
    /// A thing by its node name, item label or wire name.
    Name(String),
    /// Several, with commas between.
    List(Vec<Arg>),
}

impl Arg {
    pub fn name(id: impl Into<String>) -> Self {
        Self::Name(id.into())
    }
}

/// One text and what fills it.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Msg {
    pub key: LocKey,
    pub args: Vec<Arg>,
}

impl Msg {
    /// Fills the next `{n}`.
    pub fn with(mut self, arg: impl Into<Arg>) -> Self {
        self.args.push(arg.into());
        self
    }
}

impl LocKey {
    pub fn with(self, arg: impl Into<Arg>) -> Msg {
        Msg::from(self).with(arg)
    }
}

impl From<LocKey> for Msg {
    fn from(key: LocKey) -> Self {
        Msg { key, args: Vec::new() }
    }
}

impl From<Msg> for Arg {
    fn from(msg: Msg) -> Self {
        Arg::Msg(Box::new(msg))
    }
}

impl From<LocKey> for Arg {
    fn from(key: LocKey) -> Self {
        Msg::from(key).into()
    }
}

impl From<String> for Arg {
    fn from(text: String) -> Self {
        Arg::Text(text)
    }
}

impl From<&str> for Arg {
    fn from(text: &str) -> Self {
        Arg::Text(text.to_owned())
    }
}

macro_rules! numbers {
    ($($number:ty),*) => {$(
        impl From<$number> for Arg {
            fn from(n: $number) -> Self {
                Arg::Text(n.to_string())
            }
        }
    )*};
}
numbers!(u8, u16, u32, u64, usize, i8, i16, i32, i64);

/// The texts of one language: by key, and the names of things by their ids.
#[derive(serde::Deserialize)]
pub struct Table {
    pub texts: HashMap<String, String>,
    pub names: HashMap<String, String>,
}

impl Table {
    pub fn of(lang: Lang) -> Self {
        let source = match lang {
            Lang::Uk => include_str!("../../assets/i18n/uk.ron"),
            Lang::En => include_str!("../../assets/i18n/en.ron"),
        };
        ron::from_str(source).unwrap_or_else(|error| panic!("assets/i18n, {lang:?}: {error}"))
    }
}

/// Both tables and the language on screen.
#[derive(Resource)]
pub struct Loc {
    pub lang: Lang,
    /// What `{@..}` is filled from: the buttons now bound.
    pub hints: Hints,
    uk: Table,
    en: Table,
}

impl Default for Loc {
    fn default() -> Self {
        Self { lang: Lang::default(), hints: Hints::default(), uk: Table::of(Lang::Uk), en: Table::of(Lang::En) }
    }
}

impl Loc {
    pub fn new(lang: Lang) -> Self {
        Self { lang, ..default() }
    }

    fn table(&self) -> &Table {
        match self.lang {
            Lang::Uk => &self.uk,
            Lang::En => &self.en,
        }
    }

    pub fn text(&self, key: LocKey) -> &str {
        self.table().texts.get(key.id()).map_or(key.id(), String::as_str)
    }

    pub fn format(&self, msg: &Msg) -> String {
        let mut out = self.text(msg.key).to_owned();
        for (i, arg) in msg.args.iter().enumerate() {
            out = out.replace(&format!("{{{i}}}"), &self.arg(arg));
        }
        // `{@use}` is the button that uses, whatever it is now. A button's name holds no token.
        let mut from = 0;
        while let Some(open) = out[from..].find("{@").map(|at| from + at) {
            let Some(close) = out[open..].find('}').map(|at| open + at) else { break };
            match self.hints.say(&out[open + 2..close]) {
                Some(said) => {
                    let said = self.format(&said);
                    out.replace_range(open..=close, &said);
                    from = open + said.len();
                }
                None => from = close,
            }
        }
        out
    }

    fn arg(&self, arg: &Arg) -> String {
        match arg {
            Arg::Text(text) => text.clone(),
            Arg::Msg(msg) => self.format(msg),
            Arg::Name(id) => self.name(id),
            Arg::List(items) => items.iter().map(|item| self.arg(item)).collect::<Vec<_>>().join(", "),
        }
    }

    /// The name of a part, tool, wire or terminal. An item label such as "Wrench 10mm" is the node
    /// name without its prefix.
    pub fn name(&self, id: &str) -> String {
        let names = &self.table().names;
        if let Some(name) = names.get(id) {
            return name.clone();
        }
        let node = id.replace(' ', "_");
        ["Tool_", "Item_", "Part_"]
            .iter()
            .find_map(|prefix| names.get(&format!("{prefix}{node}")))
            .map_or_else(|| id.to_owned(), Clone::clone)
    }
}
