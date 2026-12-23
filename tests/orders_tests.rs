//! Delivery loop: the HUD line has to tell the player where to go and what it pays.

use bevy::prelude::*;
use my_golf_4_car::bukhanka::i18n::{Arg, LocKey};
use my_golf_4_car::bukhanka::orders::{Order, OrderKind, OrdersState, order_status_line};

fn sample_order() -> Order {
    Order {
        kind: OrderKind::Firewood,
        payload_kg: 320.0,
        drop_xz: Vec2::new(6.0, 34.0),
        radius: 6.0,
        reward_uah: 1630,
        time_left_s: 125.0,
        time_limit_s: 210.0,
    }
}

#[test]
fn wallet_starts_with_enough_for_a_first_repair() {
    let state = OrdersState::default();
    assert_eq!(state.money_uah, 850);
    assert!(state.active.is_none());
}

#[test]
fn status_line_names_destination_reward_and_clock() {
    let mut state = OrdersState::default();
    state.active = Some(sample_order());
    let line = order_status_line(&state, Vec3::new(0.0, 0.5, 0.0));
    assert_eq!(line.key, LocKey::OrderStatus);
    assert_eq!(line.args[1], Arg::from(LocKey::OrderSawmill), "destination missing: {line:?}");
    assert_eq!(line.args[3], Arg::from(1630_i32), "reward missing: {line:?}");
    assert_eq!(line.args[4], Arg::from("02:05"), "clock missing: {line:?}");
}

#[test]
fn distance_is_measured_from_the_van() {
    let order = sample_order();
    let at_drop = order.distance_to(Vec3::new(6.0, 1.0, 34.0));
    assert!(at_drop < 0.01);
    let far = order.distance_to(Vec3::new(6.0, 1.0, 44.0));
    assert!((far - 10.0).abs() < 0.01);
}

#[test]
fn idle_state_counts_down_to_the_next_job() {
    let mut state = OrdersState::default();
    state.next_job_in = 4.5;
    let line = order_status_line(&state, Vec3::ZERO);
    assert_eq!(line.key, LocKey::OrderNextIn);
    assert!(line.args == [Arg::from("4")] || line.args == [Arg::from("5")], "countdown missing: {line:?}");
}
