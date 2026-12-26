use super::*;
use crate::{
    damage::Footprint,
    layout::{Behaviour, NetworkWriter, Result, World},
    roles::Team,
};
use rapier3d::parry::shape::Shape;
use sl_core::Server;
use sl_plugin::api::{self, Player};

/// BreakableGlass.Network_isBroken, including late joiners.
#[derive(Default)]
pub(in crate::layout) struct Glass(pub bool);
impl Behaviour for Glass {
    fn serialize(&self, w: &mut NetworkWriter, initial: bool, dirty: u64) -> Result<()> {
        if !initial {
            w.write_u64(dirty);
        }
        if initial || dirty & 1 != 0 {
            w.write_bool(self.0);
        }
        Ok(())
    }
}

/// BreakableGlass, with its own and BreakableGlassChildCollider colliders.
pub(super) struct Window {
    view: (u32, usize),
    health: f32,
    protected: bool,
    /// Each collider with its IDestructible.CenterOfMass (the pivot).
    panes: Vec<(ColliderHandle, Vector<f32>)>,
    /// Scp079Recontainer._activatorGlass.
    activator: bool,
    last_attacker: Option<Footprint>,
}

/// BreakableGlass settings: Health, `_preventScpDamage`, collider centers with
/// pivots, and whether Scp079Recontainer references it.
pub(in crate::layout) type Config = (f32, bool, Vec<(Vec3, Vec3)>, bool);

/// An IDestructible glass collider found by a physics query.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Pane {
    pub window: usize,
    collider: ColliderHandle,
    /// IDestructible.CenterOfMass.
    pub center: Vector<f32>,
}

impl Scene {
    pub(in crate::layout) fn bind_window(&mut self, view: (u32, usize), room: Pose, config: &Config) {
        let mut panes = Vec::new();
        for (center, pivot) in &config.2 {
            let at = room * Point::from(*center);
            // Imported mesh pivots can lie outside the pane's bounds.
            for (h, c) in self.colliders.iter() {
                if c.user_data & GLASS != 0
                    && (c.translation() - at.coords).norm_squared() < 0.000025
                {
                    panes.push((h, (room * Point::from(*pivot)).coords));
                }
            }
        }
        self.windows.push(Window {
            view,
            health: config.0,
            protected: config.1,
            panes,
            activator: config.3,
            last_attacker: None,
        });
    }

    pub(crate) fn window_count(&self) -> usize {
        self.windows.len()
    }
    pub(crate) fn window_center(&self, index: usize) -> [f32; 3] {
        let window = &self.windows[index];
        match window.panes.first() {
            Some((h, _)) => (*self.colliders[*h].translation()).into(),
            None => [0.; 3],
        }
    }
    /// The BreakableGlass (or child) component on a collider.
    pub(crate) fn window_of(&self, collider: ColliderHandle) -> Option<usize> {
        self.panes().find(|(pane, _)| pane.collider == collider).map(|(pane, _)| pane.window)
    }

    fn panes(&self) -> impl Iterator<Item = (Pane, &Collider)> {
        self.windows.iter().enumerate().filter(|(_, w)| w.health > 0.).flat_map(move |(window, w)| {
            w.panes.iter().map(move |&(collider, center)| {
                (Pane { window, collider, center }, &self.colliders[collider])
            })
        })
    }

    /// Physics.Raycast against the Glass layer alone.
    pub(crate) fn raycast_glass(&self, ray: Ray, max: f32) -> Option<(usize, f32)> {
        let mut hit = None;
        let mut nearest = max;
        for (pane, c) in self.panes() {
            if let Some(t) = c.shape().cast_ray(c.position(), &ray, nearest, true) {
                nearest = t;
                hit = Some((pane.window, t));
            }
        }
        hit
    }

    /// The nearest glass on a hitscan ray that no other obstacle hides.
    #[cfg(test)]
    pub(crate) fn window_hit(&self, ray: Ray, max: f32) -> Option<(usize, f32)> {
        self.raycast_glass(ray, max).filter(|(_, nearest)| {
            !self.obstructed(
                ray.origin.coords.into(),
                ray.point_at((nearest - 0.001).max(0.)).coords.into(),
                HITREG,
            )
        })
    }

    /// Physics.Overlap against the Glass layer.
    pub(crate) fn overlap_glass(&self, at: &Pose, shape: &dyn Shape) -> Vec<Pane> {
        self.panes()
            .filter(|(_, c)| {
                rapier3d::parry::query::intersection_test(at, shape, c.position(), c.shape())
                    .unwrap_or(false)
            })
            .map(|(pane, _)| pane)
            .collect()
    }
    pub(crate) fn glass_in_sphere(&self, center: Vector<f32>, radius: f32) -> Vec<Pane> {
        self.overlap_glass(&center.into(), &Ball::new(radius))
    }

    /// Physics.SphereCastNonAlloc against the Glass layer.
    pub(crate) fn sphere_cast_glass(
        &self,
        origin: Vector<f32>,
        dir: Vector<f32>,
        radius: f32,
        max: f32,
    ) -> Vec<(f32, Pane)> {
        let options = ShapeCastOptions { max_time_of_impact: max, ..Default::default() };
        self.panes()
            .filter_map(|(pane, c)| {
                let (at, ball) = (origin.into(), Ball::new(radius));
                let still = Vector::zeros();
                let hit = cast_shapes(&at, &dir, &ball, c.position(), &still, c.shape(), options);
                Some((hit.ok().flatten()?.time_of_impact, pane))
            })
            .collect()
    }

    /// Whether Physics.Linecast from `from` to the pane's CenterOfMass hits
    /// nothing, or the pane itself first.
    pub(crate) fn pane_visible(&self, from: Vector<f32>, pane: &Pane) -> bool {
        let c = &self.colliders[pane.collider];
        let ray = Ray::new(from.into(), pane.center - from);
        let own = (!c.shape().contains_point(c.position(), &ray.origin))
            .then(|| c.shape().cast_ray(c.position(), &ray, 1., true))
            .flatten();
        let end = ray.point_at(own.map_or(1., |t| (t - 0.001).max(0.)));
        !self.obstructed(from.into(), end.coords.into(), ATTACK)
    }
}

impl World {
    /// BreakableGlass.Damage. `None` stands for a handler without attacker.
    pub(crate) fn damage_window(&mut self, srv: &mut Server, index: usize, damage: f32, attacker: Option<&Footprint>) -> bool {
        let scene = &mut self.layout.scene;
        let window = &mut scene.windows[index];
        if window.health <= 0. {
            return false;
        }
        if let Some(attacker) = attacker {
            // CheckDamagePerms.
            if window.protected && matches!(attacker.role.team(), Team::Scps) {
                return false;
            }
        }
        let (player, pane) = (attacker.and_then(|a| a.hub).map(Player), api::Window(index as u32));
        let Some(asked) = ask!(self, srv, WindowDamaging { player, window: pane, amount: damage }) else {
            return false;
        };
        let amount = asked.amount;
        let scene = &mut self.layout.scene;
        let window = &mut scene.windows[index];
        if let Some(attacker) = attacker {
            window.last_attacker = Some(attacker.clone());
        }
        window.health -= amount;
        if window.health <= 0. {
            for &(h, _) in &window.panes {
                scene.queries.evict(h);
                scene.colliders[h].user_data |= OPEN;
            }
            let (net, component) = window.view;
            self.edit::<Glass>(net, component, 1).0 = true;
        }
        tell!(self, srv, WindowDamaged { player, window: pane, amount });
        true
    }

    /// `window.Damage(window.Health, ...)` for every overlapped collider.
    pub(crate) fn shatter_windows(&mut self, srv: &mut Server, panes: Vec<Pane>, attacker: &Footprint) {
        for pane in panes {
            self.damage_window(srv, pane.window, self.window_health(pane.window), Some(attacker));
        }
    }
    pub(crate) fn window_health(&self, index: usize) -> f32 {
        self.layout.scene.windows[index].health
    }
    pub(crate) fn window_net(&self, index: usize) -> u32 {
        self.layout.scene.windows[index].view.0
    }

    /// `_activatorGlass` of the Scp079Recontainer: IsBroken and LastAttacker.
    pub(in crate::layout) fn activator_glass(&self) -> (bool, Option<Footprint>) {
        let glass = self.layout.scene.windows.iter().find(|w| w.activator);
        glass.map_or((false, None), |w| (w.health <= 0., w.last_attacker.clone()))
    }
}

#[cfg(test)]
impl World {
    pub(in crate::layout) fn activator_index(&self) -> usize {
        self.layout.scene.windows.iter().position(|w| w.activator).unwrap()
    }
    /// An intact vertical window with a clear half meter in front of it: its
    /// index, a point half a meter away and the horizontal direction to it.
    pub(crate) fn exposed_window(&self) -> (usize, Vector<f32>, Vector<f32>) {
        let scene = &self.layout.scene;
        let mut windows = scene.panes().filter_map(|(pane, c)| {
            let half = c.shape().as_cuboid()?.half_extents;
            let dir = c.rotation() * Vector::ith(half.imin(), 1.);
            let from = pane.center - dir * 0.5;
            let hit = scene.window_hit(Ray::new(from.into(), dir), 1.)?.0 == pane.window;
            let clear = !scene.obstructed((from - dir).into(), from.into(), HITREG);
            (hit && clear && dir.y.abs() < 1e-3 && scene.windows[pane.window].health < 30.)
                .then_some((pane.window, from, dir))
        });
        windows.next().unwrap()
    }
}

#[cfg(test)]
#[tokio::test]
async fn window_damage_updates_sync_and_collision() {
    let mut lobby = crate::test_support::Lobby::new(1, Default::default()).await;
    let world = &mut lobby.world;
    world.generate_layout(&mut lobby.server, 1);
    let scene = &world.layout.scene;
    assert!(!scene.windows.is_empty());
    for w in &scene.windows {
        assert!(!w.panes.is_empty(), "unbound window {:?}", w.view);
    }
    let (index, ray) = scene
        .windows
        .iter()
        .enumerate()
        .find_map(|(i, window)| {
            let c = &scene.colliders[window.panes[0].0];
            let half = c.shape().as_cuboid()?.half_extents;
            let dir = c.rotation() * Vector::ith(half.imin(), 1.);
            let ray = Ray::new((c.translation() - dir * 0.5).into(), dir);
            (scene.window_hit(ray, 1.)?.0 == i && !window.protected).then_some((i, ray))
        })
        .unwrap();
    let window = &scene.windows[index];
    let (net, component) = window.view;
    let h = window.panes[0].0;
    let hp = window.health;
    assert!(world.damage_window(&mut lobby.server, index, hp / 2., None));
    assert!(!world.get::<Glass>(net, component).unwrap().0);
    assert!(world.damage_window(&mut lobby.server, index, hp / 2., None));
    assert!(world.get::<Glass>(net, component).unwrap().0);
    assert!(world.layout.scene.window_hit(ray, 1.).is_none());
    assert_ne!(world.layout.scene.colliders[h].user_data & OPEN, 0);
}
