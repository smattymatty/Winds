//! Things left on screen for a while: a `Linger` stays, fades over the last of
//! its time, then is removed. Presentation only.

use crate::inspect::{self, InspectApp};
use bevy::prelude::*;

#[derive(Component, Clone, Copy, Debug, PartialEq)]
pub struct Linger {
    left: f32,
    fade: f32,
}

impl Linger {
    /// Stays `secs` in all, fading over the last `fade_secs` of them.
    pub fn new(secs: f32, fade_secs: f32) -> Self {
        Self {
            left: secs,
            fade: fade_secs,
        }
    }
}

pub fn run_lingers(
    time: Res<Time>,
    mut commands: Commands,
    mut lingering: Query<(Entity, &mut Linger, &mut Sprite)>,
) {
    for (entity, mut linger, mut sprite) in &mut lingering {
        linger.left -= time.delta_secs();
        if linger.left <= 0.0 {
            commands.entity(entity).despawn();
        } else {
            sprite.color.set_alpha((linger.left / linger.fade).min(1.0));
        }
    }
}

pub struct LingerPlugin;

impl Plugin for LingerPlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(Update, run_lingers)
            .inspect("lingers", |w| {
                format!("left={}", inspect::count::<With<Linger>>(w))
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::ecs::system::RunSystemOnce;
    use std::time::Duration;

    fn frame(world: &mut World, secs: f32) {
        let mut time = Time::<()>::default();
        time.advance_by(Duration::from_secs_f32(secs));
        world.insert_resource(time);
        world.run_system_once(run_lingers).unwrap();
    }

    fn alpha(world: &World, e: Entity) -> f32 {
        world.get::<Sprite>(e).unwrap().color.alpha()
    }

    #[test]
    fn it_stays_whole_fades_over_the_last_of_it_and_goes() {
        let mut world = World::new();
        let e = world.spawn((Linger::new(3.0, 2.0), Sprite::default())).id();
        frame(&mut world, 0.5);
        assert_eq!(alpha(&world, e), 1.0, "not fading yet");
        frame(&mut world, 1.5);
        assert!((alpha(&world, e) - 0.5).abs() < 1e-4, "half gone");
        frame(&mut world, 1.1);
        assert!(world.get_entity(e).is_err(), "removed");
    }
}
