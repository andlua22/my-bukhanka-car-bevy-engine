//! The yard and the road seen from above, north (−Z) up, with what is where on them.

use std::f32::consts::PI;

use bevy::asset::RenderAssetUsages;
use bevy::picking::Pickable;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use super::{card, column};
use crate::bukhanka::engine_sim::EngineSimState;
use crate::bukhanka::environment::MudPatchZones;
use crate::bukhanka::i18n::{LocKey, Msg};
use crate::bukhanka::orders::{OrdersState, order_status_line};
use crate::bukhanka::player::FirstPersonPlayer;
use crate::bukhanka::state::InWorld;
use crate::bukhanka::surface::road_center_x;
use crate::bukhanka::tire_physics::VehicleTiresState;
use crate::bukhanka::ui::overlay::{FillPage, Page, Tab};
use crate::bukhanka::ui::theme::{ALERT, AMBER, BORDER, Fonts, GAP, MUTED, SAGE, TEXT, bold, text};

/// The ground the map covers, metres: from its north-west corner this far east and south.
const NORTH_WEST: Vec2 = Vec2::new(-45.0, -12.0);
const COVERS_M: Vec2 = Vec2::new(90.0, 88.0);
/// The same both ways, so that nothing is stretched.
pub const PX_PER_M: f32 = 6.8;
/// A hazard is on the map once the van or the player has been this near it.
const SEEN_WITHIN_M: f32 = 10.0;

const YARD: Color = Color::srgb(0.086, 0.114, 0.075);
const HILL: Color = Color::srgb(0.56, 0.52, 0.36);
const ROAD: Color = Color::srgb(0.42, 0.33, 0.22);
const MUD: Color = Color::srgb(0.22, 0.14, 0.08);
const MUD_EDGE: Color = Color::srgb(0.58, 0.42, 0.24);
const APRON: Color = Color::srgb(0.25, 0.26, 0.25);
const GARAGE: Color = Color::srgb(0.36, 0.38, 0.37);

/// Where the ground point (x, z) is on the map, from its top left: +X is right and −Z up.
pub fn map_px(x: f32, z: f32) -> Vec2 {
    (Vec2::new(x, z) - NORTH_WEST) * PX_PER_M
}

/// The turn, clockwise from up, of a mark that points along `along` on the ground (x, z).
pub fn map_turn(along: Vec2) -> Rot2 {
    Rot2::radians(along.x.atan2(-along.y))
}

/// Which of `VehicleTiresState::hazard_positions` have been seen.
#[derive(Resource, Default, Debug, Clone, PartialEq)]
pub struct SeenHazards(pub Vec<bool>);

impl SeenHazards {
    /// Marks those within reach of any of the eyes.
    pub fn look(&mut self, hazards: &[Vec2], eyes: &[Vec2]) {
        self.0.resize(hazards.len(), false);
        for (seen, at) in self.0.iter_mut().zip(hazards) {
            *seen |= eyes.iter().any(|eye| eye.distance(*at) <= SEEN_WITHIN_M);
        }
    }
}

/// The player's mark, pointing up.
#[derive(Resource)]
struct Arrow(Handle<Image>);

impl FromWorld for Arrow {
    fn from_world(world: &mut World) -> Self {
        Self(world.resource_mut::<Assets<Image>>().add(arrow_image()))
    }
}

/// A navigation arrow, white so that the node showing it picks the colour.
fn arrow_image() -> Image {
    const SIZE: usize = 32;
    const SAMPLES: usize = 4;
    // Tip, right barb, notch, left barb, y down.
    let corners = [Vec2::new(0.0, -0.96), Vec2::new(0.74, 0.90), Vec2::new(0.0, 0.46), Vec2::new(-0.74, 0.90)];
    let inside = |p: Vec2| {
        let mut odd = false;
        for i in 0..corners.len() {
            let (a, b) = (corners[i], corners[(i + 1) % corners.len()]);
            if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (b.x - a.x) * (p.y - a.y) / (b.y - a.y) {
                odd = !odd;
            }
        }
        odd
    };
    let mut data = Vec::with_capacity(SIZE * SIZE * 4);
    for y in 0..SIZE {
        for x in 0..SIZE {
            let hits = (0..SAMPLES * SAMPLES)
                .filter(|i| {
                    let at = Vec2::new((i % SAMPLES) as f32, (i / SAMPLES) as f32);
                    let at = Vec2::new(x as f32, y as f32) + (at + 0.5) / SAMPLES as f32;
                    inside(at / SIZE as f32 * 2.0 - 1.0)
                })
                .count();
            data.extend_from_slice(&[255, 255, 255, (hits * 255 / (SAMPLES * SAMPLES)) as u8]);
        }
    }
    Image::new(
        Extent3d { width: SIZE as u32, height: SIZE as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        data,
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

pub struct MapPlugin;

impl Plugin for MapPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<SeenHazards>()
            .init_resource::<Arrow>()
            .add_systems(Update, (remember_hazards.in_set(InWorld), fill.in_set(FillPage)));
    }
}

fn remember_hazards(
    tires: Res<VehicleTiresState>,
    sim: Res<EngineSimState>,
    player: Query<&GlobalTransform, With<FirstPersonPlayer>>,
    mut seen: ResMut<SeenHazards>,
) {
    let mut eyes = vec![sim.veh_pos.xz()];
    eyes.extend(player.iter().map(|at| at.translation().xz()));
    let mut now = seen.clone();
    now.look(&tires.hazard_positions, &eyes);
    seen.set_if_neq(now);
}

/// A box of the map, by its middle and size in pixels.
fn mark(middle: Vec2, size: Vec2) -> Node {
    Node {
        position_type: PositionType::Absolute,
        left: px(middle.x - size.x / 2.0),
        top: px(middle.y - size.y / 2.0),
        width: px(size.x),
        height: px(size.y),
        ..default()
    }
}

/// The box over the ground between two corners, (x, z) in metres.
fn ground(from: Vec2, to: Vec2) -> Node {
    let (a, b) = (map_px(from.x, from.y), map_px(to.x, to.y));
    mark((a + b) / 2.0, b - a)
}

fn fill(
    mut commands: Commands,
    pages: Query<(Entity, &Page), Added<Page>>,
    fonts: Res<Fonts>,
    mud: Res<MudPatchZones>,
    tires: Res<VehicleTiresState>,
    seen: Res<SeenHazards>,
    sim: Res<EngineSimState>,
    orders: Res<OrdersState>,
    arrow: Res<Arrow>,
    player: Query<(&FirstPersonPlayer, &GlobalTransform)>,
) {
    let Some((page, _)) = pages.iter().find(|(_, page)| page.0 == Tab::Map) else { return };
    let size = COVERS_M * PX_PER_M;
    commands.entity(page).with_children(|page| {
        let frame = Node {
            width: px(size.x + 2.0),
            height: px(size.y + 2.0),
            flex_shrink: 0.0,
            border: UiRect::all(px(1)),
            ..default()
        };
        page.spawn((frame, BackgroundColor(YARD), BorderColor::all(BORDER), Pickable::IGNORE)).with_children(|frame| {
            let canvas = Node { width: percent(100), height: percent(100), overflow: Overflow::clip(), ..default() };
            frame.spawn((Name::new("Map"), canvas, Pickable::IGNORE)).with_children(|map| {
                land(map, &mud);
                buildings(map, &fonts);
                for (at, _) in tires.hazard_positions.iter().zip(&seen.0).filter(|(_, seen)| **seen) {
                    map.spawn((
                        mark(map_px(at.x, at.y), Vec2::splat(8.0)),
                        UiTransform::from_rotation(Rot2::radians(PI / 4.0)),
                        BackgroundColor(ALERT),
                        Pickable::IGNORE,
                    ));
                }
                if let Some(order) = &orders.active {
                    let middle = map_px(order.drop_xz.x, order.drop_xz.y);
                    let mut ring = mark(middle, Vec2::splat(order.radius * 2.0 * PX_PER_M));
                    ring.border = UiRect::all(px(2));
                    ring.border_radius = BorderRadius::MAX;
                    map.spawn((ring, BorderColor::all(AMBER), BackgroundColor(AMBER.with_alpha(0.14)), Pickable::IGNORE));
                    let mut dot = mark(middle, Vec2::splat(6.0));
                    dot.border_radius = BorderRadius::MAX;
                    map.spawn((dot, BackgroundColor(AMBER), Pickable::IGNORE));
                }
                van(map, &sim);
                // At the wheel the van is where one is.
                if !sim.driving_mode
                    && let Ok((player, body)) = player.single()
                {
                    let at = body.translation();
                    let along = Vec2::new(-player.yaw.sin(), -player.yaw.cos());
                    map.spawn((
                        mark(map_px(at.x, at.z), Vec2::splat(18.0)),
                        UiTransform::from_rotation(map_turn(along)),
                        ImageNode::new(arrow.0.clone()).with_color(TEXT),
                        Pickable::IGNORE,
                    ));
                }
                let north = mark(Vec2::new(size.x / 2.0, 12.0), Vec2::new(60.0, 18.0));
                map.spawn((
                    Node { justify_content: JustifyContent::Center, ..north },
                    Pickable::IGNORE,
                    children![bold(&fonts, LocKey::HudNorth, 13.0, AMBER)],
                ));
                let rule = 10.0 * PX_PER_M;
                let scale = mark(Vec2::new(12.0 + rule / 2.0, size.y - 14.0), Vec2::new(rule, 3.0));
                map.spawn((scale, BackgroundColor(TEXT), Pickable::IGNORE));
                map.spawn((
                    mark(Vec2::new(12.0 + rule / 2.0, size.y - 28.0), Vec2::new(rule, 18.0)),
                    Pickable::IGNORE,
                    children![text(&fonts, LocKey::MapScale, 11.0, TEXT)],
                ));
            });
        });
        beside(page, &fonts, &orders, sim.veh_pos);
    });
}

/// The hill, the road over it and the mud.
fn land(map: &mut ChildSpawnerCommands, mud: &MudPatchZones) {
    // As `environment::terrain_height_at` raises it: along the road from z 24 to 66.
    for z in 24..66 {
        let z = z as f32 + 0.5;
        let arch = ((z - 24.0) / 42.0 * PI).sin();
        let x = road_center_x(z);
        map.spawn((
            ground(Vec2::new(x - 9.0, z - 0.5), Vec2::new(x + 9.0, z + 0.5)),
            BackgroundColor(HILL.with_alpha(0.55 * arch * arch)),
            Pickable::IGNORE,
        ));
    }
    let wide = 4.8 * PX_PER_M;
    let mut z = 12.2;
    while z < NORTH_WEST.y + COVERS_M.y {
        let (a, b) = (map_px(road_center_x(z), z), map_px(road_center_x(z + 2.0), z + 2.0));
        let along = b - a;
        let mut piece = mark((a + b) / 2.0, Vec2::new(along.length() + 3.0, wide));
        piece.border_radius = BorderRadius::all(px(3));
        map.spawn((
            piece,
            UiTransform::from_rotation(Rot2::radians(along.to_angle())),
            BackgroundColor(ROAD),
            Pickable::IGNORE,
        ));
        z += 2.0;
    }
    for &(centre, radius) in &mud.zones {
        let mut pool = mark(map_px(centre.x, centre.y), Vec2::splat(radius * 2.0 * PX_PER_M));
        pool.border = UiRect::all(px(1));
        pool.border_radius = BorderRadius::MAX;
        map.spawn((pool, BackgroundColor(MUD.with_alpha(0.85)), BorderColor::all(MUD_EDGE), Pickable::IGNORE));
    }
}

/// The apron and the garage on it.
fn buildings(map: &mut ChildSpawnerCommands, fonts: &Fonts) {
    map.spawn((ground(Vec2::new(-6.4, -6.6), Vec2::new(6.4, 12.2)), BackgroundColor(APRON), Pickable::IGNORE));
    let mut walls = ground(Vec2::new(-5.0, -5.2), Vec2::new(5.0, 4.85));
    walls.border = UiRect::all(px(1));
    walls.justify_content = JustifyContent::Center;
    walls.padding = UiRect::top(px(2));
    map.spawn((
        walls,
        BackgroundColor(GARAGE),
        BorderColor::all(MUTED),
        Pickable::IGNORE,
        children![(bold(fonts, LocKey::MapGarage, 10.0, TEXT), Node { align_self: AlignSelf::Start, ..default() })],
    ));
}

/// The van to scale, its nose marked.
fn van(map: &mut ChildSpawnerCommands, sim: &EngineSimState) {
    let size = Vec2::new(1.94, 4.3) * PX_PER_M;
    let mut body = mark(map_px(sim.veh_pos.x, sim.veh_pos.z), size);
    body.border = UiRect::all(px(1));
    body.border_radius = BorderRadius::all(px(3));
    body.flex_direction = FlexDirection::Column;
    // Drawn nose up, then turned the way the van faces: +Z at no yaw.
    let along = Vec2::new(sim.veh_yaw.sin(), sim.veh_yaw.cos());
    map.spawn((
        body,
        UiTransform::from_rotation(map_turn(along)),
        BackgroundColor(SAGE),
        BorderColor::all(Color::BLACK),
        Pickable::IGNORE,
        children![(
            Node { width: percent(100), height: px(6), flex_shrink: 0.0, ..default() },
            BackgroundColor(AMBER),
            Pickable::IGNORE,
        )],
    ));
}

/// What the marks are, and the job in hand.
fn beside(page: &mut ChildSpawnerCommands, fonts: &Fonts, orders: &OrdersState, van_at: Vec3) {
    page.spawn(column(px(300))).with_children(|col| {
        card(col, fonts, LocKey::TabMap, Node::default()).with_children(|card| {
            for (colour, round, name) in [
                (TEXT, false, LocKey::MapYou),
                (SAGE, false, LocKey::MapVan),
                (GARAGE, false, LocKey::MapGarage),
                (ROAD, false, LocKey::MapRoad),
                (MUD_EDGE, true, LocKey::MapMud),
                (HILL, false, LocKey::MapHill),
                (ALERT, false, LocKey::MapHazard),
                (AMBER, true, LocKey::MapOrder),
            ] {
                let swatch = Node {
                    width: px(12),
                    height: px(12),
                    border_radius: if round { BorderRadius::MAX } else { BorderRadius::ZERO },
                    ..default()
                };
                card.spawn((
                    Node { align_items: AlignItems::Center, column_gap: px(GAP), ..default() },
                    Pickable::IGNORE,
                    children![(swatch, BackgroundColor(colour), Pickable::IGNORE), text(fonts, name, 12.0, TEXT)],
                ));
            }
            card.spawn(text(fonts, LocKey::MapHazardNote, 11.0, MUTED));
        });
        let job: Msg = order_status_line(orders, van_at);
        col.spawn(text(fonts, job, 13.0, TEXT));
        col.spawn(text(fonts, LocKey::Plain.with(format!("{} ₴", orders.money_uah)), 13.0, AMBER));
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn plus_x_is_right_and_minus_z_is_up() {
        let origin = map_px(0.0, 0.0);
        let (east, north) = (map_px(10.0, 0.0), map_px(0.0, -10.0));
        assert!(east.x > origin.x && east.y == origin.y);
        assert!(north.y < origin.y && north.x == origin.x);
        // The same scale both ways.
        assert!(((east.x - origin.x) - (origin.y - north.y)).abs() < 1e-3);
        // The garage is on the map.
        assert!(origin.cmpge(Vec2::ZERO).all() && origin.cmple(COVERS_M * PX_PER_M).all());
    }

    #[test]
    fn a_mark_turns_clockwise_from_north() {
        for (along, degrees) in [((0.0, -1.0), 0.0), ((1.0, 0.0), 90.0), ((0.0, 1.0), 180.0), ((-1.0, 0.0), -90.0)] {
            let turn = map_turn(along.into()).as_degrees();
            assert!((turn - degrees).rem_euclid(360.0) < 1e-3 || (turn - degrees).rem_euclid(360.0) > 359.999, "{along:?}: {turn}");
        }
    }

    #[test]
    fn a_hazard_is_remembered_once_it_has_been_near() {
        let hazards = [Vec2::new(0.0, 20.0), Vec2::new(0.0, 60.0)];
        let mut seen = SeenHazards::default();
        seen.look(&hazards, &[Vec2::new(0.0, 0.0)]);
        assert_eq!(seen.0, [false, false]);
        seen.look(&hazards, &[Vec2::new(0.0, 0.0), Vec2::new(0.0, 29.0)]);
        assert_eq!(seen.0, [true, false]);
        seen.look(&hazards, &[Vec2::new(0.0, 60.0)]);
        assert_eq!(seen.0, [true, true]);
    }
}
