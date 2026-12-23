//! A small picture of each tool a job can call for, drawn in code: white, so that the node showing it
//! picks the colour.

use std::f32::consts::{FRAC_PI_4, PI};

use bevy::asset::RenderAssetUsages;
use bevy::prelude::*;
use bevy::render::render_resource::{Extent3d, TextureDimension, TextureFormat};

use crate::bukhanka::inventory::ToolReq;

/// Pixels on a side.
const SIZE: usize = 48;

/// One picture for every size of wrench, and one for each other tool.
const SHAPES: [ToolReq; 7] = [
    ToolReq::Wrench(0),
    ToolReq::LugWrench,
    ToolReq::Screwdriver,
    ToolReq::OilFilterWrench,
    ToolReq::SparkPlugWrench,
    ToolReq::FootPump,
    ToolReq::Rag,
];

fn shape(tool: ToolReq) -> usize {
    match tool {
        ToolReq::Wrench(_) => 0,
        ToolReq::LugWrench => 1,
        ToolReq::Screwdriver => 2,
        ToolReq::OilFilterWrench => 3,
        ToolReq::SparkPlugWrench => 4,
        ToolReq::FootPump => 5,
        ToolReq::Rag => 6,
    }
}

#[derive(Resource)]
pub struct ToolIcons(Vec<Handle<Image>>);

impl ToolIcons {
    pub fn of(&self, tool: ToolReq) -> Handle<Image> {
        self.0[shape(tool)].clone()
    }
}

impl FromWorld for ToolIcons {
    fn from_world(world: &mut World) -> Self {
        let mut images = world.resource_mut::<Assets<Image>>();
        Self(SHAPES.iter().map(|&tool| images.add(image(tool))).collect())
    }
}

fn image(tool: ToolReq) -> Image {
    Image::new(
        Extent3d { width: SIZE as u32, height: SIZE as u32, depth_or_array_layers: 1 },
        TextureDimension::D2,
        pixels(tool),
        TextureFormat::Rgba8UnormSrgb,
        RenderAssetUsages::RENDER_WORLD,
    )
}

fn pixels(tool: ToolReq) -> Vec<u8> {
    let step = 2.0 / SIZE as f32;
    (0..SIZE * SIZE)
        .flat_map(|i| {
            let at = vec2((i % SIZE) as f32 + 0.5, (i / SIZE) as f32 + 0.5) * step - Vec2::ONE;
            // One pixel of fade across the edge.
            let cover = (0.5 - distance(tool, at) / step).clamp(0.0, 1.0);
            [255, 255, 255, (cover * 255.0).round() as u8]
        })
        .collect()
}

// Signed distances in a square from -1 to 1, y down: negative inside.

fn line(p: Vec2, a: Vec2, b: Vec2, half_width: f32) -> f32 {
    let along = ((p - a).dot(b - a) / (b - a).length_squared()).clamp(0.0, 1.0);
    p.distance(a + (b - a) * along) - half_width
}

fn disc(p: Vec2, centre: Vec2, radius: f32) -> f32 {
    p.distance(centre) - radius
}

fn ring(p: Vec2, centre: Vec2, radius: f32, half_width: f32) -> f32 {
    disc(p, centre, radius).abs() - half_width
}

/// A box turned by `angle` about its centre.
fn block(p: Vec2, centre: Vec2, half: Vec2, angle: f32) -> f32 {
    let q = Vec2::from_angle(-angle).rotate(p - centre).abs() - half;
    q.max(Vec2::ZERO).length() + q.max_element().min(0.0)
}

fn any(parts: &[f32]) -> f32 {
    parts.iter().copied().fold(f32::INFINITY, f32::min)
}

fn without(shape: f32, hole: f32) -> f32 {
    shape.max(-hole)
}

fn distance(tool: ToolReq, p: Vec2) -> f32 {
    match tool {
        // Open jaws up and to the right, a ring at the other end.
        ToolReq::Wrench(_) => any(&[
            line(p, vec2(-0.40, 0.40), vec2(0.30, -0.30), 0.12),
            ring(p, vec2(-0.55, 0.55), 0.23, 0.10),
            without(disc(p, vec2(0.45, -0.45), 0.38), block(p, vec2(0.70, -0.70), vec2(0.36, 0.13), -FRAC_PI_4)),
        ]),
        ToolReq::LugWrench => any(&[
            line(p, vec2(-0.60, -0.60), vec2(0.60, 0.60), 0.085),
            line(p, vec2(-0.60, 0.60), vec2(0.60, -0.60), 0.085),
            ring(p, vec2(-0.66, -0.66), 0.16, 0.08),
            ring(p, vec2(0.66, -0.66), 0.16, 0.08),
            ring(p, vec2(-0.66, 0.66), 0.16, 0.08),
            ring(p, vec2(0.66, 0.66), 0.16, 0.08),
        ]),
        ToolReq::Screwdriver => any(&[
            line(p, vec2(-0.66, 0.66), vec2(-0.20, 0.20), 0.21),
            line(p, vec2(-0.14, 0.14), vec2(0.66, -0.66), 0.075),
            block(p, vec2(0.70, -0.70), vec2(0.16, 0.055), -FRAC_PI_4),
        ]),
        // A strap round a filter, on a handle.
        ToolReq::OilFilterWrench => any(&[
            without(ring(p, vec2(0.22, -0.22), 0.52, 0.085), block(p, vec2(-0.10, 0.10), vec2(0.07, 0.20), -FRAC_PI_4)),
            line(p, vec2(-0.24, 0.02), vec2(-0.62, 0.64), 0.09),
            line(p, vec2(-0.02, 0.24), vec2(-0.62, 0.64), 0.09),
            disc(p, vec2(0.22, -0.22), 0.20),
        ]),
        // A tee handle over a deep hollow socket.
        ToolReq::SparkPlugWrench => any(&[
            line(p, vec2(-0.60, -0.70), vec2(0.60, -0.70), 0.10),
            line(p, vec2(0.0, -0.70), vec2(0.0, 0.0), 0.09),
            without(block(p, vec2(0.0, 0.42), vec2(0.27, 0.43), 0.0), block(p, vec2(0.0, 0.72), vec2(0.13, 0.30), 0.0)),
        ]),
        ToolReq::FootPump => any(&[
            block(p, vec2(0.0, 0.68), vec2(0.82, 0.09), 0.0),
            line(p, vec2(-0.48, 0.48), vec2(0.30, 0.10), 0.17),
            line(p, vec2(0.02, 0.56), vec2(0.60, -0.42), 0.07),
            block(p, vec2(0.62, -0.46), vec2(0.27, 0.07), 0.12 * PI),
            line(p, vec2(-0.62, 0.42), vec2(-0.74, -0.34), 0.05),
            disc(p, vec2(-0.74, -0.42), 0.12),
        ]),
        // A square of cloth with a wavy hem and two creases.
        ToolReq::Rag => {
            let wave = 0.055 * (7.0 * p.y.atan2(p.x)).sin();
            let cloth = block(p, Vec2::ZERO, vec2(0.62, 0.56), 0.06 * PI) - 0.08 + wave;
            without(cloth, any(&[
                line(p, vec2(-0.45, -0.10), vec2(0.30, -0.42), 0.045),
                line(p, vec2(-0.20, 0.30), vec2(0.48, 0.05), 0.045),
            ]))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_tool_has_a_picture_of_its_own_inside_the_square() {
        let drawn: Vec<Vec<u8>> = SHAPES.iter().map(|&tool| pixels(tool)).collect();
        for (i, (tool, data)) in SHAPES.iter().zip(&drawn).enumerate() {
            assert_eq!(shape(*tool), i);
            let alpha: Vec<u8> = data.chunks(4).map(|px| px[3]).collect();
            let inked = alpha.iter().filter(|&&a| a > 127).count() as f32 / alpha.len() as f32;
            assert!((0.10..0.60).contains(&inked), "{tool:?} covers {inked:.2}");
            let edge = (0..SIZE).flat_map(|k| [k, SIZE * (SIZE - 1) + k, SIZE * k, SIZE * k + SIZE - 1]);
            assert!(edge.map(|k| alpha[k]).all(|a| a < 128), "{tool:?} is cut by its edge");
            for other in &drawn[..i] {
                let differing = data.chunks(4).zip(other.chunks(4)).filter(|(a, b)| a[3].abs_diff(b[3]) > 127).count();
                assert!(differing > SIZE, "{tool:?} looks like another");
            }
        }
        assert_eq!(shape(ToolReq::Wrench(10)), shape(ToolReq::Wrench(19)));
    }
}
