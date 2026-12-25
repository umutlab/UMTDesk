//! Snow lying on something, as one height for every few pixels.

pub const CELL: f32 = 4.0;
/// Falling snow stops growing the ground at about this depth, so it cannot bury the desktop.
const DEPTH: f32 = 26.0;
/// Not even a burst snowball makes a higher heap.
const CAP: f32 = 64.0;
/// Steepest difference between neighbours before snow slides, about 35 degrees.
const STEP: f32 = 0.7 * CELL;
/// How much of any difference settles in one step, so that fresh snow evens out.
const SETTLE: f32 = 0.0012;
/// How fast heaps above the usual depth disappear, for each step.
const MELT: f32 = 0.0004;

pub struct Pile {
    heights: Vec<f32>,
    /// Where falling snow stops adding to a cell.
    depth: Vec<f32>,
    cap: f32,
}

impl Pile {
    /// The ground: gentle hills.
    pub fn new(width: f32) -> Self {
        let hills = |x: f32| 0.78 + 0.14 * (x * 0.011).sin() + 0.08 * (x * 0.031 + 1.3).sin();
        Self::shaped(width, CAP, |x| DEPTH * hills(x))
    }

    pub fn with_cap(width: f32, cap: f32) -> Self {
        Self::shaped(width, cap, |_| cap)
    }

    /// Snow on something narrow, which gets thinner at both ends.
    pub fn on_ledge(width: f32, depth: f32) -> Self {
        const END: f32 = 16.0;
        Self::shaped(width, depth * 2.5, |x| {
            let inside = (x.min(width - x) / END).clamp(0.0, 1.0);
            depth * (1.0 - (1.0 - inside).powi(2)).sqrt() * (0.92 + 0.08 * (x * 0.035).sin())
        })
    }

    fn shaped(width: f32, cap: f32, depth: impl Fn(f32) -> f32) -> Self {
        let cells = (width / CELL).ceil().max(1.0) as usize;
        let depth = (0..cells).map(|i| depth((i as f32 + 0.5) * CELL).clamp(0.0, cap)).collect();
        Self { heights: vec![0.0; cells], depth, cap }
    }

    /// Takes over the snow of `old`, whose left end was `shift` to the right of this one.
    pub fn inherit(&mut self, old: &Self, shift: f32) {
        for (i, h) in self.heights.iter_mut().enumerate() {
            let x = (i as f32 + 0.5) * CELL - shift;
            if x >= 0.0 && x < old.heights.len() as f32 * CELL {
                *h = old.heights[old.cell(x)];
            }
        }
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

    /// A soft bump of `area` around `x`: most in the middle, nothing at the ends.
    pub fn heap(&mut self, x: f32, width: f32, area: f32) {
        let parts = (width / CELL * 1.5).clamp(3.0, 60.0) as u32;
        for i in 0..parts {
            let side = (i as f32 + 0.5) / parts as f32 - 0.5;
            let share = 1.0 + (side * std::f32::consts::TAU).cos();
            self.deposit(x + side * width, area * share / parts as f32);
        }
    }

    /// Falling snow, which does not grow deeper than this place allows.
    pub fn snow(&mut self, x: f32, width: f32, area: f32) {
        let i = self.cell(x);
        if self.heights[i] < self.depth[i] {
            self.heap(x, width, area);
        }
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

    /// Lets heaps sink slowly to the usual depth.
    pub fn melt(&mut self) {
        for (h, depth) in self.heights.iter_mut().zip(&self.depth) {
            *h -= (*h - depth).max(0.0) * MELT;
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
        p.deposit(200.0, 240.0);
        let peak = p.height(202.0);
        for _ in 0..200 {
            p.relax();
        }
        assert!((total(&p) - 240.0).abs() < 0.5, "{}", total(&p));
        assert!(p.height(202.0) < peak / 3.0);
        assert!(p.height(188.0) > 1.0 && p.height(216.0) > 1.0, "both sides got snow");
        assert!(p.heights.windows(2).all(|w| (w[0] - w[1]).abs() <= STEP + 0.1));
    }

    #[test]
    fn falling_snow_stops_at_the_usual_depth_and_heaps_melt_down_to_it() {
        let mut p = Pile::new(400.0);
        for i in 0..40_000 {
            p.snow((i * 37 % 400) as f32, 12.0, 6.0);
            p.relax();
        }
        assert!(p.heights.iter().all(|&h| h > DEPTH * 0.4 && h < DEPTH * 1.2), "{:?}", p.heights);
        p.heap(200.0, 60.0, 1500.0);
        let high = p.height(200.0);
        assert!(high > DEPTH * 1.5, "a burst ball may be higher: {high}");
        for _ in 0..20_000 {
            p.relax();
            p.melt();
        }
        assert!(p.height(200.0) < DEPTH * 1.2);
    }

    #[test]
    fn snow_on_a_ledge_is_thin_at_the_ends() {
        let mut p = Pile::on_ledge(300.0, 12.0);
        for i in 0..20_000 {
            p.snow((i * 37 % 300) as f32, 8.0, 3.0);
        }
        assert!(p.heights[0] < 9.0 && p.heights[74] < 9.0 && p.height(150.0) > 10.0, "{:?}", p.heights);
    }

    #[test]
    fn a_resized_ledge_keeps_its_snow_in_place() {
        let mut old = Pile::on_ledge(200.0, 12.0);
        old.deposit(100.0, 40.0);
        let mut wider = Pile::on_ledge(300.0, 12.0);
        wider.inherit(&old, 100.0);
        assert!(wider.height(202.0) > 9.0 && wider.height(102.0) == 0.0);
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
