//! What the player can change, as rows under a given parent: the main menu and the overlay show the
//! same ones.

use bevy::prelude::*;
use bevy::ui_widgets::Activate;

use super::theme::{Chosen, Fonts, GAP, MUTED, button, text};
use crate::bukhanka::i18n::{Lang, Loc, LocKey};

/// The button that turns every text to its language.
#[derive(Component, Debug, Clone, Copy, PartialEq)]
pub struct LanguageChoice(pub Lang);

pub struct SettingsPanelPlugin;

impl Plugin for SettingsPanelPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, mark_language);
    }
}

pub fn spawn(parent: &mut ChildSpawnerCommands, fonts: &Fonts, lang: Lang) {
    parent.spawn(text(fonts, LocKey::SettingsLanguage, 13.0, MUTED));
    parent.spawn((Node { column_gap: px(GAP), ..default() }, Pickable::IGNORE)).with_children(|row| {
        for choice in Lang::ALL {
            // Each language is offered under its own name.
            let name = match choice {
                Lang::Uk => LocKey::LanguageUkrainian,
                Lang::En => LocKey::LanguageEnglish,
            };
            row.spawn((button(fonts, name), LanguageChoice(choice), Chosen(choice == lang)))
                .observe(move |_: On<Activate>, mut loc: ResMut<Loc>| {
                    if loc.lang != choice {
                        loc.lang = choice;
                    }
                });
        }
    });
}

fn mark_language(loc: Res<Loc>, mut choices: Query<(&LanguageChoice, &mut Chosen)>) {
    if !loc.is_changed() {
        return;
    }
    for (choice, mut chosen) in &mut choices {
        chosen.set_if_neq(Chosen(choice.0 == loc.lang));
    }
}
