//! Delivery work: what actually gives the simulator a goal.
//!
//! Each order is a pickup point, a drop point down the winter road, a payload and a payout.
//! The player's earner is the van itself: the payout only counts if the vehicle (not the player
//! on foot) reaches the drop point, so you have to keep the Bukhanka running.

use bevy::prelude::*;

use super::engine_sim::EngineSimState;
use super::i18n::{LocKey, Msg};
use super::inventory::HandsState;
use super::state::InWorld;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OrderKind {
    Firewood,
    SpareParts,
    Milk,
}

impl OrderKind {
    /// What is carried.
    pub fn key(self) -> LocKey {
        match self {
            Self::Firewood => LocKey::OrderFirewood,
            Self::SpareParts => LocKey::OrderSpareParts,
            Self::Milk => LocKey::OrderMilk,
        }
    }

    pub fn destination_key(self) -> LocKey {
        match self {
            Self::Firewood => LocKey::OrderSawmill,
            Self::SpareParts => LocKey::OrderPartsShop,
            Self::Milk => LocKey::OrderFarm,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Order {
    pub kind: OrderKind,
    pub payload_kg: f32,
    pub drop_xz: Vec2,
    pub radius: f32,
    pub reward_uah: i32,
    pub time_left_s: f32,
    pub time_limit_s: f32,
}

impl Order {
    /// Distance left to the drop point, metres.
    pub fn distance_to(&self, pos: Vec3) -> f32 {
        Vec2::new(pos.x, pos.z).distance(self.drop_xz)
    }
}

/// Campaign progress: the wallet and the current job.
#[derive(Resource, Debug, Clone)]
pub struct OrdersState {
    pub money_uah: i32,
    pub completed: u32,
    pub failed: u32,
    pub active: Option<Order>,
    /// Cooldown before the next job shows up (so a finished run does not chain instantly).
    pub next_job_in: f32,
}

impl OrdersState {
    /// Pays `price` out of the wallet. Nothing is taken when there is not enough.
    pub fn spend(&mut self, price: i32) -> bool {
        let can = price >= 0 && self.money_uah >= price;
        if can {
            self.money_uah -= price;
        }
        can
    }
}

/// What the garage shelf sells, by the node of its display item, in hryvnias.
pub fn shop_price(node: &str) -> Option<i32> {
    Some(match node {
        "Item_Spare_SparkPlug" => 60,
        "Item_Spare_FuelFilter" => 80,
        "Item_Spare_Rotor" => 90,
        "Item_Spare_OilFilter" => 120,
        "Item_Spare_AirFilter" => 180,
        "Item_Spare_HeadGasket" => 250,
        "Item_Spare_VBelt" => 200,
        "Item_Spare_Piston" => 350,
        "Item_Spare_ConRod" => 400,
        "Item_Spare_Chains" => 600,
        "Item_Spare_Tire_Summer" | "Item_Spare_Tire_Winter" | "Item_Spare_Tire_Studded" => 900,
        _ => return None,
    })
}

impl Default for OrdersState {
    fn default() -> Self {
        Self {
            money_uah: 850,
            completed: 0,
            failed: 0,
            active: None,
            next_job_in: 2.0,
        }
    }
}

pub struct OrdersPlugin;

impl Plugin for OrdersPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<OrdersState>()
            .add_systems(Update, (issue_orders, track_active_order).chain().in_set(InWorld));
    }
}

/// Drop points along the winter road, roughly following `environment::terrain_height_at`.
const DROP_POINTS: &[(f32, f32)] = &[
    (6.0, 34.0),
    (-9.0, 46.0),
    (12.0, 58.0),
    (-2.0, 30.0),
    (4.0, 68.0),
];

const ORDER_SEQUENCE: [OrderKind; 3] = [OrderKind::Firewood, OrderKind::Milk, OrderKind::SpareParts];

pub(crate) fn make_order(index: u32) -> Order {
    let kind = ORDER_SEQUENCE[(index as usize) % ORDER_SEQUENCE.len()];
    let (x, z) = DROP_POINTS[(index as usize + 1) % DROP_POINTS.len()];
    let payload_kg = match kind {
        OrderKind::Firewood => 320.0,
        OrderKind::Milk => 180.0,
        OrderKind::SpareParts => 240.0,
    };
    let reward = (payload_kg * 4.0) as i32 + 350;
    let limit = 210.0 + payload_kg * 0.35;
    Order {
        kind,
        payload_kg,
        drop_xz: Vec2::new(x, z),
        radius: 6.0,
        reward_uah: reward,
        time_left_s: limit,
        time_limit_s: limit,
    }
}

fn issue_orders(time: Res<Time>, mut orders: ResMut<OrdersState>, mut hands: ResMut<HandsState>) {
    if orders.active.is_some() {
        return;
    }
    if orders.next_job_in > 0.0 {
        orders.next_job_in = (orders.next_job_in - time.delta_secs()).max(0.0);
        return;
    }
    let order = make_order(orders.completed + orders.failed);
    hands.notify(
        LocKey::OrderNew
            .with(order.kind.key())
            .with(order.kind.destination_key())
            .with(order.reward_uah),
    );
    orders.active = Some(order);
}

fn track_active_order(
    time: Res<Time>,
    sim: Res<EngineSimState>,
    mut orders: ResMut<OrdersState>,
    mut hands: ResMut<HandsState>,
) {
    let Some(mut order) = orders.active.clone() else {
        return;
    };
    order.time_left_s -= time.delta_secs();

    if order.time_left_s <= 0.0 {
        orders.active = None;
        orders.failed += 1;
        orders.next_job_in = 6.0;
        hands.notify(LocKey::OrderFailed.with(order.kind.destination_key()));
        hands.push_sfx(super::inventory::MechanicSfx::ErrorBuzz);
        return;
    }

    // The van itself has to arrive — and be standing still, i.e. actually unload.
    let arrived = order.distance_to(sim.veh_pos) < order.radius && sim.veh_speed.abs() < 1.0;
    if arrived {
        orders.money_uah += order.reward_uah;
        orders.completed += 1;
        orders.active = None;
        orders.next_job_in = 8.0;
        hands.notify(
            LocKey::OrderDelivered
                .with(order.kind.key())
                .with(order.kind.destination_key())
                .with(order.reward_uah)
                .with(orders.money_uah),
        );
        hands.push_sfx(super::inventory::MechanicSfx::MetalDrop);
        return;
    }

    orders.active = Some(order);
}

/// One line of HUD text describing the current job (used by the compass strip).
pub fn order_status_line(orders: &OrdersState, veh_pos: Vec3) -> Msg {
    match &orders.active {
        Some(order) => {
            let dist = order.distance_to(veh_pos);
            let clock = format!("{:02}:{:02}", (order.time_left_s / 60.0) as i32, (order.time_left_s % 60.0) as i32);
            LocKey::OrderStatus
                .with(order.kind.key())
                .with(order.kind.destination_key())
                .with(format!("{dist:.0}"))
                .with(order.reward_uah)
                .with(clock)
        }
        None => LocKey::OrderNextIn.with(format!("{:.0}", orders.next_job_in.max(0.0))),
    }
}
