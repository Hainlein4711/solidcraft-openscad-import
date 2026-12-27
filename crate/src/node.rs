//! The solids and outlines an OpenSCAD script describes, before they become SolidCraft features.

/// A 3 x 4 matrix: the linear part and the translation of a transform.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Affine(pub [[f64; 4]; 3]);

impl Affine {
    pub const IDENTITY: Self = Self([
        [1.0, 0.0, 0.0, 0.0],
        [0.0, 1.0, 0.0, 0.0],
        [0.0, 0.0, 1.0, 0.0],
    ]);

    pub fn translation(v: [f64; 3]) -> Self {
        let mut m = Self::IDENTITY;
        for (row, x) in m.0.iter_mut().zip(v) {
            row[3] = x;
        }
        m
    }

    pub fn scaling(f: [f64; 3]) -> Self {
        let mut m = Self::IDENTITY;
        for i in 0..3 {
            m.0[i][i] = f[i];
        }
        m
    }

    /// From three columns and an origin.
    pub fn frame(x: [f64; 3], y: [f64; 3], z: [f64; 3], origin: [f64; 3]) -> Self {
        let row = |i: usize| [x[i], y[i], z[i], origin[i]];
        Self([row(0), row(1), row(2)])
    }

    pub fn rotation(axis: [f64; 3], degrees: f64) -> Self {
        let Some([x, y, z]) = unit(axis) else {
            return Self::IDENTITY;
        };
        let (s, c) = (sin_deg(degrees), cos_deg(degrees));
        let t = 1.0 - c;
        Self([
            [t * x * x + c, t * x * y - s * z, t * x * z + s * y, 0.0],
            [t * x * y + s * z, t * y * y + c, t * y * z - s * x, 0.0],
            [t * x * z - s * y, t * y * z + s * x, t * z * z + c, 0.0],
        ])
    }

    pub fn mirror(normal: [f64; 3]) -> Self {
        let Some(n) = unit(normal) else {
            return Self::IDENTITY;
        };
        let mut m = Self::IDENTITY;
        for i in 0..3 {
            for j in 0..3 {
                m.0[i][j] -= 2.0 * n[i] * n[j];
            }
        }
        m
    }

    /// `self` after `inner`.
    pub fn then_inner(&self, inner: &Self) -> Self {
        let mut out = [[0.0; 4]; 3];
        for (i, row) in out.iter_mut().enumerate() {
            for (j, cell) in row.iter_mut().enumerate() {
                *cell = (0..3).map(|k| self.0[i][k] * inner.0[k][j]).sum::<f64>();
            }
            row[3] += self.0[i][3];
        }
        Self(out)
    }

    pub fn point(&self, p: [f64; 3]) -> [f64; 3] {
        self.0.map(|r| r[0] * p[0] + r[1] * p[1] + r[2] * p[2] + r[3])
    }

    pub fn column(&self, j: usize) -> [f64; 3] {
        self.0.map(|r| r[j])
    }

    pub fn determinant(&self) -> f64 {
        dot(self.column(0), cross(self.column(1), self.column(2)))
    }

    pub fn inverse(&self) -> Option<Self> {
        let det = self.determinant();
        if det.abs() < 1e-12 || !det.is_finite() {
            return None;
        }
        let (a, b, c) = (self.column(0), self.column(1), self.column(2));
        let rows = [cross(b, c), cross(c, a), cross(a, b)].map(|r| r.map(|x| x / det));
        let t = self.column(3);
        Some(Self(rows.map(|r| [r[0], r[1], r[2], -dot(r, t)])))
    }

    /// The uniform scale of a transform that keeps shapes similar (a mirror included).
    pub fn similarity(&self) -> Option<f64> {
        let cols = [self.column(0), self.column(1), self.column(2)];
        let s = length(cols[0]);
        let same = cols.iter().all(|c| (length(*c) - s).abs() < 1e-7 * s.max(1.0));
        let square = dot(cols[0], cols[1]).abs() + dot(cols[1], cols[2]).abs() + dot(cols[0], cols[2]).abs()
            < 1e-7 * (s * s).max(1.0);
        (s > 1e-9 && same && square).then_some(s)
    }
}

pub fn dot(a: [f64; 3], b: [f64; 3]) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

pub fn cross(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}

pub fn sub(a: [f64; 3], b: [f64; 3]) -> [f64; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

pub fn length(a: [f64; 3]) -> f64 {
    dot(a, a).sqrt()
}

pub fn unit(a: [f64; 3]) -> Option<[f64; 3]> {
    let l = length(a);
    (l > 1e-12 && l.is_finite()).then(|| a.map(|x| x / l))
}

/// Exact at the multiples of 90 degrees, where `f64` radians are not.
pub fn sin_deg(d: f64) -> f64 {
    let r = d.rem_euclid(360.0);
    if r == 0.0 || r == 180.0 {
        0.0
    } else if r == 90.0 {
        1.0
    } else if r == 270.0 {
        -1.0
    } else if r == 30.0 || r == 150.0 {
        0.5
    } else if r == 210.0 || r == 330.0 {
        -0.5
    } else {
        d.to_radians().sin()
    }
}

pub fn cos_deg(d: f64) -> f64 {
    let r = d.rem_euclid(360.0);
    if r == 0.0 || r == 90.0 || r == 180.0 || r == 270.0 || r == 60.0 || r == 120.0 || r == 240.0 || r == 300.0 {
        sin_deg(r + 90.0)
    } else {
        d.to_radians().cos()
    }
}

/// How round a circle is: smooth, or a polygon because `$fn` asks for few sides.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Roundness {
    /// `Some` when `$fn` is low enough that the script means a polygon (a hexagon for a nut).
    pub sides: Option<usize>,
    /// The sides OpenSCAD itself would give the circle.
    pub fragments: usize,
}

#[derive(Debug, Clone)]
pub enum Motion {
    Translate([f64; 3]),
    RotateEuler([f64; 3]),
    RotateAxis { angle: f64, axis: [f64; 3] },
    Scale([f64; 3]),
    Mirror([f64; 3]),
    Matrix(Affine),
}

impl Motion {
    pub fn matrix(&self) -> Affine {
        match self {
            Self::Translate(v) => Affine::translation(*v),
            Self::RotateEuler(a) => Affine::rotation([0.0, 0.0, 1.0], a[2])
                .then_inner(&Affine::rotation([0.0, 1.0, 0.0], a[1]))
                .then_inner(&Affine::rotation([1.0, 0.0, 0.0], a[0])),
            Self::RotateAxis { angle, axis } => Affine::rotation(*axis, *angle),
            Self::Scale(f) => Affine::scaling(*f),
            Self::Mirror(n) => Affine::mirror(*n),
            Self::Matrix(m) => *m,
        }
    }
}

#[derive(Debug, Clone)]
pub enum CsgNode {
    Cube {
        size: [f64; 3],
        center: bool,
    },
    Cylinder {
        h: f64,
        r1: f64,
        r2: f64,
        center: bool,
        round: Roundness,
    },
    Sphere {
        r: f64,
        round: Roundness,
    },
    Polyhedron {
        points: Vec<[f64; 3]>,
        faces: Vec<Vec<usize>>,
    },
    Square {
        size: [f64; 2],
        center: bool,
    },
    Circle {
        r: f64,
        round: Roundness,
    },
    /// Closed loops; where loops overlap, every second one is a hole.
    Polygon {
        loops: Vec<Vec<[f64; 2]>>,
    },
    LinearExtrude {
        height: f64,
        center: bool,
        twist: f64,
        slices: Option<usize>,
        scale: [f64; 2],
        children: Vec<CsgNode>,
    },
    RotateExtrude {
        angle: f64,
        start: f64,
        children: Vec<CsgNode>,
    },
    Offset {
        amount: f64,
        round: bool,
        children: Vec<CsgNode>,
    },
    Transform(Motion, Vec<CsgNode>),
    /// What one statement (a loop, a module call) makes: separate bodies that count as one object.
    Group(Vec<CsgNode>),
    Union(Vec<CsgNode>),
    Difference(Vec<CsgNode>),
    Intersection(Vec<CsgNode>),
    Hull(Vec<CsgNode>),
    Minkowski(Vec<CsgNode>),
}

impl CsgNode {
    pub fn children(&self) -> &[CsgNode] {
        match self {
            Self::LinearExtrude { children, .. }
            | Self::RotateExtrude { children, .. }
            | Self::Offset { children, .. }
            | Self::Transform(_, children)
            | Self::Group(children)
            | Self::Union(children)
            | Self::Difference(children)
            | Self::Intersection(children)
            | Self::Hull(children)
            | Self::Minkowski(children) => children,
            _ => &[],
        }
    }

    /// Whether this is a flat outline; `None` when it holds no geometry at all.
    pub fn is_flat(&self) -> Option<bool> {
        match self {
            Self::Cube { .. }
            | Self::Cylinder { .. }
            | Self::Sphere { .. }
            | Self::Polyhedron { .. }
            | Self::LinearExtrude { .. }
            | Self::RotateExtrude { .. } => Some(false),
            Self::Square { .. } | Self::Circle { .. } | Self::Polygon { .. } | Self::Offset { .. } => Some(true),
            _ => self.children().iter().find_map(Self::is_flat),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Severity {
    /// Something of the script is missing from the design.
    Dropped,
    /// Built, but not exactly as a SolidCraft user might expect.
    Info,
}

#[derive(Debug, Clone)]
pub struct LossWarning {
    pub severity: Severity,
    pub title: String,
    pub subject: String,
    pub message: String,
    pub code: &'static str,
}

/// The import report's entries. Repeats of one problem are counted, not listed again.
#[derive(Debug, Default)]
pub struct Report {
    pub items: Vec<LossWarning>,
    pub skipped: usize,
}

impl Report {
    pub fn add(&mut self, severity: Severity, title: &str, subject: &str, message: &str, code: &'static str) {
        if severity == Severity::Dropped {
            self.skipped += 1;
        }
        let known = self.items.iter().any(|w| w.code == code && w.subject == subject);
        if !known && self.items.len() < 32 {
            self.items.push(LossWarning {
                severity,
                title: title.to_string(),
                subject: subject.to_string(),
                message: message.to_string(),
                code,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inverse_undoes_a_transform() {
        let m = Motion::RotateEuler([30.0, 45.0, 60.0])
            .matrix()
            .then_inner(&Affine::translation([1.0, 2.0, 3.0]))
            .then_inner(&Affine::scaling([2.0, 2.0, 2.0]));
        let p = [4.0, -5.0, 6.0];
        let back = m.inverse().unwrap().point(m.point(p));
        assert!(length(sub(back, p)) < 1e-9);
        assert!((m.similarity().unwrap() - 2.0).abs() < 1e-9);
        assert!(Affine::scaling([1.0, 2.0, 1.0]).similarity().is_none());
    }
}
