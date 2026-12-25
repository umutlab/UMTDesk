//! Snowballs and snowmen: rolling, throwing, colliding, stacking and falling apart, on the
//! ground and on the ledges that windows make.

use super::flakes::{Flakes, LANDED, Rng};
use super::ledges::Edge;
use super::pile::{CELL, Pile};

const GRAVITY: f32 = 1500.0;
const MIN_RADIUS: f32 = 7.0;
const MAX_RADIUS: f32 = 60.0;
const MAX_SPEED: f32 = 1800.0;
const MAX_BODIES: usize = 24;
/// How far stacked balls sink into each other.
const SUNK: f32 = 0.82;
/// Balls smaller than this do not make a snowman.
const HEAD_RADIUS: f32 = 10.0;
/// A ball that hits something faster than this falls apart. That is a fall of 150 pixels.
const BURST: f32 = 670.0;
const MAX_CRUMBS: usize = 400;
/// Seconds that a lost nose or arm stays on the ground.
pub const LITTER: f32 = 5.0;
/// Depth of the snow on windows and on text boxes.
const WINDOW_SNOW: f32 = 13.0;
const FIELD_SNOW: f32 = 10.0;
/// A ledge moving faster than this, in pixels per second, starts to lose its snow.
const SHAKE: f32 = 250.0;
/// Bodies slide off a ledge that is pulled away faster than this.
const PULLED_AWAY: f32 = 1400.0;
/// Farther away than the head is wide, so that it turns gently.
const LOOK_DISTANCE: f32 = 260.0;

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
    /// How flat a landing has pressed it, 0 to about 0.2.
    pub squash: f32,
    /// Where the head looks: to the right and down, in radians.
    pub look: Point,
    /// Which of the outlines it has.
    pub shape: usize,
    /// The ledge it lies on.
    on: Option<isize>,
    /// Lies on the ground, behind all windows.
    grounded: bool,
}

impl Body {
    fn new(at: Point, parts: Vec<f32>, shape: usize) -> Self {
        let zero = Point::default();
        Self {
            at,
            vel: zero,
            parts,
            angle: 0.0,
            age: 0.0,
            squash: 0.0,
            look: zero,
            shape,
            on: None,
            grounded: false,
        }
    }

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stuff {
    Snow,
    Coal,
    Carrot,
    Twig,
    Scarf,
}

/// A piece of a ball or snowman that fell apart, or of snow that lost its hold.
#[derive(Clone, Debug)]
pub struct Crumb {
    pub at: Point,
    vel: Point,
    pub r: f32,
    pub angle: f32,
    pub stuff: Stuff,
    /// Seconds since it came to rest. Snow becomes part of the pile instead.
    pub rest: Option<f32>,
}

/// Snow on a window or a text box.
pub struct Ledge {
    pub id: isize,
    pub left: f32,
    pub top: f32,
    pub width: f32,
    pub field: bool,
    pub open: Vec<(f32, f32)>,
    pub pile: Pile,
}

impl Ledge {
    /// With its snow, or bare.
    fn new(edge: &Edge, pile: Option<Pile>) -> Self {
        let width = edge.right - edge.left;
        let Edge { id, left, top, field, ref open, .. } = *edge;
        let depth = if field { FIELD_SNOW } else { WINDOW_SNOW };
        let pile = pile.unwrap_or_else(|| Pile::on_ledge(width, depth));
        Self { id, left, top, width, field, open: open.clone(), pile }
    }

    /// The top of the snow at `x`, where nothing covers it.
    fn surface(&self, x: f32) -> Option<f32> {
        let open = self.open.iter().any(|o| (o.0..=o.1).contains(&x));
        open.then(|| self.top - self.pile.height(x - self.left))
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
    crumbs: Vec<Crumb>,
    ledges: Vec<Ledge>,
    held: Option<Held>,
    turning: bool,
    rng: Rng,
}

impl World {
    pub fn new(width: f32, floor: f32, seed: u32) -> Self {
        Self {
            width,
            floor,
            pile: Pile::new(width),
            flakes: Flakes::new(width, floor, seed),
            bodies: Vec::new(),
            crumbs: Vec::new(),
            ledges: Vec::new(),
            held: None,
            turning: false,
            rng: Rng::new(seed ^ 0x5EED),
        }
    }

    pub fn bodies(&self) -> &[Body] {
        &self.bodies
    }

    pub fn set_floor(&mut self, floor: f32) {
        self.floor = floor;
    }

    pub fn crumbs(&self) -> &[Crumb] {
        &self.crumbs
    }

    pub fn ledges(&self) -> &[Ledge] {
        &self.ledges
    }

    /// Whether a body lies on the ground and so belongs behind all windows.
    pub fn is_behind(&self, i: usize) -> bool {
        self.bodies[i].grounded && self.held.as_ref().is_none_or(|h| h.body != i)
    }

    pub fn is_holding(&self) -> bool {
        self.held.is_some()
    }

    /// Whether anything besides falling snow is moving.
    pub fn is_lively(&self) -> bool {
        self.is_holding()
            || self.crumbs.iter().any(|c| c.rest.is_none())
            || self.bodies.iter().any(|b| {
                b.vel.x.abs() + b.vel.y.abs() > 1.0 || b.squash > 0.01 || b.is_snowman() && b.age < 1.0
            })
    }

    /// Whether a snowman turns its head.
    pub fn is_turning(&self) -> bool {
        self.turning
    }

    pub fn clear(&mut self) {
        self.pile = Pile::new(self.width);
        for l in &mut self.ledges {
            l.pile = Pile::on_ledge(l.width, if l.field { FIELD_SNOW } else { WINDOW_SNOW });
        }
        self.bodies.clear();
        self.crumbs.clear();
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
        let shape = (self.rng.unit() * 3.0) as usize;
        self.bodies.push(Body::new(at, vec![radius], shape));
    }

    /// The smallest ball goes back to the ground; snowmen stay as long as possible.
    fn melt_one(&mut self) {
        let size = |b: &Body| (b.parts.len(), b.parts[0]);
        let least = (0..self.bodies.len())
            .min_by(|&a, &b| size(&self.bodies[a]).partial_cmp(&size(&self.bodies[b])).unwrap());
        if let Some(i) = least {
            let old = self.remove(i);
            for r in old.parts {
                self.pile.heap(old.at.x, r * 5.0, r * r);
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

    /// `pointer` is where the snowmen look, if it is known.
    pub fn step(&mut self, dt: f32, pointer: Option<Point>) {
        self.snow(dt);
        self.pile.relax();
        self.pile.melt();
        for l in &mut self.ledges {
            l.pile.relax();
            l.pile.melt();
        }
        self.follow_hand(dt);
        let mut i = 0;
        while i < self.bodies.len() {
            let body = &mut self.bodies[i];
            body.age += dt;
            body.squash *= (-dt * 9.0).exp();
            if self.held.as_ref().is_none_or(|h| h.body != i) && self.fall(i, dt) {
                self.burst(i);
            } else {
                i += 1;
            }
        }
        self.collide();
        self.scatter(dt);
        self.look(dt, pointer);
    }

    fn snow(&mut self, dt: f32) {
        let Self { flakes, pile, ledges, width, floor, .. } = self;
        flakes.step(dt, *width, |f, before| {
            // Some pass in front of windows, or no snow would ever reach a text box.
            for l in ledges.iter_mut() {
                // Different ones for each ledge, so that a window below another gets its share.
                let chance =
                    (f.depth + (l.id as u32).wrapping_mul(2_654_435_769) as f32 / u32::MAX as f32).fract();
                if chance > if l.field { 0.95 } else { 0.45 } {
                    continue;
                }
                if let Some(y) = l.surface(f.x)
                    && before <= y
                    && f.y > y
                {
                    // More for each, because only about half of the flakes land here.
                    l.pile.snow(f.x - l.left, LANDED.0, LANDED.1 * 2.0);
                    return true;
                }
            }
            let down = f.y > *floor - pile.height(f.x);
            if down {
                pile.snow(f.x, LANDED.0, LANDED.1);
            }
            down
        });
    }

    /// What a thing with its lowest point at `bottom` would land on at `x`: how high that
    /// is, and the ledge if it is one. Ledges hold only what comes from above.
    /// The ledge it is `on` already keeps it, also when a heap falls next to it.
    fn support(&self, x: f32, bottom: f32, on: Option<isize>) -> (f32, Option<isize>) {
        const TOLERANCE: f32 = 6.0;
        let ledges = self.ledges.iter().filter_map(|l| Some((l.surface(x)?, Some(l.id))));
        ledges
            .filter(|(y, id)| bottom <= y + TOLERANCE || on.is_some() && *id == on)
            .min_by(|a, b| a.0.total_cmp(&b.0))
            .filter(|(y, _)| *y < self.ground(x))
            .unwrap_or((self.ground(x), None))
    }

    /// The snow of a ledge or of the ground, and where it starts.
    fn pile_on(&mut self, on: Option<isize>) -> (&mut Pile, f32) {
        match self.ledges.iter().position(|l| Some(l.id) == on) {
            Some(i) => {
                let l = &mut self.ledges[i];
                (&mut l.pile, l.left)
            }
            None => (&mut self.pile, 0.0),
        }
    }

    /// Takes over where the ledges are now. Snow and bodies move along with their ledge.
    pub fn set_edges(&mut self, edges: &[Edge], dt: f32) {
        let old = std::mem::take(&mut self.ledges);
        let (kept, gone): (Vec<_>, Vec<_>) =
            old.into_iter().partition(|l| edges.iter().any(|e| e.id == l.id));
        for l in gone {
            self.drop_snow(&l);
        }
        let mut kept: Vec<_> = kept.into_iter().map(Some).collect();
        for edge in edges {
            let old = kept.iter_mut().find(|l| l.as_ref().is_some_and(|l| l.id == edge.id));
            let Some(old) = old.and_then(Option::take) else {
                self.ledges.push(Ledge::new(edge, None));
                continue;
            };
            let (dx, dy) = (edge.left - old.left, edge.top - old.top);
            let new = if (edge.right - edge.left - old.width).abs() < 0.5 {
                let mut new = Ledge::new(edge, Some(old.pile));
                self.carry(&mut new, Point { x: dx, y: dy }, dt);
                new
            } else {
                // Resized. Pulling at the left end leaves the snow where it is.
                let mut new = Ledge::new(edge, None);
                let right_moved = (edge.right - old.left - old.width).abs();
                let shift = if right_moved < dx.abs() { -dx } else { 0.0 };
                new.pile.inherit(&old.pile, shift);
                let along = if shift == 0.0 { dx } else { 0.0 };
                for b in self.bodies.iter_mut().filter(|b| b.on == Some(new.id)) {
                    b.at.x += along;
                    b.at.y += dy;
                }
                new
            };
            self.ledges.push(new);
        }
    }

    /// The body falls apart into crumbs, which leave a heap where they land.
    fn burst(&mut self, i: usize) {
        let old = self.remove(i);
        let speed = old.vel.x.hypot(old.vel.y);
        for (at, r) in old.balls() {
            let area = std::f32::consts::PI * r * r;
            let count = (r * 0.9).clamp(8.0, 30.0);
            // A part falls straight down and is there at once.
            let (_, on) = self.support(at.x, at.y, old.on);
            let (pile, left) = self.pile_on(on);
            pile.heap(at.x - left, r * 4.0, area * 0.3);
            for _ in 0..count as usize {
                let turn = self.rng.range(0.0, std::f32::consts::TAU);
                let out = r * self.rng.unit().sqrt() * 0.9;
                let from = Point { x: at.x + turn.cos() * out, y: at.y + turn.sin() * out };
                // Outwards and up, and a little on the way it was going.
                let push = speed * self.rng.range(0.08, 0.42);
                let vel =
                    Point { x: turn.cos() * push + old.vel.x * 0.35, y: -push * self.rng.range(0.25, 0.95) };
                let size = (0.15 + self.rng.unit().powi(2) * 2.55) * area * 0.7 / count;
                self.crumb(from, vel, (size / std::f32::consts::PI).sqrt(), Stuff::Snow);
            }
        }
        if let [.., torso, head] = old.balls().collect::<Vec<_>>()[..] {
            let scarf = old.parts.len() > 2;
            let things = [
                (Stuff::Coal, head, -0.3),
                (Stuff::Coal, head, 0.3),
                (Stuff::Carrot, head, 0.1),
                (Stuff::Twig, torso, -1.0),
                (Stuff::Twig, torso, 1.0),
                (Stuff::Scarf, torso, 0.0),
            ];
            for (stuff, (c, r), side) in things.into_iter().take(if scarf { 6 } else { 5 }) {
                let push = speed * 0.25;
                let vel = Point { x: side * push + old.vel.x * 0.3, y: -push * self.rng.range(0.8, 1.6) };
                self.crumbs.push(Crumb {
                    at: Point { x: c.x + side * r, y: c.y },
                    vel,
                    r: head.1,
                    angle: 0.0,
                    stuff,
                    rest: None,
                });
            }
        }
    }

    fn crumb(&mut self, at: Point, vel: Point, r: f32, stuff: Stuff) {
        if self.crumbs.len() < MAX_CRUMBS {
            self.crumbs.push(Crumb { at, vel, r, angle: 0.0, stuff, rest: None });
        } else {
            let (_, on) = self.support(at.x, at.y, None);
            let (pile, left) = self.pile_on(on);
            pile.heap(at.x - left, r * 5.0 + 8.0, r * r * 3.0);
        }
    }

    /// The window is gone and its snow falls down.
    fn drop_snow(&mut self, l: &Ledge) {
        const WIDE: usize = 4;
        for (i, cells) in l.pile.heights().chunks(WIDE).enumerate() {
            let (x, height) =
                (l.left + (i * WIDE + 2) as f32 * CELL, cells.iter().sum::<f32>() / WIDE as f32);
            if height < 0.5 || !(0.0..=self.width).contains(&x) {
                continue;
            }
            let vel = Point { x: self.rng.range(-40.0, 40.0), y: self.rng.range(-30.0, 60.0) };
            let r = (height * WIDE as f32 * CELL / std::f32::consts::PI).sqrt();
            self.crumb(Point { x, y: l.top - height / 2.0 }, vel, r, Stuff::Snow);
        }
    }

    /// The window moved by `way`. What lies on it comes along, unless that was too fast.
    fn carry(&mut self, l: &mut Ledge, way: Point, dt: f32) {
        let speed = Point { x: way.x / dt, y: way.y / dt };
        let fast = speed.x.hypot(speed.y);
        for b in self.bodies.iter_mut().filter(|b| b.on == Some(l.id)) {
            if fast < PULLED_AWAY {
                b.at = Point { x: b.at.x + way.x, y: b.at.y + way.y };
            } else {
                b.on = None;
                b.vel = Point { x: speed.x * 0.15, y: 0.0 };
            }
        }
        if fast < SHAKE {
            return;
        }
        for _ in 0..((fast - SHAKE) / 300.0).ceil().min(8.0) as usize {
            let x = self.rng.range(0.0, l.width);
            let area = l.pile.scoop(x, 12.0, 60.0);
            if area > 6.0 {
                let vel = Point { x: -speed.x * 0.06 + self.rng.range(-60.0, 60.0), y: -40.0 };
                let at = Point { x: l.left + x, y: l.top - l.pile.height(x) - 3.0 };
                self.crumb(at, vel, (area / std::f32::consts::PI).sqrt(), Stuff::Snow);
            }
        }
    }

    /// Moves the crumbs. Snow that lands becomes part of what it lands on.
    fn scatter(&mut self, dt: f32) {
        let mut crumbs = std::mem::take(&mut self.crumbs);
        crumbs.retain_mut(|c| {
            if let Some(rest) = &mut c.rest {
                *rest += dt;
                return *rest < LITTER;
            }
            let before = c.at.y;
            c.vel.y += GRAVITY * dt;
            // Small pieces are light, and the air slows them.
            let drag = (-dt * 4.0 / c.r.max(1.0)).exp();
            c.vel = Point { x: c.vel.x * drag, y: c.vel.y * drag };
            c.at.x += c.vel.x * dt;
            c.at.y += c.vel.y * dt;
            c.angle += c.vel.x * dt * 0.05;
            if !(0.0..=self.width).contains(&c.at.x) {
                c.at.x = c.at.x.clamp(0.0, self.width);
                c.vel.x *= -0.3;
            }
            let (ground, on) = self.support(c.at.x, before, None);
            if c.at.y < ground {
                return true;
            }
            if c.stuff == Stuff::Snow {
                let (pile, left) = self.pile_on(on);
                pile.heap(c.at.x - left, c.r * 5.0 + 8.0, std::f32::consts::PI * c.r * c.r);
                return false;
            }
            c.at.y = ground;
            c.rest = Some(0.0);
            true
        });
        crumbs.append(&mut self.crumbs);
        self.crumbs = crumbs;
    }

    /// Turns the heads towards the pointer.
    fn look(&mut self, dt: f32, pointer: Option<Point>) {
        self.turning = false;
        let ease = 1.0 - (-dt * 7.0).exp();
        for b in self.bodies.iter_mut().filter(|b| b.is_snowman()) {
            let Some((head, _)) = b.balls().last() else { continue };
            let aim = pointer.map_or(Point::default(), |p| Point {
                x: (p.x - head.x).atan2(LOOK_DISTANCE),
                y: (p.y - head.y).atan2(LOOK_DISTANCE).clamp(-0.6, 0.45),
            });
            let (dx, dy) = (aim.x - b.look.x, aim.y - b.look.y);
            if dx.abs() + dy.abs() > 0.01 {
                self.turning = true;
                b.look = Point { x: b.look.x + dx * ease, y: b.look.y + dy * ease };
            }
        }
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
        body.on = None;
        body.grounded = false;
        if !body.is_snowman() {
            body.angle += moved.x / r;
            self.gather(i, moved.x.abs(), 0.6);
        }
    }

    /// A ball that rolls over snow picks some of it up.
    fn gather(&mut self, i: usize, way: f32, share: f32) {
        let Body { at, parts, on, .. } = &self.bodies[i];
        let (at, r, on) = (*at, parts[0], *on);
        if way < 0.01 || r >= MAX_RADIUS || on.is_none() && at.y + r < self.ground(at.x) - 4.0 {
            return;
        }
        let (pile, left) = self.pile_on(on);
        let area = pile.scoop(at.x - left, r * 0.8, way.min(200.0) * r * share);
        let grown = (r * r + area / std::f32::consts::PI).sqrt().min(MAX_RADIUS);
        self.bodies[i].parts[0] = grown;
        self.bodies[i].at.y -= grown - r;
    }

    /// Returns whether the body hit something so hard that it falls apart.
    fn fall(&mut self, i: usize, dt: f32) -> bool {
        let r = self.bodies[i].parts[0];
        let Point { x: old_x, y: old_y } = self.bodies[i].at;
        let b = &mut self.bodies[i];
        b.vel.y += GRAVITY * dt;
        b.at.x += b.vel.x * dt;
        b.at.y += b.vel.y * dt;
        let right = (self.width - r).max(r);
        if b.at.x < r || b.at.x > right {
            b.at.x = b.at.x.clamp(r, right);
            if b.vel.x.abs() > BURST {
                return true;
            }
            b.vel.x *= -0.4;
        }
        let x = b.at.x;
        let was_on = self.bodies[i].on;
        let (ground, on) = self.support(x, old_y + r, was_on);
        let side = |x: f32| {
            let there = self.support(x, old_y + r, was_on);
            // Beyond the end of a ledge is no slope; the ball rolls on and then falls.
            if there.1 == on { there.0 } else { ground }
        };
        let slope = (side(x + r * 0.7) - side(x - r * 0.7)) / (r * 1.4);
        let b = &mut self.bodies[i];
        let lands = b.at.y + r >= ground;
        b.on = on.filter(|_| lands);
        b.grounded = lands && on.is_none();
        if !lands {
            return false;
        }
        if b.vel.y > BURST {
            b.at.y = ground - r;
            return true;
        }
        b.at.y = ground - r;
        if b.vel.y > 120.0 {
            b.squash = b.squash.max(b.vel.y / BURST * 0.16);
        }
        b.vel.y = if b.vel.y > 250.0 { -b.vel.y * 0.18 } else { 0.0 };
        // Snowmen stand; only balls roll downhill, and small slopes do not move them.
        let man = b.is_snowman();
        if !man && slope.abs() > 0.12 {
            b.vel.x += slope * GRAVITY * 0.4 * dt;
        }
        b.vel.x *= (-dt * if man { 9.0 } else { 3.0 }).exp();
        if b.vel.x.abs() < 4.0 {
            b.vel.x = 0.0;
        }
        if !man {
            let way = x - old_x;
            b.angle += way / r;
            self.gather(i, way.abs(), 0.15);
        }
        false
    }

    fn collide(&mut self) {
        let mut a = 0;
        while a < self.bodies.len() {
            let mut b = a + 1;
            while b < self.bodies.len() {
                if self.stack(a, b) || self.stack(b, a) {
                    continue; // `b` is a different body now
                }
                let Some(broken) = self.push_apart(a, b) else {
                    b += 1;
                    continue;
                };
                self.burst(broken);
                if broken == a {
                    b = a + 1; // and so is `a`
                }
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
        let man = Body { on: l.on, grounded: l.grounded, squash: 0.12, ..Body::new(at, parts, l.shape) };
        let (keep, gone) = (upper.min(lower), upper.max(lower));
        self.bodies[keep] = man;
        self.remove(gone);
        true
    }

    fn remove(&mut self, i: usize) -> Body {
        match &mut self.held {
            Some(h) if h.body == i => self.held = None,
            Some(h) if h.body > i => h.body -= 1,
            _ => {}
        }
        self.bodies.remove(i)
    }

    /// Returns the one that breaks when they hit each other too hard.
    fn push_apart(&mut self, a: usize, b: usize) -> Option<usize> {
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
        let (depth, n) = worst?;
        let weight = |w: &Self, i: usize| {
            if w.held.as_ref().is_some_and(|h| h.body == i) {
                return 0.0; // the hand does not give way
            }
            1.0 / w.bodies[i].parts.iter().map(|r| r * r).sum::<f32>()
        };
        let (wa, wb) = (weight(self, a), weight(self, b));
        if wa + wb == 0.0 {
            return None;
        }
        let (va, vb) = (self.bodies[a].vel, self.bodies[b].vel);
        let closing = (va.x - vb.x) * n.x + (va.y - vb.y) * n.y;
        if closing > BURST {
            // The lighter one, but never the one in the hand.
            return Some(if wa > wb { a } else { b });
        }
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
        None
    }
}

fn distance(a: Point, b: Point) -> f32 {
    (a.x - b.x).hypot(a.y - b.y)
}

#[cfg(test)]
mod tests {
    use super::*;

    const DT: f32 = 1.0 / 60.0;

    /// Snow 25 pixels deep and a clear sky.
    fn world() -> World {
        let mut w = World::new(1000.0, 800.0, 1);
        w.flakes.all.clear();
        for x in 0..250 {
            w.pile.deposit(x as f32 * 4.0 + 1.0, 100.0);
        }
        w
    }

    fn ball(w: &mut World, x: f32, y: f32, r: f32) {
        w.add_ball(Point { x, y }, r);
    }

    fn run(w: &mut World, seconds: f32) {
        for _ in 0..(seconds / DT) as usize {
            w.step(DT, None);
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
            w.step(DT, None);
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
        ball(&mut w, 200.0, 700.0, 20.0);
        assert!(w.press(Point { x: 205.0, y: 700.0 }));
        for i in 0..12 {
            w.drag(Point { x: 205.0 + i as f32 * 6.0, y: 700.0 - i as f32 * 3.0 });
            w.step(DT, None);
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
        ball(&mut w, 506.0, 640.0, 20.0);
        run(&mut w, 2.0);
        assert_eq!(w.bodies().len(), 1);
        assert!(w.bodies()[0].is_snowman());
        assert_eq!(w.bodies()[0].parts.len(), 2);

        ball(&mut w, 497.0, 590.0, 24.0);
        run(&mut w, 2.0);
        let parts = &w.bodies()[0].parts;
        assert_eq!((w.bodies().len(), parts.len()), (1, 3));
        assert!(parts.windows(2).all(|p| p[0] >= p[1]), "biggest at the bottom: {parts:?}");

        ball(&mut w, 500.0, 560.0, 15.0);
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
            w.step(DT, None);
        }
        assert!(w.bodies().len() <= MAX_BODIES);
        assert!(w.bodies().iter().any(Body::is_snowman));
    }

    #[test]
    fn a_long_pause_does_not_explode() {
        let mut w = world();
        ball(&mut w, 500.0, 100.0, 30.0);
        ball(&mut w, 500.0, 100.0, 30.0);
        w.step(0.1, None);
        run(&mut w, 5.0);
        for b in w.bodies() {
            assert!(b.at.x.is_finite() && (0.0..=1000.0).contains(&b.at.x) && b.at.y < 800.0);
        }
    }

    fn edge(id: isize, left: f32, right: f32, top: f32) -> Edge {
        Edge { id, left, right, top, field: false, open: vec![(left.max(0.0), right.min(1000.0))] }
    }

    #[test]
    fn a_ball_dropped_from_high_up_bursts_and_leaves_a_heap() {
        let mut w = world();
        let before = w.pile.height(500.0);
        ball(&mut w, 500.0, 300.0, 30.0);
        run(&mut w, 0.8);
        assert!(w.bodies().is_empty(), "it fell apart");
        assert!(w.crumbs().len() >= 12, "into many pieces: {}", w.crumbs().len());
        let spread = |x: fn(&Crumb) -> f32| {
            w.crumbs().iter().map(x).fold((f32::MAX, f32::MIN), |m, v| (m.0.min(v), m.1.max(v)))
        };
        let (left, right) = spread(|c| c.vel.x);
        assert!(left < -30.0 && right > 30.0, "to both sides: {left} {right}");
        run(&mut w, 4.0);
        assert!(w.crumbs().is_empty(), "snow becomes part of the ground");
        assert!(w.pile.height(500.0) > before + 6.0, "{before} -> {}", w.pile.height(500.0));
    }

    #[test]
    fn a_ball_put_down_gently_stays_whole() {
        let mut w = world();
        ball(&mut w, 500.0, 690.0, 30.0);
        run(&mut w, 2.0);
        assert_eq!((w.bodies().len(), w.crumbs().len()), (1, 0));
    }

    #[test]
    fn a_falling_snowman_loses_nose_eyes_arms_and_scarf() {
        let mut w = world();
        ball(&mut w, 500.0, 300.0, 30.0);
        w.bodies[0].parts.extend([22.0, 16.0]);
        run(&mut w, 2.0);
        let count = |s| w.crumbs().iter().filter(|c| c.stuff == s).count();
        assert_eq!(
            [Stuff::Coal, Stuff::Carrot, Stuff::Twig, Stuff::Scarf].map(count),
            [2, 1, 2, 1],
            "{:?}",
            w.crumbs()
        );
        run(&mut w, LITTER + 3.0);
        assert!(w.crumbs().is_empty(), "and somebody tidies up");
    }

    #[test]
    fn throwing_a_ball_hard_at_a_snowman_breaks_the_ball() {
        let mut w = world();
        ball(&mut w, 500.0, 740.0, 35.0);
        w.bodies[0].parts.push(25.0);
        run(&mut w, 0.3);
        ball(&mut w, 300.0, 700.0, 12.0);
        w.bodies[1].vel = Point { x: 1500.0, y: -100.0 };
        run(&mut w, 0.3);
        assert_eq!(w.bodies().len(), 1);
        assert!(w.bodies()[0].is_snowman());
    }

    #[test]
    fn heads_follow_the_pointer() {
        let mut w = world();
        ball(&mut w, 500.0, 740.0, 30.0);
        w.bodies[0].parts.push(20.0);
        let look = |w: &mut World, x, y| {
            for _ in 0..90 {
                w.step(DT, Some(Point { x, y }));
            }
            w.bodies()[0].look
        };
        let right = look(&mut w, 990.0, 690.0);
        let left = look(&mut w, 10.0, 690.0);
        assert!(right.x > 0.6 && left.x < -0.6, "{right:?} {left:?}");
        assert!(look(&mut w, 500.0, 10.0).y < -0.3 && look(&mut w, 500.0, 799.0).y > 0.1);
        assert!(!w.is_lively(), "and rest when it rests");
        w.step(DT, Some(Point { x: 990.0, y: 10.0 }));
        assert!(w.is_turning());
    }

    #[test]
    fn snow_collects_on_windows_and_text_boxes() {
        let mut w = World::new(1000.0, 800.0, 5);
        let field = Edge { field: true, ..edge(2, 300.0, 700.0, 600.0) };
        w.set_edges(&[edge(1, 200.0, 800.0, 300.0), field], DT);
        run(&mut w, 60.0);
        assert_eq!(w.ledges().len(), 2);
        for l in w.ledges() {
            let middle = l.pile.height(l.width / 2.0);
            assert!(middle > 3.0 && middle < 20.0, "ledge {}: {middle}", l.id);
        }
        assert!(w.pile.height(500.0) > 1.0, "and still some on the ground");
    }

    #[test]
    fn a_window_below_another_gets_its_share() {
        let mut w = World::new(1000.0, 800.0, 5);
        w.set_edges(&[edge(1, 0.0, 1000.0, 100.0), edge(2, 0.0, 1000.0, 400.0)], DT);
        run(&mut w, 30.0);
        let sum = |l: &Ledge| l.pile.heights().iter().sum::<f32>();
        let (upper, lower) = (sum(&w.ledges()[0]), sum(&w.ledges()[1]));
        assert!(lower > upper * 0.25, "{lower} of {upper}");
    }

    #[test]
    fn a_burst_nearby_does_not_push_a_ball_through_its_window() {
        for away in [50.0, 60.0] {
            let mut w = World::new(1000.0, 800.0, 5);
            w.set_edges(&[edge(1, 100.0, 900.0, 500.0)], DT);
            ball(&mut w, 400.0, 480.0, 14.0);
            run(&mut w, 1.0);
            ball(&mut w, 400.0 + away, 220.0, 34.0);
            run(&mut w, 2.5);
            assert!(w.bodies().iter().any(|b| b.on == Some(1) && b.parts[0] < 20.0), "{away}");
        }
    }

    #[test]
    fn a_turning_head_is_not_a_reason_to_hurry() {
        let mut w = world();
        ball(&mut w, 300.0, 770.0, 20.0);
        run(&mut w, 2.0);
        let top = w.bodies()[0].at.y - 34.0;
        ball(&mut w, 300.0, top, 14.0);
        run(&mut w, 4.0);
        assert!(w.bodies()[0].is_snowman());
        w.step(DT, Some(Point { x: 900.0, y: 100.0 }));
        assert!(w.is_turning() && !w.is_lively());
    }

    #[test]
    fn covered_parts_of_a_ledge_stay_bare() {
        let mut w = World::new(1000.0, 800.0, 5);
        let half = Edge { open: vec![(200.0, 500.0)], ..edge(1, 200.0, 800.0, 300.0) };
        w.set_edges(&[half], DT);
        run(&mut w, 40.0);
        let pile = &w.ledges()[0].pile;
        assert!(pile.height(150.0) > 2.0 && pile.height(450.0) < 0.5);
    }

    #[test]
    fn a_ball_rests_on_a_window_moves_with_it_and_falls_when_it_closes() {
        let mut w = world();
        w.set_edges(&[edge(1, 200.0, 800.0, 500.0)], DT);
        ball(&mut w, 400.0, 440.0, 20.0);
        run(&mut w, 1.0);
        assert!((w.bodies()[0].at.y - 480.0).abs() < 2.0 && !w.is_behind(0));
        for i in 1..=20 {
            w.set_edges(&[edge(1, 200.0 + i as f32 * 3.0, 800.0 + i as f32 * 3.0, 500.0 + i as f32)], DT);
            w.step(DT, None);
        }
        assert!((w.bodies()[0].at.x - 460.0).abs() < 3.0, "{:?}", w.bodies()[0].at);
        assert!((w.bodies()[0].at.y - 500.0).abs() < 3.0);
        w.set_edges(&[], DT);
        run(&mut w, 0.2);
        assert!(w.bodies()[0].at.y > 510.0, "nothing holds it any more");
    }

    #[test]
    fn a_ball_rolls_off_the_end_of_a_window() {
        let mut w = world();
        w.set_edges(&[edge(1, 200.0, 500.0, 650.0)], DT);
        ball(&mut w, 450.0, 628.0, 20.0);
        w.bodies[0].vel.x = 400.0;
        run(&mut w, 3.0);
        assert!(w.bodies()[0].at.x > 500.0 && w.is_behind(0), "{:?}", w.bodies());
    }

    #[test]
    fn shaking_or_closing_a_window_drops_its_snow() {
        let mut w = world();
        w.set_edges(&[edge(1, 200.0, 800.0, 300.0)], DT);
        w.ledges[0].pile.heap(300.0, 500.0, 5000.0);
        let sum = |w: &World| w.ledges()[0].pile.heights().iter().sum::<f32>();
        let full = sum(&w);
        for i in 0..6 {
            let x = if i % 2 == 0 { 40.0 } else { 0.0 };
            w.set_edges(&[edge(1, 200.0 + x, 800.0 + x, 300.0)], DT);
            w.step(DT, None);
        }
        assert!(sum(&w) < full * 0.9 && !w.crumbs().is_empty(), "{} of {full}", sum(&w));
        let ground = snow(&w);
        w.set_edges(&[], DT);
        assert!(w.ledges().is_empty() && w.crumbs().len() > 10);
        run(&mut w, 3.0);
        assert!(snow(&w) > ground + 100.0 && w.crumbs().is_empty());
    }

    #[test]
    fn widening_a_window_to_the_left_leaves_the_snow_where_it_is() {
        let mut w = world();
        w.set_edges(&[edge(1, 400.0, 800.0, 300.0)], DT);
        w.ledges[0].pile.heap(100.0, 40.0, 400.0); // at 500 on the screen
        w.set_edges(&[edge(1, 300.0, 800.0, 300.0)], DT);
        assert!(w.ledges()[0].pile.height(200.0) > 5.0);
    }

    #[test]
    fn crumbs_have_a_limit() {
        let mut w = world();
        for i in 0..24 {
            ball(&mut w, 40.0 + i as f32 * 40.0, 200.0, 60.0);
        }
        for _ in 0..200 {
            w.step(DT, None);
            assert!(w.crumbs().len() <= MAX_CRUMBS + 8);
        }
    }
}
