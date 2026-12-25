//! Falling flakes.

use super::pile::Pile;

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
    Flake {
        x: rng.range(0.0, width),
        y: -rng.range(20.0, 60.0),
        size: 15.0 + near * 21.0,
        angle: rng.range(0.0, std::f32::consts::TAU),
        sprite: (rng.unit() * SPRITES as f32) as usize % SPRITES,
        alpha: 0.75 + near * 0.25,
        speed: 38.0 + near * 60.0 + rng.range(0.0, 14.0),
        spin: rng.range(-0.7, 0.7),
        phase: rng.range(0.0, std::f32::consts::TAU),
    }
}

impl Flakes {
    /// Starts in an already snowing sky.
    pub fn new(width: f32, height: f32, seed: u32) -> Self {
        let mut rng = Rng::new(seed);
        let count = (width * height / 17_000.0).clamp(20.0, 260.0) as usize;
        let all = (0..count)
            .map(|_| {
                let mut f = spawn(&mut rng, width);
                f.y = rng.range(-height * 0.2, height * 0.9);
                f
            })
            .collect();
        Self { all, rng, time: 0.0 }
    }

    /// Moves every flake; those that reach the snow at `floor` become part of it.
    pub fn step(&mut self, dt: f32, width: f32, floor: f32, pile: &mut Pile) {
        self.time += dt;
        let wind = (self.time * 0.13).sin() * 14.0;
        for f in &mut self.all {
            f.y += f.speed * dt;
            f.x += (wind + (self.time * 0.9 + f.phase).sin() * 16.0) * dt * f.size / 17.0;
            f.angle += f.spin * dt;
            if f.x < -30.0 {
                f.x += width + 60.0;
            } else if f.x > width + 30.0 {
                f.x -= width + 60.0;
            }
            if f.y > floor - pile.height(f.x) {
                if (0.0..width).contains(&f.x) {
                    // As wide as the flake, not a spike in one place.
                    const PARTS: i32 = 12;
                    for i in 0..PARTS {
                        let side = (i as f32 + 0.5) / PARTS as f32 - 0.5;
                        // Most in the middle, nothing at the ends.
                        let share = f.size * f.size * 0.13 * (1.0 + (side * std::f32::consts::TAU).cos());
                        pile.deposit(f.x + side * f.size * 2.4, share / PARTS as f32);
                    }
                }
                *f = spawn(&mut self.rng, width);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn flakes_become_snow_on_the_ground() {
        let mut pile = Pile::new(800.0);
        let mut flakes = Flakes::new(800.0, 600.0, 7);
        let count = flakes.all.len();
        for _ in 0..30 * 60 {
            flakes.step(1.0 / 30.0, 800.0, 600.0, &mut pile);
            pile.relax();
        }
        let mean = pile.heights().iter().sum::<f32>() / pile.heights().len() as f32;
        assert!((3.0..40.0).contains(&mean), "a minute of snow is visible but not extreme: {mean}");
        let bare = pile.heights().iter().filter(|h| **h == 0.0).count();
        assert!(bare < pile.heights().len() / 20, "the ground is covered: {bare} bare cells");
        let steepest = pile.heights().windows(2).map(|w| (w[0] - w[1]).abs()).fold(0.0, f32::max);
        assert!(steepest < 2.0, "one flake does not leave a spike: {steepest}");
        assert_eq!(flakes.all.len(), count);
        assert!(flakes.all.iter().all(|f| f.y <= 600.0 && f.sprite < SPRITES && f.size >= 15.0));
    }
}
