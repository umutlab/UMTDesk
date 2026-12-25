//! Snow lying on the ground, as one height for every few pixels.

pub const CELL: f32 = 4.0;
/// Snow on the desktop never gets deeper than this, so it cannot bury it.
const CAP: f32 = 90.0;
/// Steepest difference between neighbours before snow slides, about 35 degrees.
const STEP: f32 = 0.7 * CELL;
/// How much of any difference settles in one step, so that fresh snow evens out.
const SETTLE: f32 = 0.004;

pub struct Pile {
    heights: Vec<f32>,
    cap: f32,
}

impl Pile {
    pub fn new(width: f32) -> Self {
        Self::with_cap(width, CAP)
    }

    pub fn with_cap(width: f32, cap: f32) -> Self {
        Self { heights: vec![0.0; (width / CELL).ceil().max(1.0) as usize], cap }
    }

    pub fn heights(&self) -> &[f32] {
        &self.heights
    }

    fn cell(&self, x: f32) -> usize {
        ((x / CELL).max(0.0) as usize).min(self.heights.len() - 1)
    }

    /// Adds `area` square pixels of snow at `x`. What does not fit under the cap is lost.
    pub fn deposit(&mut self, x: f32, area: f32) {
        if x < 0.0 || x > self.heights.len() as f32 * CELL {
            return;
        }
        let i = self.cell(x);
        self.heights[i] = (self.heights[i] + area / CELL).min(self.cap);
    }

    /// Height at `x`, interpolated between cell centres.
    pub fn height(&self, x: f32) -> f32 {
        let at = (x / CELL - 0.5).clamp(0.0, (self.heights.len() - 1) as f32);
        let i = at as usize;
        let next = self.heights[(i + 1).min(self.heights.len() - 1)];
        self.heights[i] + (next - self.heights[i]) * at.fract()
    }

    /// The surface to draw: one height per cell, without the roughness of single flakes.
    pub fn surface(&self) -> impl Iterator<Item = f32> + '_ {
        let h = |i: usize| self.heights[i.min(self.heights.len() - 1)];
        (0..self.heights.len()).map(move |i| {
            let near = h(i.saturating_sub(1)) + h(i + 1);
            let far = h(i.saturating_sub(2)) + h(i + 2);
            h(i) * 0.3 + near * 0.22 + far * 0.13
        })
    }

    /// Lets steep places slide sideways. No snow is made or lost.
    pub fn relax(&mut self) {
        let last = self.heights.len() - 1;
        for pass in 0..4 {
            for n in 0..last {
                // Both directions in turn, or everything would drift to one side.
                let i = if pass % 2 == 0 { n } else { last - 1 - n };
                let d = self.heights[i] - self.heights[i + 1];
                let steep = (d.abs() - STEP).max(0.0) / 2.0 * d.signum();
                let moved = steep + d * SETTLE;
                self.heights[i] -= moved;
                self.heights[i + 1] += moved;
            }
        }
    }

    /// Takes up to `area` from within `radius` of `x` and returns how much there was.
    pub fn scoop(&mut self, x: f32, radius: f32, area: f32) -> f32 {
        let (from, to) = (self.cell(x - radius), self.cell(x + radius));
        let cells = &mut self.heights[from..=to];
        let share = area / CELL / cells.len() as f32;
        let mut taken = 0.0;
        for h in cells {
            let part = share.min(*h);
            *h -= part;
            taken += part * CELL;
        }
        taken
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn total(p: &Pile) -> f32 {
        p.heights.iter().sum::<f32>() * CELL
    }

    #[test]
    fn a_tall_heap_slides_sideways_without_losing_snow() {
        let mut p = Pile::new(400.0);
        p.deposit(200.0, 320.0);
        let peak = p.height(202.0);
        for _ in 0..200 {
            p.relax();
        }
        assert!((total(&p) - 320.0).abs() < 0.5, "{}", total(&p));
        assert!(p.height(202.0) < peak / 3.0);
        assert!(p.height(188.0) > 1.0 && p.height(216.0) > 1.0, "both sides got snow");
        assert!(p.heights.windows(2).all(|w| (w[0] - w[1]).abs() <= STEP + 0.1));
    }

    #[test]
    fn snow_piles_up_evenly_and_stops_at_the_cap() {
        let mut p = Pile::new(100.0);
        for i in 0..20_000 {
            p.deposit((i * 37 % 100) as f32, 10.0);
            p.relax();
        }
        assert!(p.heights.iter().all(|&h| h <= CAP && h > CAP - 5.0), "{:?}", p.heights);
    }

    #[test]
    fn scooping_takes_only_what_is_there() {
        let mut p = Pile::new(100.0);
        assert_eq!(p.scoop(50.0, 10.0, 500.0), 0.0);
        p.deposit(50.0, 100.0);
        let taken = p.scoop(50.0, 2.0, 1000.0);
        assert!((taken - 100.0).abs() < 0.01 && total(&p).abs() < 0.01);
    }

    #[test]
    fn places_outside_the_screen_are_safe() {
        let mut p = Pile::new(10.0);
        for x in [-1e6, -1.0, 10.0, 1e6, f32::NAN] {
            p.deposit(x, 1.0);
            p.scoop(x, 5.0, 1.0);
            assert!(p.height(x).is_finite() || x.is_nan());
        }
    }
}
