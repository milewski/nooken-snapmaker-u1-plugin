//! Deposit beads on a bounded grid, then extract the outside with surface nets.
//! All coordinates here are millimetres. Only exterior faces use the mesh budget.
use super::gcode::Line;

type Point = [f32; 3];
const AIR: u8 = 255;
const MAX_GRID_CELLS: usize = 8_000_000;
const MAX_TRIANGLES: usize = 75_000;
const MAX_VERTICES: usize = 40_000;
const MIN_PITCH: f32 = 0.04;

#[derive(Default)]
pub(super) struct Mesh {
    pub positions: Vec<Point>,
    pub normals: Vec<Point>,
    pub tools: Vec<u8>,
    pub triangles: Vec<[u32; 3]>,
    pub print_bounds: [Point; 2],
}

pub(super) fn build(lines: &[Line]) -> Option<Mesh> {
    let mut min = [f32::INFINITY; 3];
    let mut max = [f32::NEG_INFINITY; 3];
    for line in lines {
        for axis in 0..2 {
            min[axis] = min[axis].min(line.a[axis].min(line.b[axis]) - line.width / 2.);
            max[axis] = max[axis].max(line.a[axis].max(line.b[axis]) + line.width / 2.);
        }
        min[2] = min[2].min(line.z - line.height);
        max[2] = max[2].max(line.z);
    }
    let span = std::array::from_fn::<_, 3, _>(|i| max[i] - min[i]);
    let [x, y, z] = span;
    let longest = x.max(y).max(z);
    if !(0.05..=400.).contains(&longest) {
        return None;
    }
    let mut pitch = ((x * y + y * z + z * x) / 17500.)
        .sqrt()
        .max(longest / 360.)
        .max(MIN_PITCH);
    let mut work = 150_000_000usize;
    let mut grid_work = MAX_GRID_CELLS * 2;
    let mut best = None;
    for _ in 0..7 {
        let dims = span.map(|size| (size / pitch).ceil() as usize + 4);
        let cells = dims.iter().product();
        if cells > MAX_GRID_CELLS || cells > grid_work {
            if best.is_some() {
                break;
            }
            pitch *= 1.32;
            continue;
        }
        grid_work -= cells;
        let mut grid = Grid {
            dims,
            pitch,
            cells: vec![0; cells],
            origin: std::array::from_fn(|i| (min[i] + max[i] - (dims[i] - 1) as f32 * pitch) / 2.),
        };
        if !lines
            .iter()
            .all(|line| grid.deposit(line, &mut work).is_some())
        {
            break;
        }
        grid.outside();
        if let Some(mesh) = grid.surface() {
            // The original pitch estimates a solid box. Refine sparse models
            // against their measured exterior cost instead of undersampling them.
            let density = (mesh.triangles.len() as f32 / MAX_TRIANGLES as f32)
                .max(mesh.positions.len() as f32 / MAX_VERTICES as f32);
            best = Some(mesh);
            if density >= 0.83 || pitch <= MIN_PITCH {
                break;
            }
            pitch = (pitch * (density / 0.9).sqrt().clamp(0.74, 0.94)).max(MIN_PITCH);
        } else if best.is_some() {
            break;
        } else {
            // Open interiors or complex patterns may cost more than a box.
            pitch *= 1.32;
        }
    }
    if let Some(mesh) = &mut best {
        mesh.print_bounds = [min, max];
        mesh.finish();
    }
    best
}

struct Grid {
    dims: [usize; 3],
    pitch: f32,
    origin: Point,
    cells: Vec<u8>,
}

impl Grid {
    fn deposit(&mut self, line: &Line, work: &mut usize) -> Option<()> {
        let [w, h, d] = self.dims;
        let p = self.pitch;
        let x = (line.a[0] - self.origin[0]) / p;
        let y = (line.a[1] - self.origin[1]) / p;
        let dx = (line.b[0] - line.a[0]) / p;
        let dy = (line.b[1] - line.a[1]) / p;
        let len2 = (dx * dx + dy * dy).max(1e-10);
        // Keep shells continuous even when the layer or wall is thinner than one cell.
        let r = (line.width / (2. * p)).max(0.76);
        let z = (line.z - line.height / 2. - self.origin[2]) / p;
        let half = (line.height / (2. * p)).max(0.501);
        let bottom = (z - half).ceil().max(1.) as usize;
        let top = ((z + half).floor() as usize).min(d - 2);
        // Split long diagonals so work follows the path, not its bounding box.
        let steps = (dx.abs().max(dy.abs()) / 6.).ceil().max(1.) as usize;
        for step in 0..steps {
            let range = |a: f32, delta: f32, limit: usize| {
                let start = a + delta * step as f32 / steps as f32;
                let end = start + delta / steps as f32;
                (start.min(end) - r).ceil().max(1.) as usize
                    ..=((start.max(end) + r).floor() as usize).min(limit - 2)
            };
            let xs = range(x, dx, w);
            let ys = range(y, dy, h);
            let span = |range: &std::ops::RangeInclusive<usize>| {
                (range.end() + 1).saturating_sub(*range.start())
            };
            *work = work.checked_sub(span(&xs) * span(&ys) * (top + 1).saturating_sub(bottom))?;
            for j in ys {
                for i in xs.clone() {
                    let (u, v) = (i as f32 - x, j as f32 - y);
                    let t = ((u * dx + v * dy) / len2).clamp(0., 1.);
                    if (u - t * dx).powi(2) + (v - t * dy).powi(2) <= r * r {
                        for k in bottom..=top {
                            self.cells[(k * h + j) * w + i] = line.tool + 1;
                        }
                    }
                }
            }
        }
        Some(())
    }

    fn outside(&mut self) {
        let [w, h, _] = self.dims;
        // The empty border connects every outside row. Wrapped neighbours at
        // its edges are also exterior, so no coordinate checks are needed.
        let mut todo = vec![0usize];
        self.cells[0] = AIR;
        while let Some(i) = todo.pop() {
            for step in [1, w, w * h] {
                for j in [i.wrapping_sub(step), i + step] {
                    if let Some(cell) = self.cells.get_mut(j)
                        && *cell == 0
                    {
                        *cell = AIR;
                        todo.push(j);
                    }
                }
            }
        }
    }

    fn surface(&self) -> Option<Mesh> {
        let [w, h, d] = self.dims;
        let mut mesh = Mesh::default();
        let strides = [1, w, w * h];
        let mut ids = vec![0u32; 2 * w * h];
        let corners = [0, 1, w, w + 1, w * h, w * h + 1, w * h + w, w * h + w + 1];
        for z in 0..d - 1 {
            for y in 0..h - 1 {
                for x in 0..w - 1 {
                    let i = x + w * (y + h * z);
                    let cube = corners.map(|offset| self.cells[i + offset]);
                    if !cube.contains(&AIR) || cube.iter().all(|&c| c == AIR) {
                        continue;
                    }
                    if mesh.positions.len() >= MAX_VERTICES
                        || mesh.triangles.len() >= MAX_TRIANGLES - 6
                    {
                        return None;
                    }
                    // Average the midpoints of edges that cross the surface.
                    let mut sum = [0.; 3];
                    let mut count = 0.;
                    let mut tool = 0;
                    for a in 0..8 {
                        if cube[a] == AIR {
                            continue;
                        }
                        for axis in [1, 2, 4] {
                            if cube[a ^ axis] != AIR {
                                continue;
                            }
                            tool = cube[a] - 1;
                            count += 1.;
                            for (j, s) in sum.iter_mut().enumerate() {
                                *s += if axis == (1 << j) {
                                    0.5
                                } else {
                                    ((a >> j) & 1) as f32
                                };
                            }
                        }
                    }
                    let coord = |v: usize, axis: usize| {
                        (v as f32 + sum[axis] / count - (self.dims[axis] - 1) as f32 / 2.)
                            * self.pitch
                    };
                    let id = mesh.positions.len() as u32;
                    mesh.positions
                        .push([coord(x, 0), coord(z, 2), -coord(y, 1)]);
                    mesh.tools.push(tool);
                    ids[i % (2 * w * h)] = id;
                    // Emit a quad once all four cells sharing an edge exist.
                    for axis in 0..3 {
                        if (cube[0] == AIR) == (cube[1 << axis] == AIR) {
                            continue;
                        }
                        let u = strides[(axis + 1) % 3];
                        let v = strides[(axis + 2) % 3];
                        let at = |delta| ids[(i - delta) % (2 * w * h)];
                        let (a, b) = if cube[0] == AIR { (v, u) } else { (u, v) };
                        mesh.triangles.push([id, at(a), at(u + v)]);
                        mesh.triangles.push([id, at(u + v), at(b)]);
                    }
                }
            }
        }
        if mesh.triangles.is_empty() {
            return None;
        }
        Some(mesh)
    }
}

impl Mesh {
    fn finish(&mut self) {
        // Relax the voxel stair steps, keeping sharp-edged objects close to their bounds.
        for _ in 0..3 {
            let mut sums = vec![[0.; 4]; self.positions.len()];
            for face in &self.triangles {
                for edge in 0..3 {
                    let dst = &mut sums[face[edge] as usize];
                    let src = self.positions[face[(edge + 1) % 3] as usize];
                    for i in 0..3 {
                        dst[i] += src[i]
                    }
                    dst[3] += 1.;
                }
            }
            for (p, sum) in self.positions.iter_mut().zip(sums) {
                for i in 0..3 {
                    p[i] = 0.5 * (p[i] + sum[i] / sum[3].max(1.));
                }
            }
        }
        self.normals.resize(self.positions.len(), [0.; 3]);
        for face in &self.triangles {
            let [a, b, c] = face.map(|id| self.positions[id as usize]);
            for i in 0..3 {
                let (j, k) = ((i + 1) % 3, (i + 2) % 3);
                let n = (b[j] - a[j]) * (c[k] - a[k]) - (b[k] - a[k]) * (c[j] - a[j]);
                for &id in face {
                    self.normals[id as usize][i] += n;
                }
            }
        }
        for n in &mut self.normals {
            let len = n[0].hypot(n[1]).hypot(n[2]);
            *n = if len > 0. {
                n.map(|v| v / len)
            } else {
                [0., 1., 0.]
            };
        }
    }
}
