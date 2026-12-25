//! Falling flakes.

pub const SPRITES: usize = 8;

/// xorshift32: plenty for snow, and no dependency.
pub struct Rng(u32);

impl Rng {
    pub fn new(seed: u32) -> Self {
        Self(seed | 1)
    }

    /// 0.0..1.0
    pub fn unit(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 17;
        self.0 ^= self.0 << 5;
        (self.0 >> 8) as f32 / (1u32 << 24) as f32
    }

    pub fn range(&mut self, from: f32, to: f32) -> f32 {
        from + (to - from) * self.unit()
    }
}

pub struct Flake {
    pub x: f32,
    pub y: f32,
    pub size: f32,
    pub angle: f32,
    pub sprite: usize,
    pub alpha: f32,
    /// 0 to 1: how far in front it falls. Decides what it passes and what it lands on.
    pub depth: f32,
    speed: f32,
    spin: f32,
    phase: f32,
}

pub struct Flakes {
    pub all: Vec<Flake>,
    rng: Rng,
    time: f32,
}

fn spawn(rng: &mut Rng, width: f32) -> Flake {
    // Near flakes are bigger, faster and brighter. Most are far away.
    let near = rng.unit().powi(2);
    let sprite = (rng.unit() * SPRITES as f32) as usize % SPRITES;
    Flake {
        x: rng.range(0.0, width),
        y: -rng.range(6.0, 40.0),
        // The last ones are crystals, which need a little more room to be recognised.
        size: 4.5 + near * 4.5 + if sprite >= 5 { 1.5 } else { 0.0 },
        angle: rng.range(0.0, std::f32::consts::TAU),
        sprite,
        alpha: 0.6 + near * 0.4,
        depth: rng.unit(),
        speed: 34.0 + near * 52.0 + rng.range(0.0, 16.0),
        spin: rng.range(-1.2, 1.2),
        phase: rng.range(0.0, std::f32::consts::TAU),
    }
}

impl Flakes {
    /// Starts in an already snowing sky.
    pub fn new(width: f32, height: f32, seed: u32) -> Self {
        let mut rng = Rng::new(seed);
        let count = (width * height / 9_000.0).clamp(20.0, 420.0) as usize;
        let all = (0..count)
            .map(|_| {
                let mut f = spawn(&mut rng, width);
                f.y = rng.range(-height * 0.2, height * 0.9);
                f
            })
            .collect();
        Self { all, rng, time: 0.0 }
    }

    /// Moves every flake. `land` gets the flake and its height before the move, and tells
    /// whether it met something; then a new one starts at the top.
    pub fn step(&mut self, dt: f32, width: f32, mut land: impl FnMut(&Flake, f32) -> bool) {
        self.time += dt;
        // Gusts: two slow waves that never quite repeat.
        let wind = (self.time * 0.13).sin() * 14.0 + (self.time * 0.41 + 2.0).sin() * 7.0;
        for f in &mut self.all {
            let before = f.y;
            // Light flakes flutter: they sink unevenly while they swing.
            let swing = self.time * 1.3 + f.phase;
            f.y += f.speed * (1.0 + 0.18 * (swing * 2.0).sin()) * dt;
            f.x += (wind * f.speed / 50.0 + swing.sin() * 13.0) * dt;
            f.angle += f.spin * dt;
            if f.x < -30.0 {
                f.x += width + 60.0;
            } else if f.x > width + 30.0 {
                f.x -= width + 60.0;
            }
            if land(f, before) {
                *f = spawn(&mut self.rng, width);
            }
        }
    }
}

/// How wide and how much one flake is once it lies on the ground.
pub const LANDED: (f32, f32) = (34.0, 42.0);

#[cfg(test)]
mod tests {
    use super::super::pile::Pile;
    use super::*;

    #[test]
    fn flakes_become_snow_on_the_ground() {
        let mut pile = Pile::new(800.0);
        let mut flakes = Flakes::new(800.0, 600.0, 7);
        let count = flakes.all.len();
        for _ in 0..30 * 60 {
            flakes.step(1.0 / 30.0, 800.0, |f, _| {
                let down = f.y > 600.0 - pile.height(f.x);
                if down {
                    pile.snow(f.x, LANDED.0, LANDED.1);
                }
                down
            });
            pile.relax();
        }
        let mean = pile.heights().iter().sum::<f32>() / pile.heights().len() as f32;
        assert!((2.0..30.0).contains(&mean), "a minute of snow is visible but not extreme: {mean}");
        let bare = pile.heights().iter().filter(|h| **h == 0.0).count();
        assert!(bare < pile.heights().len() / 20, "the ground is covered: {bare} bare cells");
        let drawn: Vec<f32> = pile.surface().collect();
        let steepest = drawn.windows(2).map(|w| (w[0] - w[1]).abs()).fold(0.0, f32::max);
        assert!(steepest < 2.0, "one flake does not leave a spike: {steepest}");
        assert_eq!(flakes.all.len(), count);
        assert!(
            flakes.all.iter().all(|f| f.y <= 600.0 && f.sprite < SPRITES && (4.0..12.0).contains(&f.size))
        );
    }
}
