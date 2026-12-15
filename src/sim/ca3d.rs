/// A 3D "generations"-style cellular automaton on a closed (non-wrapping)
/// X×Y×Z grid, Y pointing up. Cell values: 0 = empty, 1 = alive, 2..states-1
/// = refractory/decaying (these no longer count as neighbours and fade out).
///
/// Rules follow the survival/birth/states/neighbourhood convention used by
/// most 3D CA explorers (e.g. "445", "Pyroclastic", "Clouds").
///
/// The grid's size is set at runtime (see `Ca3d::resize`) so the box can
/// match the shape of the screen region it's drawn in. These are the
/// default dimensions, used by tests and before the first layout.
pub const X3: usize = 72;
pub const Y3: usize = 48;
pub const Z3: usize = 72;

/// Most cells the app will ask for (about the default box's 72×48×72),
/// which keeps the cost of a step roughly fixed whatever the screen size.
pub const CELL_BUDGET: usize = 260_000;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Neighborhood {
    Moore,      // 26 neighbours
    VonNeumann, // 6 face neighbours
}

#[derive(Clone, Copy)]
pub struct Preset3d {
    pub name: &'static str,
    pub rule_str: &'static str,
    pub blurb: &'static str,
    /// Bit i set => a live cell with i live neighbours survives.
    pub survival: u32,
    /// Bit i set => an empty cell with i live neighbours is born.
    pub birth: u32,
    pub states: u8,
    pub nbhd: Neighborhood,
    /// Half-extent of the solid block stamped into the floor for every live
    /// Game of Life cell that touches the boundary (denser rules need more).
    pub stamp: usize,
    /// The whole volume drifts up one layer every `rise` ticks, and the top
    /// layer leaves the box (0 = no drift). This gives the closed box a way
    /// out, so continuous input can't simply fill it.
    pub rise: u32,
}

const fn mask(bits: &[u32]) -> u32 {
    let mut m = 0u32;
    let mut i = 0;
    while i < bits.len() {
        m |= 1 << bits[i];
        i += 1;
    }
    m
}

const fn range_mask(lo: u32, hi: u32) -> u32 {
    let mut m = 0u32;
    let mut i = lo;
    while i <= hi {
        m |= 1 << i;
        i += 1;
    }
    m
}

/// Chosen with tests/rule_search.rs against the cascade's real input. Every
/// preset drifts upward: without a way out, continuous input either dies
/// away or fills the closed box, and almost nothing sits in between.
/// `rise` was tuned per rule so each stays busy without filling the box,
/// across the box shapes that phone, tablet and desktop screens produce.
pub const PRESETS_3D: &[Preset3d] = &[
    Preset3d {
        name: "Builder",
        rule_str: "2,6,9/4,6,8-9/10/Moore",
        blurb: "Scaffolding that keeps assembling, collapsing and re-assembling as it drifts upward.",
        survival: mask(&[2, 6, 9]),
        birth: mask(&[4, 6, 8, 9]),
        states: 10,
        nbhd: Neighborhood::Moore,
        stamp: 1,
        rise: 10,
    },
    Preset3d {
        name: "Cumulus",
        rule_str: "0-7/7-10/10/Moore",
        blurb: "Each arrival swells into a rounded cloud that rises and slowly burns out from within.",
        survival: range_mask(0, 7),
        birth: range_mask(7, 10),
        states: 10,
        nbhd: Neighborhood::Moore,
        stamp: 1,
        rise: 4,
    },
    Preset3d {
        name: "Puffs",
        rule_str: "0-6/6/3/Moore",
        blurb: "Short bursts of growth that break away from the floor as separate puffs of smoke.",
        survival: range_mask(0, 6),
        birth: mask(&[6]),
        states: 3,
        nbhd: Neighborhood::Moore,
        stamp: 1,
        rise: 3,
    },
];

pub struct Ca3d {
    pub preset: Preset3d,
    pub nx: usize,
    pub ny: usize,
    pub nz: usize,
    pub cells: Vec<u8>, // x + z*nx + y*nx*nz
    /// Life's top row on the previous tick: only cells that have just
    /// switched on seed the floor, so a still life stuck against the
    /// boundary seeds once rather than every tick forever.
    prev_feed: Vec<u8>,
    tick: u64,
    // scratch buffers for `step`, kept to avoid reallocating every tick
    next: Vec<u8>,
    counts: Vec<u8>,
}

#[derive(Clone)]
pub struct Snapshot {
    dims: (usize, usize, usize),
    cells: Vec<u8>,
    prev_feed: Vec<u8>,
    tick: u64,
}

impl Ca3d {
    pub fn new(preset: Preset3d) -> Self {
        Self::with_size(preset, X3, Y3, Z3)
    }

    pub fn with_size(preset: Preset3d, nx: usize, ny: usize, nz: usize) -> Self {
        let n = nx * ny * nz;
        Self {
            preset,
            nx,
            ny,
            nz,
            cells: vec![0; n],
            prev_feed: Vec::new(),
            tick: 0,
            next: vec![0; n],
            counts: vec![0; n],
        }
    }

    #[inline]
    pub fn idx(&self, x: usize, y: usize, z: usize) -> usize {
        x + z * self.nx + y * self.nx * self.nz
    }

    /// Change the grid's dimensions, keeping whatever overlaps: centred
    /// across X and Z, anchored to the floor (the same way Life keeps its
    /// cells when the page is resized).
    pub fn resize(&mut self, nx: usize, ny: usize, nz: usize) {
        if (nx, ny, nz) == (self.nx, self.ny, self.nz) {
            return;
        }
        let mut cells = vec![0u8; nx * ny * nz];
        let (cx, cz) = (nx.min(self.nx), nz.min(self.nz));
        let (sx, dx) = ((self.nx - cx) / 2, (nx - cx) / 2);
        let (sz, dz) = ((self.nz - cz) / 2, (nz - cz) / 2);
        for y in 0..ny.min(self.ny) {
            for z in 0..cz {
                let src = self.idx(sx, y, sz + z);
                let dst = (dx) + (dz + z) * nx + y * nx * nz;
                cells[dst..dst + cx].copy_from_slice(&self.cells[src..src + cx]);
            }
        }
        let n = cells.len();
        self.cells = cells;
        (self.nx, self.ny, self.nz) = (nx, ny, nz);
        self.next = vec![0; n];
        self.counts = vec![0; n];
    }

    pub fn set_preset(&mut self, preset: Preset3d) {
        self.preset = preset;
        self.cells.fill(0);
        self.prev_feed.clear();
        self.tick = 0;
    }

    /// One generation, then drift (see `Preset3d::rise`), then stamp seeds
    /// for every cell of `feed` (Life's top row, `feed.len()` cells wide,
    /// mapped onto the X axis) that has switched on since the last tick.
    pub fn step(&mut self, feed: &[u8]) {
        let p = self.preset;
        self.count_all(p.nbhd);
        // Most of the volume is empty. Skip eight cells at once when no
        // neighbour can cause a birth. Handle the final short block normally.
        for ((cells, counts), next) in self.cells.chunks(8)
            .zip(self.counts.chunks(8)).zip(self.next.chunks_mut(8))
        {
            if p.birth & 1 == 0 && cells == [0; 8] && counts == [0; 8] {
                next.fill(0);
                continue;
            }
            for ((&v, &n), out) in cells.iter().zip(counts).zip(next) {
                *out = match v {
                    0 => ((p.birth >> n) & 1) as u8,
                    1 if (p.survival >> n) & 1 != 0 => 1,
                    _ if v + 1 < p.states => v + 1,
                    _ => 0,
                };
            }
        }
        std::mem::swap(&mut self.cells, &mut self.next);
        self.tick += 1;
        if p.rise > 0 && self.tick % p.rise as u64 == 0 {
            let layer = self.nx * self.nz;
            self.cells.copy_within(0..(self.ny - 1) * layer, layer);
            self.cells[..layer].fill(0);
        }
        self.inject(feed);
    }

    /// Scatter contributions from live cells. Even with long trails, only
    /// a small fraction of the volume is alive in the cascade's presets.
    fn count_all(&mut self, nbhd: Neighborhood) {
        let (nx, ny, nz) = (self.nx, self.ny, self.nz);
        let idx = |x: usize, y: usize, z: usize| x + z * nx + y * nx * nz;
        let (cells, b) = (&self.cells, &mut self.counts);
        match nbhd {
            Neighborhood::Moore => {
                b.fill(0);
                for (block, group) in cells.chunks(8).enumerate() {
                    if group == [0; 8] {
                        continue;
                    }
                    for (offset, &state) in group.iter().enumerate() {
                        if state != 1 {
                            continue;
                        }
                        let i = block * 8 + offset;
                        let (x, y, z) = (i % nx, i / (nx * nz), i / nx % nz);
                        let left = x.saturating_sub(1);
                        let right = (x + 2).min(nx);
                        for yy in y.saturating_sub(1)..(y + 2).min(ny) {
                            for zz in z.saturating_sub(1)..(z + 2).min(nz) {
                                let row = idx(0, yy, zz);
                                let counts = &mut b[row + left..row + right];
                                if let [l, c, r] = counts {
                                    *l += 1;
                                    *c += 1;
                                    *r += 1;
                                } else {
                                    for count in counts {
                                        *count += 1;
                                    }
                                }
                            }
                        }
                        b[i] -= 1; // exclude the centre
                    }
                }
            }
            Neighborhood::VonNeumann => {
                for y in 0..ny {
                    for z in 0..nz {
                        for x in 0..nx {
                            let at = |x: usize, y: usize, z: usize| u8::from(cells[idx(x, y, z)] == 1);
                            let mut n = 0;
                            if x > 0 { n += at(x - 1, y, z); }
                            if x + 1 < nx { n += at(x + 1, y, z); }
                            if y > 0 { n += at(x, y - 1, z); }
                            if y + 1 < ny { n += at(x, y + 1, z); }
                            if z > 0 { n += at(x, y, z - 1); }
                            if z + 1 < nz { n += at(x, y, z + 1); }
                            b[idx(x, y, z)] = n;
                        }
                    }
                }
            }
        }
    }

    fn inject(&mut self, feed: &[u8]) {
        if feed.is_empty() {
            return;
        }
        if self.prev_feed.len() != feed.len() {
            // first tick, or the page was resized: nothing counts as "new"
            // until we've seen one row at this width
            self.prev_feed = feed.to_vec();
            return;
        }
        let s = self.preset.stamp;
        let (nx, ny, nz) = (self.nx, self.ny, self.nz);
        let zc = nz / 2;
        for (fx, (&v, prev)) in feed.iter().zip(self.prev_feed.iter_mut()).enumerate() {
            let switched_on = v == 1 && *prev == 0;
            *prev = v;
            if !switched_on {
                continue;
            }
            let x3 = fx * nx / feed.len();
            for y in 0..=s.min(ny - 1) {
                for dz in zc.saturating_sub(s)..=(zc + s).min(nz - 1) {
                    for dx in x3.saturating_sub(s)..=(x3 + s).min(nx - 1) {
                        self.cells[dx + dz * nx + y * nx * nz] = 1;
                    }
                }
            }
        }
    }

    pub fn population(&self) -> usize {
        self.cells.iter().filter(|&&c| c == 1).count()
    }

    pub fn snapshot(&self) -> Snapshot {
        Snapshot { dims: (self.nx, self.ny, self.nz), cells: self.cells.clone(), prev_feed: self.prev_feed.clone(), tick: self.tick }
    }

    pub fn restore(&mut self, s: &Snapshot) {
        // history is cleared on every resize, so a snapshot always matches
        debug_assert_eq!(s.dims, (self.nx, self.ny, self.nz));
        self.cells = s.cells.clone();
        self.prev_feed = s.prev_feed.clone();
        self.tick = s.tick;
    }
}

#[cfg(test)]
mod tests {
    use super::*;


    /// The straightforward per-cell neighbour count the fast path replaced.
    fn count_neighbors(ca: &Ca3d, x: usize, y: usize, z: usize, nbhd: Neighborhood) -> u32 {
        let (x, y, z) = (x as isize, y as isize, z as isize);
        let live = |xx: isize, yy: isize, zz: isize| -> u32 {
            if xx < 0 || yy < 0 || zz < 0 || xx >= ca.nx as isize || yy >= ca.ny as isize || zz >= ca.nz as isize {
                return 0;
            }
            u32::from(ca.cells[ca.idx(xx as usize, yy as usize, zz as usize)] == 1)
        };
        let mut n = 0u32;
        match nbhd {
            Neighborhood::Moore => {
                for dy in -1..=1 {
                    for dz in -1..=1 {
                        for dx in -1..=1 {
                            if dx == 0 && dy == 0 && dz == 0 {
                                continue;
                            }
                            n += live(x + dx, y + dy, z + dz);
                        }
                    }
                }
            }
            Neighborhood::VonNeumann => {
                n = live(x - 1, y, z)
                    + live(x + 1, y, z)
                    + live(x, y - 1, z)
                    + live(x, y + 1, z)
                    + live(x, y, z - 1)
                    + live(x, y, z + 1);
            }
        }
        n
    }

    #[test]
    fn resize_keeps_overlap_centred_on_the_floor() {
        let mut ca = Ca3d::with_size(PRESETS_3D[0], 10, 6, 4);
        let i = ca.idx(5, 0, 2); // floor, middle
        ca.cells[i] = 1;
        let i = ca.idx(0, 5, 0); // top corner, cropped away below
        ca.cells[i] = 1;
        ca.resize(6, 3, 2);
        assert_eq!(ca.cells.len(), 6 * 3 * 2);
        // x 5 -> 3 (offset 2), z 2 -> 1 (offset 1), y stays on the floor
        assert_eq!(ca.cells[ca.idx(3, 0, 1)], 1);
        assert_eq!(ca.cells.iter().filter(|&&c| c == 1).count(), 1);
        ca.resize(10, 6, 4);
        assert_eq!(ca.cells[ca.idx(5, 0, 2)], 1);
    }

    #[test]
    fn fast_counts_match_reference() {
        // a pseudo-random soup with live, empty and fading cells, edges included
        let mut state = 12345u64;
        // the default box, and a lopsided one to catch any mixed-up axes
        for (nbhd, (nx, ny, nz)) in [Neighborhood::Moore, Neighborhood::VonNeumann]
            .into_iter()
            .flat_map(|n| [(n, (X3, Y3, Z3)), (n, (37, 11, 5)), (n, (1, 3, 3))])
        {
            let mut ca = Ca3d::with_size(PRESETS_3D[0], nx, ny, nz);
            for c in ca.cells.iter_mut() {
                state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                *c = ((state >> 33) % 4) as u8;
            }
            ca.count_all(nbhd);
            for y in 0..ny {
                for z in 0..nz {
                    for x in 0..nx {
                        assert_eq!(ca.counts[ca.idx(x, y, z)] as u32, count_neighbors(&ca, x, y, z, nbhd),
                            "{nbhd:?} {nx}x{ny}x{nz} at ({x},{y},{z})");
                    }
                }
            }
        }
    }

    #[test]
    fn sparse_steps_match_reference() {
        // Odd dimensions leave a partial block. Include a rule where empty
        // space produces births, as well as fading cells and stale scratch.
        for p in PRESETS_3D.iter().copied().chain([Preset3d {
            birth: mask(&[0, 3]),
            states: 2,
            ..PRESETS_3D[0]
        }]) {
            let mut ca = Ca3d::with_size(Preset3d { rise: 0, ..p }, 13, 5, 7);
            ca.next.fill(1);
            for i in [0, 7, 8, 14, 90, 91, 92, 454] {
                ca.cells[i] = 1;
            }
            for _ in 0..12 {
                let mut expected = vec![0; ca.cells.len()];
                for (i, out) in expected.iter_mut().enumerate() {
                    let n = count_neighbors(&ca, i % 13, i / 91, i / 13 % 7, p.nbhd);
                    let v = ca.cells[i];
                    if v == 0 {
                        *out = u8::from(p.birth & (1 << n) != 0);
                    } else if v == 1 && p.survival & (1 << n) != 0 {
                        *out = 1;
                    } else {
                        *out = (v + 1) % p.states;
                    }
                }
                ca.step(&[]);
                assert_eq!(ca.cells, expected);
            }
        }
    }

    /// Deterministic stand-in for Life's top row: sparse bursts of cells.
    fn synthetic_feed(tick: u64, width: usize, density_pct: u64) -> Vec<u8> {
        let mut row = vec![0u8; width];
        let mut state = tick.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        for cell in row.iter_mut() {
            state = state.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            *cell = u8::from((state >> 33) % 100 < density_pct);
        }
        row
    }

    #[test]
    fn presets_stay_alive_and_bounded() {
        let volume = X3 * Y3 * Z3;
        for preset in PRESETS_3D {
            let mut ca = Ca3d::new(*preset);
            let mut recent = Vec::new();
            for t in 0..240u64 {
                // Bursty input: active rows only every few ticks, like
                // occasional Life debris reaching the boundary.
                let feed = if t % 4 == 0 {
                    synthetic_feed(t, 320, 8)
                } else {
                    vec![0u8; 320]
                };
                ca.step(&feed);
                if t >= 200 {
                    recent.push(ca.population());
                }
            }
            let avg = recent.iter().sum::<usize>() / recent.len();
            println!("{:>15}: avg live pop over last 40 ticks = {avg} ({:.1}% of volume)",
                preset.name, 100.0 * avg as f64 / volume as f64);
            assert!(avg > 50, "{} nearly died out (avg {avg})", preset.name);
            assert!(avg < volume * 6 / 10, "{} fills the volume (avg {avg})", preset.name);
        }
    }
}
