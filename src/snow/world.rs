//! Snowballs and snowmen: rolling, throwing, colliding and stacking.

use super::flakes::Flakes;
use super::pile::Pile;

const GRAVITY: f32 = 1500.0;
const MIN_RADIUS: f32 = 7.0;
const MAX_RADIUS: f32 = 60.0;
const MAX_SPEED: f32 = 1800.0;
const MAX_BODIES: usize = 24;
/// How far stacked balls sink into each other.
const SUNK: f32 = 0.82;
/// Balls smaller than this do not make a snowman.
const HEAD_RADIUS: f32 = 10.0;

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

/// A snowball, or a snowman when it has more than one part.
#[derive(Clone, Debug)]
pub struct Body {
    /// Centre of the lowest ball.
    pub at: Point,
    vel: Point,
    /// Radii from bottom to top.
    pub parts: Vec<f32>,
    pub angle: f32,
    /// Seconds since the last ball was put on top.
    pub age: f32,
}

impl Body {
    pub fn is_snowman(&self) -> bool {
        self.parts.len() > 1
    }

    /// Centre and radius of every ball, from bottom to top.
    pub fn balls(&self) -> impl Iterator<Item = (Point, f32)> + '_ {
        let mut y = self.at.y;
        let mut below = None;
        self.parts.iter().map(move |&r| {
            if let Some(b) = below {
                y -= (b + r) * SUNK;
            }
            below = Some(r);
            (Point { x: self.at.x, y }, r)
        })
    }
}

struct Held {
    body: usize,
    /// From the pointer to the body's centre.
    offset: Point,
    pointer: Point,
}

pub struct World {
    pub width: f32,
    /// Where the ground is; the pile lies on it.
    pub floor: f32,
    pub pile: Pile,
    pub flakes: Flakes,
    bodies: Vec<Body>,
    held: Option<Held>,
}

impl World {
    pub fn new(width: f32, floor: f32, seed: u32) -> Self {
        Self {
            width,
            floor,
            pile: Pile::new(width),
            flakes: Flakes::new(width, floor, seed),
            bodies: Vec::new(),
            held: None,
        }
    }

    pub fn bodies(&self) -> &[Body] {
        &self.bodies
    }

    pub fn is_holding(&self) -> bool {
        self.held.is_some()
    }

    /// Whether anything besides falling snow is moving.
    pub fn is_lively(&self) -> bool {
        self.is_holding()
            || self
                .bodies
                .iter()
                .any(|b| b.vel.x.abs() + b.vel.y.abs() > 1.0 || b.is_snowman() && b.age < 1.0)
    }

    pub fn clear(&mut self) {
        self.pile = Pile::new(self.width);
        self.bodies.clear();
        self.held = None;
    }

    fn ground(&self, x: f32) -> f32 {
        self.floor - self.pile.height(x)
    }

    /// Picks up the body under `p`, or starts a new ball in the snow. Returns whether
    /// anything is held now.
    pub fn press(&mut self, p: Point) -> bool {
        let hit = self.bodies.iter().rposition(|b| b.balls().any(|(c, r)| distance(c, p) <= r + 3.0));
        let (body, offset) = if let Some(i) = hit {
            let at = self.bodies[i].at;
            (i, Point { x: at.x - p.x, y: at.y - p.y })
        } else {
            if self.pile.height(p.x) < 2.0 || p.y < self.ground(p.x) - 6.0 || p.y > self.floor {
                return false;
            }
            if self.bodies.len() >= MAX_BODIES {
                self.melt_one();
            }
            let at = Point { x: p.x, y: self.ground(p.x) - MIN_RADIUS };
            self.add_ball(at, MIN_RADIUS);
            (self.bodies.len() - 1, Point::default())
        };
        self.bodies[body].vel = Point::default();
        self.held = Some(Held { body, offset, pointer: p });
        true
    }

    pub fn add_ball(&mut self, at: Point, radius: f32) {
        let vel = Point::default();
        self.bodies.push(Body { at, vel, parts: vec![radius], angle: 0.0, age: 0.0 });
    }

    /// The smallest ball goes back to the ground; snowmen stay as long as possible.
    fn melt_one(&mut self) {
        let size = |b: &Body| (b.parts.len(), b.parts[0]);
        let least = (0..self.bodies.len())
            .min_by(|&a, &b| size(&self.bodies[a]).partial_cmp(&size(&self.bodies[b])).unwrap());
        if let Some(i) = least {
            let old = self.bodies.remove(i);
            for r in old.parts {
                self.pile.deposit(old.at.x, r * r);
            }
        }
    }

    pub fn drag(&mut self, p: Point) {
        if let Some(h) = &mut self.held {
            h.pointer = p;
        }
    }

    /// Lets go; the body keeps the speed of the hand.
    pub fn release(&mut self) {
        self.held = None;
    }

    pub fn step(&mut self, dt: f32) {
        self.flakes.step(dt, self.width, self.floor, &mut self.pile);
        self.pile.relax();
        self.follow_hand(dt);
        for i in 0..self.bodies.len() {
            self.bodies[i].age += dt;
            if self.held.as_ref().is_none_or(|h| h.body != i) {
                self.fall(i, dt);
            }
        }
        self.collide();
    }

    fn follow_hand(&mut self, dt: f32) {
        let Some(Held { body, offset, pointer }) = &self.held else { return };
        let (i, target) = (*body, Point { x: pointer.x + offset.x, y: pointer.y + offset.y });
        let r = self.bodies[i].parts[0];
        let x = target.x.clamp(r, (self.width - r).max(r));
        let y = target.y.min(self.ground(x) - r);
        let body = &mut self.bodies[i];
        let moved = Point { x: x - body.at.x, y: y - body.at.y };
        // Smoothed, so that one shaky sample does not decide the throw.
        let mix = 1.0 - (-dt * 18.0).exp();
        body.vel.x += ((moved.x / dt).clamp(-MAX_SPEED, MAX_SPEED) - body.vel.x) * mix;
        body.vel.y += ((moved.y / dt).clamp(-MAX_SPEED, MAX_SPEED) - body.vel.y) * mix;
        body.at = Point { x, y };
        if !body.is_snowman() {
            body.angle += moved.x / r;
            self.gather(i, moved.x.abs(), 0.6);
        }
    }

    /// A ball that rolls over snow picks some of it up.
    fn gather(&mut self, i: usize, way: f32, share: f32) {
        let Body { at, parts, .. } = &self.bodies[i];
        let (at, r) = (*at, parts[0]);
        if way < 0.01 || r >= MAX_RADIUS || at.y + r < self.ground(at.x) - 4.0 {
            return;
        }
        let area = self.pile.scoop(at.x, r * 0.8, way.min(200.0) * r * share);
        let grown = (r * r + area / std::f32::consts::PI).sqrt().min(MAX_RADIUS);
        self.bodies[i].parts[0] = grown;
        self.bodies[i].at.y -= grown - r;
    }

    fn fall(&mut self, i: usize, dt: f32) {
        let r = self.bodies[i].parts[0];
        let before = self.bodies[i].at.x;
        let b = &mut self.bodies[i];
        b.vel.y += GRAVITY * dt;
        b.at.x += b.vel.x * dt;
        b.at.y += b.vel.y * dt;
        let right = (self.width - r).max(r);
        if b.at.x < r || b.at.x > right {
            b.at.x = b.at.x.clamp(r, right);
            b.vel.x *= -0.4;
        }
        let x = b.at.x;
        let ground = self.ground(x);
        let slope = (self.ground(x + r * 0.7) - self.ground(x - r * 0.7)) / (r * 1.4);
        let b = &mut self.bodies[i];
        if b.at.y + r >= ground {
            b.at.y = ground - r;
            b.vel.y = if b.vel.y > 250.0 { -b.vel.y * 0.18 } else { 0.0 };
            // Snowmen stand; only balls roll downhill, and small slopes do not move them.
            let man = b.is_snowman();
            if !man && slope.abs() > 0.12 {
                b.vel.x += slope * GRAVITY * 0.4 * dt;
            }
            b.vel.x *= (-dt * if man { 9.0 } else { 1.6 }).exp();
            if b.vel.x.abs() < 4.0 {
                b.vel.x = 0.0;
            }
            if !man {
                let way = x - before;
                b.angle += way / r;
                self.gather(i, way.abs(), 0.15);
            }
        }
    }

    fn collide(&mut self) {
        let mut a = 0;
        while a < self.bodies.len() {
            let mut b = a + 1;
            while b < self.bodies.len() {
                if !self.stack(a, b) && !self.stack(b, a) {
                    self.push_apart(a, b);
                    b += 1;
                }
                // After stacking, `b` is a different body; look at it again.
            }
            a += 1;
        }
    }

    /// Puts `upper` on `lower` when it lands on its top. Returns whether it did, in which
    /// case the later of the two is gone.
    fn stack(&mut self, upper: usize, lower: usize) -> bool {
        if self.held.as_ref().is_some_and(|h| h.body == upper || h.body == lower) {
            return false;
        }
        let (u, l) = (&self.bodies[upper], &self.bodies[lower]);
        let (r, count) = (u.parts[0], u.parts.len() + l.parts.len());
        let Some((top, top_r)) = l.balls().last() else { return false };
        let fits = count <= 3 && u.parts.iter().chain(&l.parts).all(|&r| r >= HEAD_RADIUS);
        let lands = u.vel.y >= 0.0
            && u.at.y < top.y
            && (u.at.x - top.x).abs() < top_r.max(r) * 0.55
            && distance(u.at, top) <= (r + top_r) * 1.02;
        if !fits || !lands {
            return false;
        }
        let (low, bottom) = (l.at, l.parts[0]);
        let mut parts = [l.parts.as_slice(), &u.parts].concat();
        parts.sort_by(|a, b| b.total_cmp(a)); // the biggest ball carries the others
        let at = Point { x: low.x, y: low.y + bottom - parts[0] };
        let man = Body { at, vel: Point::default(), parts, angle: 0.0, age: 0.0 };
        let (keep, gone) = (upper.min(lower), upper.max(lower));
        self.bodies[keep] = man;
        self.bodies.remove(gone);
        if let Some(h) = &mut self.held
            && h.body > gone
        {
            h.body -= 1;
        }
        true
    }

    fn push_apart(&mut self, a: usize, b: usize) {
        let mut worst: Option<(f32, Point)> = None;
        for (ca, ra) in self.bodies[a].balls() {
            for (cb, rb) in self.bodies[b].balls() {
                let d = distance(ca, cb);
                let depth = ra + rb - d;
                if depth > 0.0 && worst.is_none_or(|w| depth > w.0) {
                    let n = if d > 0.01 {
                        Point { x: (cb.x - ca.x) / d, y: (cb.y - ca.y) / d }
                    } else {
                        Point { x: 1.0, y: 0.0 }
                    };
                    worst = Some((depth, n));
                }
            }
        }
        let Some((depth, n)) = worst else { return };
        let weight = |w: &Self, i: usize| {
            if w.held.as_ref().is_some_and(|h| h.body == i) {
                return 0.0; // the hand does not give way
            }
            1.0 / w.bodies[i].parts.iter().map(|r| r * r).sum::<f32>()
        };
        let (wa, wb) = (weight(self, a), weight(self, b));
        if wa + wb == 0.0 {
            return;
        }
        let (va, vb) = (self.bodies[a].vel, self.bodies[b].vel);
        let closing = (va.x - vb.x) * n.x + (va.y - vb.y) * n.y;
        let hit = closing.max(0.0) * 1.2 / (wa + wb);
        for (i, w, sign) in [(a, wa, -1.0), (b, wb, 1.0)] {
            let share = w / (wa + wb) * depth * sign;
            let body = &mut self.bodies[i];
            body.at.x += n.x * share;
            body.at.y += n.y * share;
            body.vel.x += n.x * hit * w * sign;
            body.vel.y += n.y * hit * w * sign;
        }
        for i in [a, b] {
            let (at, r) = (self.bodies[i].at, self.bodies[i].parts[0]);
            let x = at.x.clamp(r, (self.width - r).max(r));
            self.bodies[i].at = Point { x, y: at.y.min(self.ground(x) - r) };
        }
    }
}

fn distance(a: Point, b: Point) -> f32 {
    (a.x - b.x).hypot(a.y - b.y)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    /// Snow 40 pixels deep and a clear sky.
    fn world() -> World {
        let mut w = World::new(1000.0, 800.0, 1);
        w.flakes.all.clear();
        for x in 0..250 {
            w.pile.deposit(x as f32 * 4.0, 160.0);
        }
        w
    }

    fn ball(w: &mut World, x: f32, y: f32, r: f32) {
        w.add_ball(Point { x, y }, r);
    }

    fn run(w: &mut World, seconds: f32) {
        for _ in 0..(seconds / DT) as usize {
            w.step(DT);
        }
    }

    fn snow(w: &World) -> f32 {
        w.pile.heights().iter().sum()
    }

    #[test]
    fn dragging_through_snow_grows_a_ball_and_uses_up_snow() {
        let mut w = world();
        let before = snow(&w);
        assert!(w.press(Point { x: 200.0, y: 790.0 }));
        for i in 0..240 {
            w.drag(Point { x: 200.0 + i as f32 * 2.5, y: 790.0 });
            w.step(DT);
        }
        let r = w.bodies()[0].parts[0];
        assert!(r > 25.0 && r <= MAX_RADIUS, "{r}");
        assert!(snow(&w) < before - 100.0);
        assert!((w.bodies()[0].at.x - 797.5).abs() < 2.0, "it follows the pointer");
    }

    #[test]
    fn pressing_the_sky_or_bare_ground_does_nothing() {
        let mut w = world();
        assert!(!w.press(Point { x: 200.0, y: 300.0 }));
        w.clear();
        assert!(!w.press(Point { x: 200.0, y: 799.0 }));
        assert!(w.bodies().is_empty() && !w.is_holding());
    }

    #[test]
    fn a_thrown_ball_flies_then_comes_to_rest_on_the_snow() {
        let mut w = world();
        ball(&mut w, 200.0, 500.0, 20.0);
        assert!(w.press(Point { x: 205.0, y: 500.0 }));
        for i in 0..12 {
            w.drag(Point { x: 205.0 + i as f32 * 10.0, y: 500.0 - i as f32 * 5.0 });
            w.step(DT);
        }
        w.release();
        let (x, y) = (w.bodies()[0].at.x, w.bodies()[0].at.y);
        run(&mut w, 0.1);
        assert!(w.bodies()[0].at.x > x + 20.0 && w.bodies()[0].at.y < y, "it keeps flying");
        run(&mut w, 8.0);
        let b = &w.bodies()[0];
        assert!((b.at.y + b.parts[0] - w.ground(b.at.x)).abs() < 1.0, "it lies on the snow");
        assert!(b.vel.x.abs() < 5.0 && (b.parts[0]..=1000.0).contains(&b.at.x));
    }

    #[test]
    fn two_stacked_balls_make_a_snowman_and_a_third_makes_it_bigger() {
        let mut w = world();
        ball(&mut w, 500.0, 730.0, 30.0);
        run(&mut w, 0.5);
        ball(&mut w, 506.0, 600.0, 20.0);
        run(&mut w, 2.0);
        assert_eq!(w.bodies().len(), 1);
        assert!(w.bodies()[0].is_snowman());
        assert_eq!(w.bodies()[0].parts.len(), 2);

        ball(&mut w, 497.0, 500.0, 24.0);
        run(&mut w, 2.0);
        let parts = &w.bodies()[0].parts;
        assert_eq!((w.bodies().len(), parts.len()), (1, 3));
        assert!(parts.windows(2).all(|p| p[0] >= p[1]), "biggest at the bottom: {parts:?}");

        ball(&mut w, 500.0, 400.0, 15.0);
        run(&mut w, 3.0);
        assert_eq!(w.bodies().len(), 2, "a fourth ball rolls off");
    }

    #[test]
    fn balls_side_by_side_stay_balls() {
        let mut w = world();
        ball(&mut w, 480.0, 700.0, 25.0);
        ball(&mut w, 520.0, 700.0, 25.0);
        run(&mut w, 3.0);
        let b = w.bodies();
        assert_eq!(b.len(), 2);
        assert!(distance(b[0].at, b[1].at) >= 48.0, "{b:?}");
    }

    #[test]
    fn a_ball_in_the_hand_joins_only_after_letting_go() {
        let mut w = world();
        ball(&mut w, 500.0, 730.0, 30.0);
        ball(&mut w, 300.0, 730.0, 20.0);
        run(&mut w, 0.5);
        let at = w.bodies()[1].at;
        assert!(w.press(at));
        w.drag(Point { x: 500.0, y: 670.0 });
        run(&mut w, 1.0);
        assert_eq!(w.bodies().len(), 2);
        w.release();
        run(&mut w, 1.0);
        assert_eq!(w.bodies().len(), 1);
    }

    #[test]
    fn snowmen_can_be_carried() {
        let mut w = world();
        ball(&mut w, 500.0, 730.0, 30.0);
        w.bodies[0].parts.push(20.0);
        run(&mut w, 0.2);
        let (head, _) = w.bodies()[0].balls().last().unwrap();
        assert!(w.press(head));
        w.drag(Point { x: 700.0, y: head.y });
        run(&mut w, 0.1);
        w.release();
        run(&mut w, 2.0);
        assert!(w.bodies()[0].is_snowman() && w.bodies()[0].at.x > 650.0);
    }

    #[test]
    fn there_is_a_limit_and_snowmen_outlive_balls() {
        let mut w = world();
        ball(&mut w, 100.0, 730.0, 30.0);
        w.bodies[0].parts.push(20.0);
        for i in 0..60 {
            assert!(w.press(Point { x: 200.0 + i as f32 * 12.0, y: 795.0 }));
            w.release();
            w.step(DT);
        }
        assert!(w.bodies().len() <= MAX_BODIES);
        assert!(w.bodies().iter().any(Body::is_snowman));
    }

    #[test]
    fn a_long_pause_does_not_explode() {
        let mut w = world();
        ball(&mut w, 500.0, 100.0, 30.0);
        ball(&mut w, 500.0, 100.0, 30.0);
        w.step(0.1);
        run(&mut w, 5.0);
        for b in w.bodies() {
            assert!(b.at.x.is_finite() && (0.0..=1000.0).contains(&b.at.x) && b.at.y < 800.0);
        }
    }
}
