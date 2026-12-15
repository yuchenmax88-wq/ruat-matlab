//! A bounded level set on a frozen, rectangular, physical-coordinate grid.
//! Every contributing quadrilateral has four original normal observations.
//! We split from its low-time/low-distance corner to its opposite corner
//! and use a linear interpolant on each triangle, not a bilinear saddle.
use std::collections::{HashMap, HashSet};

pub const MAX_CONTOUR_POINTS: usize = 8192;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContourError {
    Grid,
    Level,
    Precision,
}

impl std::fmt::Display for ContourError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Grid => "contour needs a finite ordered 2D grid of at most 8192 source cells",
            Self::Level => "contour requires one finite level (no overflow or underflow to zero)",
            Self::Precision => {
                "contour positions collapse at binary64 precision; no partial result"
            }
        })
    }
}

impl std::error::Error for ContourError {}

/// One endpoint has an exact vertex (a == b), or is an interior point of
/// the same ordered original edge in every adjacent triangle.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContourEndpoint {
    pub a: usize,
    pub b: usize,
    pub fraction: f64,
    pub x: f64,
    pub y: f64,
}

impl ContourEndpoint {
    fn key(self) -> (usize, usize) {
        (self.a, self.b)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ContourSegment {
    pub row: usize,
    pub column: usize,
    pub path: usize,
    pub first: ContourEndpoint,
    pub last: ContourEndpoint,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ContourReport {
    pub level: f64,
    pub eligible_quads: usize,
    pub masked_quads: usize,
    pub plateau_triangles: usize,
    pub paths: usize,
    pub segments: Vec<ContourSegment>,
}

pub fn parse_contour_level(text: &str) -> Result<f64, ContourError> {
    let value = text.parse::<f64>().map_err(|_| ContourError::Level)?;
    if !value.is_finite()
        || value == 0.0
            && text
                .split(['e', 'E'])
                .next()
                .is_some_and(|s| s.bytes().any(|b| (b'1'..=b'9').contains(&b)))
    {
        return Err(ContourError::Level);
    }
    Ok(value)
}

// v is bracketed by a and b. Halve all arguments only if their difference
// overflows, so ordinary adjacent/subnormal scales do not lose a bit there.
fn ratio(v: f64, a: f64, b: f64) -> f64 {
    let d = b - a;
    if d.is_finite() {
        (v - a) / d
    } else {
        (v * 0.5 - a * 0.5) / (b * 0.5 - a * 0.5)
    }
}

fn axis(samples: &[f64]) -> Result<Vec<f64>, ContourError> {
    if samples.len() < 2
        || !samples.iter().all(|v| v.is_finite())
        || samples.windows(2).any(|p| p[0] >= p[1])
    {
        return Err(ContourError::Grid);
    }
    let a = samples[0];
    let b = samples[samples.len() - 1];
    let norm: Vec<_> = samples.iter().map(|&v| ratio(v, a, b)).collect();
    if norm.windows(2).any(|p| p[0] >= p[1]) {
        return Err(ContourError::Precision);
    }
    Ok(norm)
}

struct Layout<'a> {
    x: Vec<f64>,
    y: Vec<f64>,
    values: &'a [Option<f64>],
    level: f64,
}

impl Layout<'_> {
    fn coordinates(&self, i: usize) -> (f64, f64) {
        (self.x[i % self.x.len()], self.y[i / self.x.len()])
    }

    fn vertex(&self, a: usize) -> ContourEndpoint {
        let (x, y) = self.coordinates(a);
        ContourEndpoint {
            a,
            b: a,
            fraction: 0.0,
            x,
            y,
        }
    }

    fn edge(&self, a: usize, b: usize) -> Result<ContourEndpoint, ContourError> {
        let (a, b) = (a.min(b), a.max(b));
        let f = ratio(self.level, self.values[a].unwrap(), self.values[b].unwrap());
        if !(0.0 < f && f < 1.0) {
            return Err(ContourError::Precision);
        }
        let (ax, ay) = self.coordinates(a);
        let (bx, by) = self.coordinates(b);
        let project = |a: f64, b: f64| {
            let v = (b - a).mul_add(f, a);
            if a != b && !(a.min(b) < v && v < a.max(b)) {
                Err(ContourError::Precision)
            } else {
                Ok(v)
            }
        };
        Ok(ContourEndpoint {
            a,
            b,
            fraction: f,
            x: project(ax, bx)?,
            y: project(ay, by)?,
        })
    }
}

fn root(parent: &mut [usize], mut u: usize) -> usize {
    while parent[u] != u {
        parent[u] = parent[parent[u]];
        u = parent[u];
    }
    u
}

// Only strictly interior crossings on the very same source edge connect
// paths. Exact-level vertices terminate a path even if two curves touch
// there, so a point contact cannot bridge a masked region or a saddle.
fn stitch(segments: &mut [ContourSegment]) -> usize {
    let mut links = HashMap::new();
    let mut parent: Vec<_> = (0..segments.len()).collect();
    for (i, seg) in segments.iter().enumerate() {
        for p in [seg.first, seg.last] {
            if p.a != p.b
                && let Some(j) = links.insert(p.key(), i)
            {
                let l = root(&mut parent, i);
                let r = root(&mut parent, j);
                parent[l.max(r)] = l.min(r);
            }
        }
    }
    let mut path = HashMap::new();
    for (i, seg) in segments.iter_mut().enumerate() {
        let next = path.len();
        seg.path = *path.entry(root(&mut parent, i)).or_insert(next);
    }
    path.len()
}

/// Values are row-major by increasing distance, then increasing time.
/// None includes missing, threshold-suspect and estimated cells.
pub fn contours(
    times: &[f64],
    distances: &[f64],
    values: &[Option<f64>],
    level: f64,
) -> Result<ContourReport, ContourError> {
    let nx = times.len();
    let ny = distances.len();
    if !(2..=512).contains(&nx)
        || !(2..=256).contains(&ny)
        || nx * ny > MAX_CONTOUR_POINTS
        || nx * ny != values.len()
        || !values.iter().flatten().all(|v| v.is_finite())
    {
        return Err(ContourError::Grid);
    }
    if !level.is_finite() {
        return Err(ContourError::Level);
    }
    let g = Layout {
        x: axis(times)?,
        y: axis(distances)?,
        values,
        level,
    };
    let mut out = ContourReport {
        level,
        eligible_quads: 0,
        masked_quads: 0,
        plateau_triangles: 0,
        paths: 0,
        segments: Vec::new(),
    };
    // Physical identities, not coordinate tolerances; prevents double
    // emitting the same exact-level grid edge from adjacent cells.
    let mut exact_edges = HashSet::new();
    for row in 0..ny - 1 {
        for column in 0..nx - 1 {
            let a = row * nx + column;
            let b = a + 1;
            let c = a + nx;
            let d = c + 1;
            if [a, b, c, d].into_iter().any(|i| values[i].is_none()) {
                out.masked_quads += 1;
                continue;
            }
            out.eligible_quads += 1;
            for tri in [[a, b, d], [a, d, c]] {
                let mut points = [g.vertex(tri[0]); 2];
                let mut count = 0;
                let equal = tri.map(|i| values[i].unwrap() == level);
                if equal == [true; 3] {
                    out.plateau_triangles += 1;
                    continue;
                }
                for i in 0..3 {
                    if equal[i] {
                        points[count] = g.vertex(tri[i]);
                        count += 1;
                    }
                }
                for i in 0..3 {
                    let j = (i + 1) % 3;
                    if !equal[i]
                        && !equal[j]
                        && (values[tri[i]].unwrap() < level) != (values[tri[j]].unwrap() < level)
                    {
                        points[count] = g.edge(tri[i], tri[j])?;
                        count += 1;
                    }
                }
                if count != 2 {
                    continue; // isolated exact-level vertex, or no crossing
                }
                let [first, last] = points;
                if first.a == first.b
                    && last.a == last.b
                    && !exact_edges.insert((first.a.min(last.a), first.a.max(last.a)))
                {
                    continue;
                }
                if first.x == last.x && first.y == last.y {
                    return Err(ContourError::Precision);
                }
                out.segments.push(ContourSegment {
                    row,
                    column,
                    path: 0,
                    first,
                    last,
                });
            }
        }
    }
    out.paths = stitch(&mut out.segments);
    Ok(out)
}
