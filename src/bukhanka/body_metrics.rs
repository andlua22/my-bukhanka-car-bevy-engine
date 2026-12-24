//! How big each rigid body is: the thinnest of its colliders, and how far the furthest point of any
//! is from its centre of mass. Avian 0.8.0 (`BodySizeMetricsPlugin`, switched off here) works this out
//! over all of a body's colliders once for every one of them that changed. The van has some 780 and
//! over a hundred are written in every step, which cost 2 ms a step in the garage and 5 or more on
//! the hill. Here it is once per body.

use avian3d::dynamics::rigid_body::body_size_metrics::BodySizeMetrics;
use avian3d::prelude::*;
use bevy::ecs::entity::EntityHashSet;
use bevy::prelude::*;

pub struct BodyMetricsPlugin;

impl Plugin for BodyMetricsPlugin {
    fn build(&self, app: &mut App) {
        // Where Avian has its own: before the solver and continuous collision detection read them.
        app.add_systems(PhysicsSchedule, measure_bodies.before(PhysicsStepSystems::Solver).ambiguous_with_all());
    }
}

fn measure_bodies(
    mut bodies: Query<(&mut BodySizeMetrics, &RigidBodyColliders, &ComputedCenterOfMass)>,
    weighed: Query<Entity, (With<BodySizeMetrics>, Changed<ComputedCenterOfMass>)>,
    changed: Query<&ColliderOf, Or<(Changed<Collider>, Changed<ColliderTransform>)>>,
    colliders: Query<(Entity, &Collider, &ColliderTransform)>,
    mut due: Local<EntityHashSet>,
) {
    due.clear();
    due.extend(&weighed);
    due.extend(changed.iter().map(|of| of.body));
    for &body in due.iter() {
        let Ok((mut metrics, its, com)) = bodies.get_mut(body) else { continue };
        let mut all = BodySizeMetrics::default();
        for (entity, collider, at) in colliders.iter_many(its).matched() {
            let thickness = collider.ccd_thickness_with_context(ColliderContext::new(entity, &()));
            let reach =
                collider.max_distance_to_point_with_context(com.0 - at.translation, ColliderContext::new(entity, &()));
            all.ccd_thickness = all.ccd_thickness.min(thickness);
            all.sweep_radius = all.sweep_radius.max(reach);
        }
        *metrics = all;
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use bevy::time::TimeUpdateStrategy;

    use super::*;

    /// A body of several colliders, one of which is then moved out: what is measured of it each time.
    fn measured(physics: impl FnOnce(&mut App)) -> [BodySizeMetrics; 3] {
        let mut app = App::new();
        app.add_plugins((MinimalPlugins, TransformPlugin, AssetPlugin::default(), bevy::mesh::MeshPlugin));
        physics(&mut app);
        app.insert_resource(TimeUpdateStrategy::ManualDuration(Duration::from_secs_f64(1.0 / 64.0)));
        app.finish();
        let body = app
            .world_mut()
            .spawn((RigidBody::Dynamic, GravityScale(0.0), Transform::default()))
            .with_children(|body| {
                body.spawn((Collider::cuboid(1.0, 0.2, 2.0), Transform::from_xyz(0.0, 0.0, 0.0)));
                body.spawn((Collider::sphere(0.3), Transform::from_xyz(1.5, 0.0, 0.0)));
            })
            .id();
        let step = |app: &mut App| {
            for _ in 0..4 {
                app.update();
            }
            *app.world().get::<BodySizeMetrics>(body).expect("its size")
        };
        let at_first = step(&mut app);
        let ball = app.world().get::<Children>(body).expect("its colliders")[1];
        app.world_mut().get_mut::<Transform>(ball).expect("where it is").translation.x = 4.0;
        let moved = step(&mut app);
        app.world_mut().entity_mut(ball).insert(Collider::cuboid(0.02, 0.5, 0.5));
        [at_first, moved, step(&mut app)]
    }

    #[test]
    fn measured_as_avian_would_have() {
        let avians = measured(|app| {
            app.add_plugins(PhysicsPlugins::default());
        });
        let ours = measured(|app| {
            app.add_plugins((
                PhysicsPlugins::default().build().disable::<BodySizeMetricsPlugin<Collider>>(),
                BodyMetricsPlugin,
            ));
        });
        assert_eq!(ours, avians);
        assert!(avians[1].sweep_radius > avians[0].sweep_radius + 1.0, "the ball moved out: {avians:?}");
        assert!(avians[2].ccd_thickness < avians[1].ccd_thickness, "a thin plate took its place: {avians:?}");
    }
}
