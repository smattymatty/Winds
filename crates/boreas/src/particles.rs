//! Particles: a game describes a `Puff`, then sends a `Spray` wherever it wants
//! one. Each Particle flies, lies still, and Lingers. Presentation only, and
//! the same seed always sprays the same way.

use crate::inspect::{self, InspectApp};
use crate::linger::{Linger, LingerPlugin};
use aeolus::Pcg32;
use bevy::prelude::*;

/// Sprays draw from their own stream, so a game may hand over a seed it uses elsewhere.
const STREAM: u64 = 2;

/// What one Particle looks like.
#[derive(Clone, Debug)]
pub enum Picture {
    Square {
        color: Color,
        px: f32,
    },
    /// A row of `frames` frames, played round at `fps`, each Particle out of step.
    Sheet {
        image: Handle<Image>,
        layout: Handle<TextureAtlasLayout>,
        frames: usize,
        fps: f32,
        size: Vec2,
    },
}

/// One kind of Particle. Ranges are `(least, most)`; lengths are px, times seconds.
#[derive(Asset, TypePath, Clone, Debug)]
pub struct Puff {
    pub picture: Picture,
    /// How many one Spray makes.
    pub count: (u32, u32),
    /// How far along the Spray's direction each starts.
    pub start: (f32, f32),
    pub speed: (f32, f32),
    /// Radians either side of the direction.
    pub spread: f32,
    /// The share of its speed kept each sixtieth of a second.
    pub drag: f32,
    /// Speed gained down the screen each second; negative rises.
    pub gravity: f32,
    /// It flies this long, then lies where it is.
    pub fly_secs: f32,
    /// It lasts this long in all, fading over the last `fade_secs`.
    pub secs: f32,
    pub fade_secs: f32,
    /// No more than this many live at once; a Spray past it makes fewer.
    pub cap: usize,
    pub z: f32,
}

/// Make one Spray of `puff` at `at`, thrown along `dir`.
#[derive(Message, Clone, Debug)]
pub struct Spray {
    pub puff: Handle<Puff>,
    pub at: Vec2,
    pub dir: Vec2,
    pub seed: u64,
}

#[derive(Component, Clone, Debug)]
pub struct Particle {
    puff: AssetId<Puff>,
    vel: Vec2,
    age: f32,
    drag: f32,
    gravity: f32,
    fly_secs: f32,
    flicker: Option<Flicker>,
}

/// A sheet's frames, played round from the one this Particle started on.
#[derive(Clone, Copy, Debug)]
struct Flicker {
    frames: usize,
    fps: f32,
    first: usize,
}

/// The Particle systems, for a game to order its own around.
#[derive(SystemSet, Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ParticleSet;

/// A number from `lo` up to `hi`, the same for the same `rng`.
pub fn between(rng: &mut Pcg32, (lo, hi): (f32, f32)) -> f32 {
    lo + (hi - lo) * (rng.next_u32() >> 8) as f32 / (1u32 << 24) as f32
}

/// One Particle of `puff`, drawn from `rng` in a fixed order.
fn particle(puff: &Puff, id: AssetId<Puff>, spray: &Spray, rng: &mut Pcg32) -> impl Bundle {
    let dir = spray.dir.normalize_or_zero();
    let at = spray.at + dir * between(rng, puff.start);
    let fan = Vec2::from_angle(between(rng, (-puff.spread, puff.spread)));
    let vel = fan.rotate(dir) * between(rng, puff.speed);
    let (sprite, flicker) = match &puff.picture {
        Picture::Square { color, px } => {
            let size = Some(Vec2::splat(*px));
            let sprite = Sprite {
                color: *color,
                custom_size: size,
                ..default()
            };
            (sprite, None)
        }
        Picture::Sheet {
            image,
            layout,
            frames,
            fps,
            size,
        } => {
            let index = rng.below(*frames as u32) as usize;
            let atlas = TextureAtlas {
                layout: layout.clone(),
                index,
            };
            let sprite = Sprite {
                custom_size: Some(*size),
                ..Sprite::from_atlas_image(image.clone(), atlas)
            };
            let flicker = Flicker {
                frames: *frames,
                fps: *fps,
                first: index,
            };
            (sprite, Some(flicker))
        }
    };
    let particle = Particle {
        puff: id,
        vel,
        age: 0.0,
        drag: puff.drag,
        gravity: puff.gravity,
        fly_secs: puff.fly_secs,
        flicker,
    };
    let lying = Transform::from_translation(at.extend(puff.z));
    (
        particle,
        Linger::new(puff.secs, puff.fade_secs),
        sprite,
        lying,
    )
}

pub fn spray(
    mut commands: Commands,
    mut sprays: MessageReader<Spray>,
    puffs: Res<Assets<Puff>>,
    live: Query<&Particle>,
) {
    let mut made: Vec<(AssetId<Puff>, usize)> = Vec::new();
    for spray in sprays.read() {
        let id = spray.puff.id();
        let Some(puff) = puffs.get(id) else {
            continue;
        };
        let mut rng = Pcg32::new(spray.seed, STREAM);
        let count =
            (puff.count.0 + rng.below(puff.count.1.saturating_sub(puff.count.0) + 1)) as usize;
        let before = live.iter().filter(|p| p.puff == id).count()
            + made
                .iter()
                .filter(|m| m.0 == id)
                .map(|m| m.1)
                .sum::<usize>();
        let count = count.min(puff.cap.saturating_sub(before));
        for _ in 0..count {
            commands.spawn(particle(puff, id, spray, &mut rng));
        }
        made.push((id, count));
    }
}

/// A flying Particle slows and falls (down the screen is -y) until its flight is over.
pub fn fly(time: Res<Time>, mut particles: Query<(&mut Particle, &mut Transform)>) {
    let dt = time.delta_secs();
    for (mut particle, mut transform) in &mut particles {
        let flying = particle.age < particle.fly_secs;
        particle.age += dt;
        if !flying {
            continue;
        }
        transform.translation += (particle.vel * dt).extend(0.0);
        let kept = particle.drag.powf(dt * 60.0);
        particle.vel *= kept;
        particle.vel.y -= particle.gravity * dt;
    }
}

pub fn flicker(mut particles: Query<(&Particle, &mut Sprite)>) {
    for (particle, mut sprite) in &mut particles {
        let (Some(flicker), Some(atlas)) = (particle.flicker, sprite.texture_atlas.as_mut()) else {
            continue;
        };
        let played = (particle.age * flicker.fps) as usize;
        atlas.index = (flicker.first + played) % flicker.frames;
    }
}

/// Brings `LingerPlugin`. A new Particle first moves on the frame after its Spray.
pub struct ParticlePlugin;

impl Plugin for ParticlePlugin {
    fn build(&self, app: &mut App) {
        if !app.is_plugin_added::<LingerPlugin>() {
            app.add_plugins(LingerPlugin);
        }
        app.init_asset::<Puff>()
            .add_message::<Spray>()
            .add_systems(Update, (fly, flicker, spray).chain().in_set(ParticleSet))
            .inspect("particles", |w| {
                format!("live={}", inspect::count::<With<Particle>>(w))
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use std::time::Duration;

    fn puff(picture: Picture) -> Puff {
        Puff {
            picture,
            count: (8, 8),
            start: (0.0, 4.0),
            speed: (60.0, 120.0),
            spread: 0.5,
            drag: 1.0,
            gravity: 0.0,
            fly_secs: 0.2,
            secs: 5.0,
            fade_secs: 1.0,
            cap: 100,
            z: 0.0,
        }
    }

    fn square() -> Picture {
        Picture::Square {
            color: Color::NONE,
            px: 3.0,
        }
    }

    /// A world holding one Puff, ready to be sprayed.
    fn world(puff: Puff) -> (World, Handle<Puff>) {
        let mut world = World::new();
        let mut puffs = Assets::<Puff>::default();
        let handle = puffs.add(puff);
        world.insert_resource(puffs);
        world.init_resource::<Messages<Spray>>();
        (world, handle)
    }

    fn send(world: &mut World, puff: &Handle<Puff>, seed: u64) {
        let spray = Spray {
            puff: puff.clone(),
            at: Vec2::ZERO,
            dir: Vec2::X,
            seed,
        };
        world.resource_mut::<Messages<Spray>>().write(spray);
        world.run_system_once(super::spray).unwrap();
        // Each run reads from the start, so a Spray left here would be made twice.
        world.resource_mut::<Messages<Spray>>().clear();
    }

    fn frame(world: &mut World, secs: f32) {
        let mut time = Time::<()>::default();
        time.advance_by(Duration::from_secs_f32(secs));
        world.insert_resource(time);
        world.run_system_once(fly).unwrap();
        world.run_system_once(flicker).unwrap();
    }

    fn spots(world: &mut World) -> Vec<Vec3> {
        let mut q = world.query_filtered::<&Transform, With<Particle>>();
        let mut spots: Vec<Vec3> = q.iter(world).map(|t| t.translation).collect();
        spots.sort_by(|a, b| a.x.total_cmp(&b.x));
        spots
    }

    #[test]
    fn one_seed_sprays_one_way_and_another_seed_another() {
        let sprayed = |seed| {
            let (mut world, handle) = world(puff(square()));
            send(&mut world, &handle, seed);
            frame(&mut world, 0.1);
            spots(&mut world)
        };
        assert_eq!(sprayed(7).len(), 8);
        assert_eq!(sprayed(7), sprayed(7));
        assert_ne!(sprayed(7), sprayed(8));
    }

    #[test]
    fn a_spray_past_the_cap_makes_fewer() {
        let (mut world, handle) = world(Puff {
            cap: 10,
            ..puff(square())
        });
        send(&mut world, &handle, 1);
        send(&mut world, &handle, 2);
        assert_eq!(spots(&mut world).len(), 10);
    }

    #[test]
    fn two_sprays_in_one_frame_share_the_cap() {
        let (mut world, handle) = world(Puff {
            cap: 10,
            ..puff(square())
        });
        let spray = Spray {
            puff: handle.clone(),
            at: Vec2::ZERO,
            dir: Vec2::X,
            seed: 1,
        };
        world.resource_mut::<Messages<Spray>>().write(spray);
        send(&mut world, &handle, 2);
        assert_eq!(spots(&mut world).len(), 10);
    }

    #[test]
    fn it_flies_along_the_spray_then_lies_still() {
        let (mut world, handle) = world(Puff {
            spread: 0.0,
            ..puff(square())
        });
        send(&mut world, &handle, 1);
        let started = spots(&mut world);
        frame(&mut world, 0.1);
        frame(&mut world, 0.1);
        let landed = spots(&mut world);
        assert!(landed[0].x > started[0].x + 10.0, "flew along +x");
        assert_eq!(landed[0].y, 0.0, "and nowhere else");
        frame(&mut world, 0.1);
        assert_eq!(spots(&mut world), landed, "its flight is over");
    }

    #[test]
    fn a_sheet_plays_round_from_the_frame_it_started_on() {
        let sheet = Picture::Sheet {
            image: Handle::default(),
            layout: Handle::default(),
            frames: 5,
            fps: 10.0,
            size: Vec2::splat(8.0),
        };
        let (mut world, handle) = world(Puff {
            count: (1, 1),
            ..puff(sheet)
        });
        send(&mut world, &handle, 3);
        let shown = |world: &mut World| {
            let mut q = world.query::<&Sprite>();
            q.single(world)
                .unwrap()
                .texture_atlas
                .as_ref()
                .unwrap()
                .index
        };
        let first = shown(&mut world);
        frame(&mut world, 0.25);
        assert_eq!(shown(&mut world), (first + 2) % 5);
        frame(&mut world, 0.3);
        assert_eq!(shown(&mut world), (first + 5) % 5, "round again");
    }
}
