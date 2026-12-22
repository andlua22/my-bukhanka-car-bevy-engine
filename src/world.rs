use bevy::picking::Pickable;
use bevy::prelude::*;
use std::f32::consts::{PI, TAU};

#[derive(Component)]
pub struct LiftPlatformArm(pub f32);

#[derive(Resource)]
pub struct GarageLift {
    pub target_height: f32,
    pub current_height: f32,
    pub max_height: f32,
}

impl Default for GarageLift {
    fn default() -> Self {
        Self {
            target_height: 0.0,
            current_height: 0.0,
            max_height: 1.32,
        }
    }
}

pub fn setup_world(
    mut commands: Commands,
    mut meshes: ResMut<Assets<Mesh>>,
    mut materials: ResMut<Assets<StandardMaterial>>,
) {
    // Snow-covered winter ground (640m x 500m)
    let snow_ground_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.86, 0.90, 0.95),
        perceptual_roughness: 0.88,
        metallic: 0.0,
        ..default()
    });
    commands.spawn((
        Name::new("World_SnowPlane"),
        Mesh3d(meshes.add(Plane3d::default().mesh().size(640.0, 500.0))),
        MeshMaterial3d(snow_ground_mat.clone()),
        Transform::from_xyz(0.0, -0.02, -110.0),
        Pickable::IGNORE,
    ));

    // Workshop concrete floor (12m x 14m, centered around car at (0,0,0))
    let epoxy_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.32, 0.34, 0.38),
        perceptual_roughness: 0.62,
        metallic: 0.04,
        ..default()
    });
    commands.spawn((
        Name::new("Garage_Floor"),
        Mesh3d(meshes.add(Cuboid::new(11.5, 0.04, 13.0))),
        MeshMaterial3d(epoxy_mat),
        Transform::from_xyz(0.0, -0.02, 0.0),
        Pickable::IGNORE,
    ));

    // Wet cleared winter asphalt apron leading straight onto the snowy test circuit (-Z is forward!)
    let asphalt_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.14, 0.15, 0.17),
        perceptual_roughness: 0.58,
        metallic: 0.04,
        ..default()
    });
    commands.spawn((
        Name::new("Track_GarageApron"),
        Mesh3d(meshes.add(Cuboid::new(12.0, 0.025, 42.0))),
        MeshMaterial3d(asphalt_mat.clone()),
        Transform::from_xyz(0.0, -0.014, -27.5),
        Pickable::IGNORE,
    ));

    // Closed snowy winter test circuit loop
    build_test_circuit(&mut commands, &mut meshes, &mut materials, asphalt_mat, snow_ground_mat);

    // Garage walls (open on -Z side facing the circuit so you can drive straight out!)
    let wall_light = materials.add(StandardMaterial {
        base_color: Color::srgb(0.76, 0.78, 0.80),
        perceptual_roughness: 0.78,
        ..default()
    });
    let wall_dark = materials.add(StandardMaterial {
        base_color: Color::srgb(0.20, 0.22, 0.25),
        perceptual_roughness: 0.7,
        ..default()
    });
    let vw_blue = materials.add(StandardMaterial {
        base_color: Color::srgb(0.06, 0.24, 0.62),
        perceptual_roughness: 0.35,
        metallic: 0.1,
        ..default()
    });

    // Back wall (+Z = +6.5), Left wall (-X = -5.75), Right wall (+X = +5.75)
    let wall_specs = [
        ("Garage_Wall_Back", Vec3::new(0.0, 2.4, 6.45), Vec3::new(11.6, 4.8, 0.22)),
        ("Garage_Wall_Left", Vec3::new(-5.7, 2.4, 0.0), Vec3::new(0.22, 4.8, 13.0)),
        ("Garage_Wall_Right", Vec3::new(5.7, 2.4, 0.0), Vec3::new(0.22, 4.8, 13.0)),
    ];
    for (name, pos, size) in wall_specs {
        commands.spawn((
            Name::new(name),
            Mesh3d(meshes.add(Cuboid::from_size(size))),
            MeshMaterial3d(wall_light.clone()),
            Transform::from_translation(pos),
            Pickable::IGNORE,
        ));
    }

    // VW blue accent stripe running along back & side walls
    let stripe_specs = [
        (Vec3::new(0.0, 1.35, 6.32), Vec3::new(11.3, 0.18, 0.04)),
        (Vec3::new(-5.57, 1.35, 0.0), Vec3::new(0.04, 0.18, 12.7)),
        (Vec3::new(5.57, 1.35, 0.0), Vec3::new(0.04, 0.18, 12.7)),
    ];
    for (pos, size) in stripe_specs {
        commands.spawn((
            Mesh3d(meshes.add(Cuboid::from_size(size))),
            MeshMaterial3d(vw_blue.clone()),
            Transform::from_translation(pos),
            Pickable::IGNORE,
        ));
    }

    // Lower charcoal dado band on walls
    let dado_specs = [
        (Vec3::new(0.0, 0.62, 6.33), Vec3::new(11.3, 1.24, 0.03)),
        (Vec3::new(-5.58, 0.62, 0.0), Vec3::new(0.03, 1.24, 12.7)),
        (Vec3::new(5.58, 0.62, 0.0), Vec3::new(0.03, 1.24, 12.7)),
    ];
    for (pos, size) in dado_specs {
        commands.spawn((
            Mesh3d(meshes.add(Cuboid::from_size(size))),
            MeshMaterial3d(wall_dark.clone()),
            Transform::from_translation(pos),
            Pickable::IGNORE,
        ));
    }

    // Front bay door header lintel (high so chase camera exits smoothly)
    commands.spawn((
        Name::new("Garage_Header"),
        Mesh3d(meshes.add(Cuboid::new(11.6, 0.7, 0.35))),
        MeshMaterial3d(wall_dark.clone()),
        Transform::from_xyz(0.0, 4.45, -6.4),
        Pickable::IGNORE,
    ));

    // Subtle open steel ceiling trusses (not a solid roof box so cameras never clip black)
    let truss_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.28, 0.30, 0.34),
        metallic: 0.6,
        perceptual_roughness: 0.45,
        ..default()
    });
    for z in [-4.5_f32, -1.5, 1.5, 4.5] {
        commands.spawn((
            Mesh3d(meshes.add(Cuboid::new(11.4, 0.14, 0.16))),
            MeshMaterial3d(truss_mat.clone()),
            Transform::from_xyz(0.0, 4.72, z),
            Pickable::IGNORE,
        ));
    }

    // LED shop light tubes
    let led_mat = materials.add(StandardMaterial {
        base_color: Color::WHITE,
        emissive: LinearRgba::new(5.0, 5.2, 5.8, 1.0),
        ..default()
    });
    for (x, z) in [(-1.8_f32, -1.8), (1.8, -1.8), (-1.8, 1.8), (1.8, 1.8)] {
        commands.spawn((
            Mesh3d(meshes.add(Cuboid::new(0.14, 0.05, 1.9))),
            MeshMaterial3d(led_mat.clone()),
            Transform::from_xyz(x, 4.58, z),
            Pickable::IGNORE,
        ));
    }

    // 2-Post Hydraulic Car Lift (left/right blue columns + animated lift arms)
    let lift_steel = materials.add(StandardMaterial {
        base_color: Color::srgb(0.08, 0.32, 0.72),
        metallic: 0.45,
        perceptual_roughness: 0.35,
        ..default()
    });
    let lift_arm_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.92, 0.62, 0.08),
        metallic: 0.35,
        perceptual_roughness: 0.4,
        ..default()
    });
    for (side, x) in [("Left", -1.95_f32), ("Right", 1.95_f32)] {
        commands.spawn((
            Name::new(format!("Lift_Column_{}", side)),
            Mesh3d(meshes.add(Cuboid::new(0.24, 3.65, 0.28))),
            MeshMaterial3d(lift_steel.clone()),
            Transform::from_xyz(x, 1.825, 0.0),
            Pickable::IGNORE,
        ));
        commands.spawn((
            Mesh3d(meshes.add(Cuboid::new(0.46, 0.05, 0.56))),
            MeshMaterial3d(wall_dark.clone()),
            Transform::from_xyz(x, 0.025, 0.0),
            Pickable::IGNORE,
        ));
    }

    // Animated lifting carriages & swing arms under Golf Mk4 jacking points
    for x_sign in [-1.0_f32, 1.0] {
        commands.spawn((
            Name::new("Lift_Carriage"),
            LiftPlatformArm(0.06),
            Mesh3d(meshes.add(Cuboid::new(0.28, 0.22, 0.34))),
            MeshMaterial3d(lift_arm_mat.clone()),
            Transform::from_xyz(x_sign * 1.80, 0.06, 0.0),
            Pickable::IGNORE,
        ));
        for z_off in [-0.72_f32, 0.72] {
            commands.spawn((
                Name::new("Lift_Arm"),
                LiftPlatformArm(0.03),
                Mesh3d(meshes.add(Cuboid::new(0.98, 0.05, 0.11))),
                MeshMaterial3d(lift_arm_mat.clone()),
                Transform::from_xyz(x_sign * 1.25, 0.03, z_off),
                Pickable::IGNORE,
            ));
        }
    }

    // Red Mechanic Tool Chest & Workbench along the right wall (+X)
    let red_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.76, 0.10, 0.10),
        metallic: 0.35,
        perceptual_roughness: 0.34,
        ..default()
    });
    let wood_top = materials.add(StandardMaterial {
        base_color: Color::srgb(0.56, 0.40, 0.24),
        perceptual_roughness: 0.72,
        ..default()
    });
    commands.spawn((
        Name::new("Garage_Workbench"),
        Mesh3d(meshes.add(Cuboid::new(0.85, 0.90, 3.2))),
        MeshMaterial3d(wall_dark.clone()),
        Transform::from_xyz(4.95, 0.45, -1.2),
        Pickable::IGNORE,
    ));
    commands.spawn((
        Mesh3d(meshes.add(Cuboid::new(0.90, 0.06, 3.3))),
        MeshMaterial3d(wood_top),
        Transform::from_xyz(4.95, 0.93, -1.2),
        Pickable::IGNORE,
    ));
    commands.spawn((
        Name::new("Garage_ToolChest"),
        Mesh3d(meshes.add(Cuboid::new(0.62, 1.05, 1.1))),
        MeshMaterial3d(red_mat.clone()),
        Transform::from_xyz(4.95, 0.525, 1.65),
        Pickable::IGNORE,
    ));

    // Winter props on workbench: glowing orange shop heater, red Coffee Thermos, and blue Tech Passport folder
    let heater_glow = materials.add(StandardMaterial {
        base_color: Color::srgb(1.0, 0.42, 0.08),
        emissive: LinearRgba::new(4.2, 1.4, 0.15, 1.0),
        ..default()
    });
    commands.spawn((
        Name::new("Garage_ShopHeater"),
        Mesh3d(meshes.add(Cuboid::new(0.42, 0.55, 0.36))),
        MeshMaterial3d(wall_dark.clone()),
        Transform::from_xyz(-4.65, 0.275, 2.2),
        Pickable::IGNORE,
    ));
    commands.spawn((
        Mesh3d(meshes.add(Cuboid::new(0.04, 0.30, 0.26))),
        MeshMaterial3d(heater_glow),
        Transform::from_xyz(-4.43, 0.30, 2.2),
        Pickable::IGNORE,
    ));
    commands.spawn((
        Name::new("Garage_CoffeeThermos"),
        Mesh3d(meshes.add(Cylinder::new(0.052, 0.28))),
        MeshMaterial3d(red_mat),
        Transform::from_xyz(4.78, 1.10, -0.45),
        Pickable::IGNORE,
    ));
    commands.spawn((
        Name::new("Garage_TechPassportProp"),
        Mesh3d(meshes.add(Cuboid::new(0.20, 0.014, 0.26))),
        MeshMaterial3d(vw_blue),
        Transform::from_xyz(4.78, 0.968, -1.05),
        Pickable::IGNORE,
    ));

    // Oil drums along the left wall
    let blue_drum = materials.add(StandardMaterial {
        base_color: Color::srgb(0.08, 0.34, 0.68),
        metallic: 0.35,
        perceptual_roughness: 0.45,
        ..default()
    });
    let gold_drum = materials.add(StandardMaterial {
        base_color: Color::srgb(0.82, 0.58, 0.12),
        metallic: 0.3,
        perceptual_roughness: 0.45,
        ..default()
    });
    for (i, (z, mat)) in [(-2.8_f32, blue_drum), (-2.1, gold_drum)].into_iter().enumerate() {
        commands.spawn((
            Name::new(format!("Garage_Drum_{}", i)),
            Mesh3d(meshes.add(Cylinder::new(0.29, 0.88))),
            MeshMaterial3d(mat),
            Transform::from_xyz(-4.85, 0.44, z),
            Pickable::IGNORE,
        ));
    }

    // Lighting: warm daylight Sun outside + crisp neutral shop PointLights over engine bay
    commands.spawn((
        Name::new("Sun_DirectionalLight"),
        DirectionalLight {
            color: Color::srgb(1.0, 0.96, 0.88),
            illuminance: 24_000.0,
            shadow_maps_enabled: true,
            ..default()
        },
        Transform::from_xyz(18.0, 28.0, -18.0).looking_at(Vec3::ZERO, Vec3::Y),
    ));

    for (name, pos, intensity) in [
        ("ShopLight_FrontBay", Vec3::new(-0.8, 3.6, -1.8), 65_000.0),
        ("ShopLight_RightBay", Vec3::new(1.8, 3.5, 0.5), 48_000.0),
        ("ShopLight_Rear", Vec3::new(-1.2, 3.5, 2.8), 38_000.0),
        ("ShopLight_EngineFill", Vec3::new(-0.3, 2.1, -1.45), 22_000.0),
    ] {
        commands.spawn((
            Name::new(name),
            PointLight {
                color: Color::srgb(0.96, 0.97, 1.0),
                intensity,
                range: 18.0,
                shadow_maps_enabled: name == "ShopLight_FrontBay",
                ..default()
            },
            Transform::from_translation(pos),
        ));
    }
}

fn build_test_circuit(
    commands: &mut Commands,
    meshes: &mut Assets<Mesh>,
    materials: &mut Assets<StandardMaterial>,
    asphalt_mat: Handle<StandardMaterial>,
    snow_mat: Handle<StandardMaterial>,
) {
    let white_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.92, 0.94, 0.96),
        perceptual_roughness: 0.72,
        ..default()
    });
    let red_curb_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.84, 0.14, 0.12),
        perceptual_roughness: 0.72,
        ..default()
    });
    let cone_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.96, 0.34, 0.04),
        perceptual_roughness: 0.55,
        ..default()
    });
    let steel_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.42, 0.45, 0.50),
        metallic: 0.6,
        perceptual_roughness: 0.4,
        ..default()
    });
    let trunk_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.28, 0.19, 0.12),
        perceptual_roughness: 0.92,
        ..default()
    });
    let pine_mat = materials.add(StandardMaterial {
        base_color: Color::srgb(0.09, 0.24, 0.13),
        perceptual_roughness: 0.90,
        ..default()
    });
    let ice_mat = materials.add(StandardMaterial {
        base_color: Color::srgba(0.68, 0.84, 0.96, 0.72),
        perceptual_roughness: 0.08,
        metallic: 0.20,
        alpha_mode: AlphaMode::Blend,
        ..default()
    });

    // Parametric stadium circuit centered at (x = 45, z = -125), straightaway directly along x=0!
    // Left straightaway runs from z = -20 to z = -220 along x = 0 (width = 14m)
    let straight_mesh = meshes.add(Cuboid::new(14.0, 0.025, 220.0));
    commands.spawn((
        Name::new("Track_Straight_Main"),
        Mesh3d(straight_mesh.clone()),
        MeshMaterial3d(asphalt_mat.clone()),
        Transform::from_xyz(0.0, -0.012, -135.0),
        Pickable::IGNORE,
    ));
    commands.spawn((
        Name::new("Track_Straight_Back"),
        Mesh3d(straight_mesh),
        MeshMaterial3d(asphalt_mat.clone()),
        Transform::from_xyz(110.0, -0.012, -135.0),
        Pickable::IGNORE,
    ));

    // Curved ends (semicircles of radius 55m centered at (55, -245) and (55, -25))
    let seg_mesh = meshes.add(Cuboid::new(14.0, 0.025, 11.5));
    let curb_mesh = meshes.add(Cuboid::new(1.1, 0.08, 3.2));
    for (cz, start_angle) in [(-245.0_f32, PI), (-25.0_f32, 0.0)] {
        let steps = 18;
        for i in 0..steps {
            let a = start_angle + (i as f32 + 0.5) / steps as f32 * PI;
            let px = 55.0 + 55.0 * a.cos();
            let pz = cz + 55.0 * a.sin();
            commands.spawn((
                Mesh3d(seg_mesh.clone()),
                MeshMaterial3d(asphalt_mat.clone()),
                Transform::from_xyz(px, -0.012, pz)
                    .with_rotation(Quat::from_rotation_y(-a)),
                Pickable::IGNORE,
            ));
            let cmat = if i % 2 == 0 {
                red_curb_mat.clone()
            } else {
                white_mat.clone()
            };
            let cx = 55.0 + 62.2 * a.cos();
            let cz_p = cz + 62.2 * a.sin();
            commands.spawn((
                Mesh3d(curb_mesh.clone()),
                MeshMaterial3d(cmat),
                Transform::from_xyz(cx, 0.025, cz_p)
                    .with_rotation(Quat::from_rotation_y(-a)),
                Pickable::IGNORE,
            ));
        }
    }

    // Center dashed lane lines + red/white side curbs along the main straightaway (x = 0)
    let dash_mesh = meshes.add(Cuboid::new(0.22, 0.03, 4.2));
    for i in 0..22 {
        let z = -34.0 - i as f32 * 9.5;
        commands.spawn((
            Mesh3d(dash_mesh.clone()),
            MeshMaterial3d(white_mat.clone()),
            Transform::from_xyz(0.0, -0.008, z),
            Pickable::IGNORE,
        ));
        let cmat = if i % 2 == 0 {
            red_curb_mat.clone()
        } else {
            white_mat.clone()
        };
        for side in [-7.25_f32, 7.25] {
            commands.spawn((
                Mesh3d(curb_mesh.clone()),
                MeshMaterial3d(cmat.clone()),
                Transform::from_xyz(side, 0.025, z),
                Pickable::IGNORE,
            ));
        }
    }

    // Start / Speed-Trap overhead arch at z = -42
    commands.spawn((
        Name::new("Track_StartArch_L"),
        Mesh3d(meshes.add(Cuboid::new(0.45, 5.2, 0.45))),
        MeshMaterial3d(steel_mat.clone()),
        Transform::from_xyz(-8.2, 2.6, -42.0),
        Pickable::IGNORE,
    ));
    commands.spawn((
        Name::new("Track_StartArch_R"),
        Mesh3d(meshes.add(Cuboid::new(0.45, 5.2, 0.45))),
        MeshMaterial3d(steel_mat),
        Transform::from_xyz(8.2, 2.6, -42.0),
        Pickable::IGNORE,
    ));
    commands.spawn((
        Name::new("Track_StartArch_Banner"),
        Mesh3d(meshes.add(Cuboid::new(17.2, 1.05, 0.35))),
        MeshMaterial3d(materials.add(StandardMaterial {
            base_color: Color::srgb(0.06, 0.25, 0.65),
            perceptual_roughness: 0.4,
            ..default()
        })),
        Transform::from_xyz(0.0, 5.1, -42.0),
        Pickable::IGNORE,
    ));

    // Slalom cones near the outer edge of the straightaway (visual speed markers)
    let cone_mesh = meshes.add(Cone::new(0.22, 0.56));
    for i in 0..8 {
        let z = -60.0 - i as f32 * 18.0;
        let x = if i % 2 == 0 { -5.8 } else { 5.8 };
        commands.spawn((
            Mesh3d(cone_mesh.clone()),
            MeshMaterial3d(cone_mat.clone()),
            Transform::from_xyz(x, 0.28, z),
            Pickable::IGNORE,
        ));
    }

    // Glistening pale-blue black-ice patches on winter track
    for (ix, iz, ir) in [(0.0_f32, -148.0, 9.5), (55.0, -300.0, 14.0), (110.0, -135.0, 10.5)] {
        commands.spawn((
            Name::new("Track_BlackIcePatch"),
            Mesh3d(meshes.add(Cylinder::new(ir, 0.015))),
            MeshMaterial3d(ice_mat.clone()),
            Transform::from_xyz(ix, 0.008, iz),
            Pickable::IGNORE,
        ));
    }

    // Plowed snowbanks lining both sides of the main winter straightaway
    let bank_mesh = meshes.add(Cuboid::new(2.4, 0.62, 16.0));
    for i in 0..14 {
        let z = -32.0 - i as f32 * 16.5;
        for side in [-9.2_f32, 9.2] {
            commands.spawn((
                Mesh3d(bank_mesh.clone()),
                MeshMaterial3d(snow_mat.clone()),
                Transform::from_xyz(side, 0.26, z),
                Pickable::IGNORE,
            ));
        }
    }

    // Cozy roadside winter Auto-Shop / Fuel Kiosk beside the start arch
    let kiosk_wall = materials.add(StandardMaterial {
        base_color: Color::srgb(0.82, 0.78, 0.72),
        perceptual_roughness: 0.82,
        ..default()
    });
    let kiosk_blue = materials.add(StandardMaterial {
        base_color: Color::srgb(0.06, 0.24, 0.64),
        perceptual_roughness: 0.40,
        ..default()
    });
    commands.spawn((
        Name::new("Track_WinterKiosk"),
        Mesh3d(meshes.add(Cuboid::new(7.0, 3.2, 5.2))),
        MeshMaterial3d(kiosk_wall),
        Transform::from_xyz(-16.5, 1.6, -42.0),
        Pickable::IGNORE,
    ));
    commands.spawn((
        Mesh3d(meshes.add(Cuboid::new(7.8, 0.55, 6.0))),
        MeshMaterial3d(snow_mat.clone()),
        Transform::from_xyz(-16.5, 3.45, -42.0),
        Pickable::IGNORE,
    ));
    commands.spawn((
        Mesh3d(meshes.add(Cuboid::new(0.18, 0.65, 4.6))),
        MeshMaterial3d(kiosk_blue),
        Transform::from_xyz(-12.92, 2.55, -42.0),
        Pickable::IGNORE,
    ));

    // Snow-laden pine/spruce trees flanking the winter autodrome
    let trunk_mesh = meshes.add(Cylinder::new(0.24, 2.8));
    let cone_low = meshes.add(Cone::new(2.2, 3.6));
    let cone_top = meshes.add(Cone::new(1.55, 2.8));
    let snow_cap = meshes.add(Cone::new(1.15, 1.55));
    for i in 0..24 {
        let z = -22.0 - i as f32 * 11.0;
        let angle = (i as f32 * 1.73).sin() * 2.5;
        for (base_x, jitter) in [(-18.5_f32, angle), (20.0, -angle), (132.0, angle)] {
            // Keep clear of winter kiosk
            if base_x < -10.0 && (z - -42.0).abs() < 8.0 {
                continue;
            }
            let tx = base_x + jitter;
            let ry = Quat::from_rotation_y((i as f32) * TAU / 7.0);
            commands.spawn((
                Mesh3d(trunk_mesh.clone()),
                MeshMaterial3d(trunk_mat.clone()),
                Transform::from_xyz(tx, 1.4, z),
                Pickable::IGNORE,
            ));
            commands.spawn((
                Mesh3d(cone_low.clone()),
                MeshMaterial3d(pine_mat.clone()),
                Transform::from_xyz(tx, 3.6, z).with_rotation(ry),
                Pickable::IGNORE,
            ));
            commands.spawn((
                Mesh3d(cone_top.clone()),
                MeshMaterial3d(pine_mat.clone()),
                Transform::from_xyz(tx, 5.4, z).with_rotation(ry),
                Pickable::IGNORE,
            ));
            commands.spawn((
                Mesh3d(snow_cap.clone()),
                MeshMaterial3d(snow_mat.clone()),
                Transform::from_xyz(tx, 6.45, z).with_rotation(ry),
                Pickable::IGNORE,
            ));
        }
    }
}

pub fn animate_garage_lift(
    time: Res<Time>,
    mut lift: ResMut<GarageLift>,
    mut arm_q: Query<(&LiftPlatformArm, &mut Transform)>,
    mut car_root_q: Query<&mut Transform, (With<crate::car_loader::GolfCarRoot>, Without<LiftPlatformArm>)>,
    mode: Res<State<crate::GameMode>>,
) {
    let dt = time.delta_secs().min(0.05);
    let desired = if *mode.get() == crate::GameMode::Mechanic {
        lift.target_height
    } else {
        0.0
    };
    let diff = desired - lift.current_height;
    let speed = 0.72 * dt;
    if diff.abs() <= speed {
        lift.current_height = desired;
    } else {
        lift.current_height += diff.signum() * speed;
    }

    for (arm, mut tf) in &mut arm_q {
        tf.translation.y = arm.0 + lift.current_height;
    }

    if *mode.get() == crate::GameMode::Mechanic
        && let Ok(mut car_tf) = car_root_q.single_mut()
    {
        car_tf.translation.y = lift.current_height;
    }
}
