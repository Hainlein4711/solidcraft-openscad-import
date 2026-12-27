//! Solids with flat faces: the convex hull of points, checked face lists, and their STEP text.

use crate::node::{cross, dot, length, sub, unit};
use std::collections::{HashMap, HashSet};
use std::fmt::Write;

type P3 = [f64; 3];

/// A closed solid. Faces list their corners counter-clockwise seen from outside.
#[derive(Debug, Clone)]
pub struct Solid {
    pub points: Vec<P3>,
    pub faces: Vec<Vec<usize>>,
}

fn normal(points: &[P3], face: &[usize]) -> P3 {
    let mut n = [0.0; 3];
    let o = points[face[0]];
    for w in face.windows(2) {
        let c = cross(sub(points[w[0]], o), sub(points[w[1]], o));
        n = [n[0] + c[0], n[1] + c[1], n[2] + c[2]];
    }
    n
}

fn extent(points: &[P3]) -> f64 {
    (0..3)
        .map(|i| {
            let (lo, hi) = points
                .iter()
                .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), p| (lo.min(p[i]), hi.max(p[i])));
            hi - lo
        })
        .fold(0.0, f64::max)
}

/// Points closer together than the kernel's tolerance become one. Returns each point's new index.
fn weld(points: &[P3]) -> (Vec<P3>, Vec<usize>) {
    const CELL: f64 = 1e-5;
    let mut out: Vec<P3> = Vec::new();
    let mut cells: HashMap<[i64; 3], Vec<usize>> = HashMap::new();
    let mut index = Vec::with_capacity(points.len());
    for p in points {
        let cell = p.map(|x| (x / CELL).round() as i64);
        let mut found = None;
        for dx in -1..=1 {
            for dy in -1..=1 {
                for dz in -1..=1 {
                    let near = cells.get(&[cell[0] + dx, cell[1] + dy, cell[2] + dz]);
                    found = found.or_else(|| {
                        near.and_then(|n| n.iter().copied().find(|i| length(sub(out[*i], *p)) < CELL * 0.5))
                    });
                }
            }
        }
        index.push(found.unwrap_or_else(|| {
            out.push(*p);
            cells.entry(cell).or_default().push(out.len() - 1);
            out.len() - 1
        }));
    }
    (out, index)
}

struct Tri {
    v: [usize; 3],
    n: P3,
    d: f64,
}

impl Tri {
    fn new(points: &[P3], v: [usize; 3]) -> Option<Self> {
        let n = unit(cross(sub(points[v[1]], points[v[0]]), sub(points[v[2]], points[v[0]])))?;
        Some(Self { v, n, d: dot(n, points[v[0]]) })
    }

    fn height(&self, p: P3) -> f64 {
        dot(self.n, p) - self.d
    }
}

/// The convex hull, with the triangles of one plane joined into one face. `None` for points that
/// span no volume.
pub fn convex_hull(points: &[P3]) -> Option<Solid> {
    let (points, _) = weld(points);
    let size = extent(&points);
    let eps = 1e-8 * size.max(1.0);
    let far = |score: &dyn Fn(P3) -> f64| (0..points.len()).max_by(|a, b| score(points[*a]).total_cmp(&score(points[*b])));

    // A first tetrahedron from points far apart.
    let a = far(&|p| p[0])?;
    let b = far(&|p| length(sub(p, points[a])))?;
    let ab = unit(sub(points[b], points[a]))?;
    let c = far(&|p| length(cross(ab, sub(p, points[a]))))?;
    if length(cross(ab, sub(points[c], points[a]))) < 1e-5 {
        return None;
    }
    let base = Tri::new(&points, [a, b, c])?;
    let d = far(&|p| base.height(p).abs())?;
    let h = base.height(points[d]);
    if h.abs() < 1e-5 {
        return None;
    }
    let [a, b] = if h > 0.0 { [b, a] } else { [a, b] };
    let mut tris: Vec<Tri> = Vec::new();
    for v in [[a, b, c], [b, a, d], [c, b, d], [a, c, d]] {
        tris.push(Tri::new(&points, v)?);
    }

    for i in 0..points.len() {
        if [a, b, c, d].contains(&i) {
            continue;
        }
        let p = points[i];
        let seen: Vec<bool> = tris.iter().map(|t| t.height(p) > eps).collect();
        if !seen.contains(&true) {
            continue;
        }
        let mut edges = HashSet::new();
        for (t, _) in tris.iter().zip(&seen).filter(|(_, s)| **s) {
            for k in 0..3 {
                edges.insert((t.v[k], t.v[(k + 1) % 3]));
            }
        }
        let mut rim: Vec<_> = edges.iter().filter(|(u, v)| !edges.contains(&(*v, *u))).copied().collect();
        rim.sort_unstable();
        let mut fresh = Vec::with_capacity(rim.len());
        for (u, v) in rim {
            fresh.push(Tri::new(&points, [u, v, i])?);
        }
        let mut keep = seen.iter().map(|s| !s);
        tris.retain(|_| keep.next().unwrap_or(false));
        tris.extend(fresh);
    }
    merge_planes(points, &tris, size)
}

/// Joins neighbouring triangles that lie in one plane, then drops corners along straight edges.
fn merge_planes(points: Vec<P3>, tris: &[Tri], size: f64) -> Option<Solid> {
    let mut owner = HashMap::new();
    for (i, t) in tris.iter().enumerate() {
        for k in 0..3 {
            owner.insert((t.v[k], t.v[(k + 1) % 3]), i);
        }
    }
    let flat = 1e-7 * size.max(1.0);
    let mut group = vec![usize::MAX; tris.len()];
    // Large triangles first: a plane is best taken from one of them.
    let area = |t: &Tri| length(cross(sub(points[t.v[1]], points[t.v[0]]), sub(points[t.v[2]], points[t.v[0]])));
    let mut order: Vec<usize> = (0..tris.len()).collect();
    order.sort_by(|a, b| area(&tris[*b]).total_cmp(&area(&tris[*a])));
    let mut count = 0;
    for start in order {
        if group[start] != usize::MAX {
            continue;
        }
        let plane = &tris[start];
        let mut open = vec![start];
        group[start] = count;
        while let Some(i) = open.pop() {
            for k in 0..3 {
                let &j = owner.get(&(tris[i].v[(k + 1) % 3], tris[i].v[k]))?;
                let same = tris[j].v.iter().all(|v| plane.height(points[*v]).abs() < flat) && dot(plane.n, tris[j].n) > 0.0;
                if group[j] == usize::MAX && same {
                    group[j] = count;
                    open.push(j);
                }
            }
        }
        count += 1;
    }

    let mut next: Vec<HashMap<usize, usize>> = vec![HashMap::new(); count];
    for (i, t) in tris.iter().enumerate() {
        for k in 0..3 {
            let (u, v) = (t.v[k], t.v[(k + 1) % 3]);
            if owner.get(&(v, u)).is_none_or(|j| group[*j] != group[i]) {
                next[group[i]].insert(u, v);
            }
        }
    }
    let mut faces = Vec::with_capacity(count);
    for map in next {
        let start = *map.keys().min()?;
        let mut face = vec![start];
        let mut at = *map.get(&start)?;
        while at != start {
            face.push(at);
            at = *map.get(&at)?;
            if face.len() > map.len() {
                return None;
            }
        }
        if face.len() != map.len() {
            return None;
        }
        faces.push(face);
    }

    // A corner of only two faces is a point along their common edge.
    let mut uses: HashMap<usize, usize> = HashMap::new();
    for v in faces.iter().flatten() {
        *uses.entry(*v).or_default() += 1;
    }
    for f in &mut faces {
        f.retain(|v| uses.get(v).is_some_and(|n| *n > 2));
    }
    if faces.len() < 4 || faces.iter().any(|f| f.len() < 3) {
        return None;
    }
    Some(Solid { points, faces }.compact())
}

impl Solid {
    /// A solid from a script's own points and faces, in either direction, or why it is none.
    pub fn from_faces(points: &[P3], faces: &[Vec<usize>]) -> Result<Self, &'static str> {
        let (welded, index) = weld(points);
        let flat = 1e-6 * extent(&welded).max(1.0);
        let mut out: Vec<Vec<usize>> = Vec::new();
        for f in faces {
            let mut face: Vec<usize> = Vec::new();
            for v in f {
                let v = *index.get(*v).ok_or("a face names a point that is not there")?;
                if face.last() != Some(&v) {
                    face.push(v);
                }
            }
            while face.len() > 1 && face.first() == face.last() {
                face.pop();
            }
            if face.len() < 3 {
                continue;
            }
            let plane = unit(normal(&welded, &face));
            let bent = plane.is_none_or(|n| {
                face.iter().any(|v| dot(n, sub(welded[*v], welded[face[0]])).abs() > flat)
            });
            if bent && face.len() > 3 {
                for k in 1..face.len() - 1 {
                    out.push(vec![face[0], face[k], face[k + 1]]);
                }
            } else if !bent {
                out.push(face);
            }
        }
        let mut edges = HashSet::new();
        for f in &out {
            for k in 0..f.len() {
                if !edges.insert((f[k], f[(k + 1) % f.len()])) {
                    return Err("two faces run along one edge in the same direction");
                }
            }
        }
        if out.len() < 4 || edges.iter().any(|(u, v)| !edges.contains(&(*v, *u))) {
            return Err("its faces do not close");
        }
        let mut solid = Self {
            points: welded,
            faces: out,
        };
        let volume = solid.volume();
        if volume.abs() < 1e-9 {
            return Err("it has no volume");
        }
        if volume < 0.0 {
            for f in &mut solid.faces {
                f.reverse();
            }
        }
        Ok(solid.compact())
    }

    pub fn volume(&self) -> f64 {
        self.faces
            .iter()
            .map(|f| dot(normal(&self.points, f), self.points[f[0]]) / 6.0)
            .sum()
    }

    /// Without the points no face uses.
    fn compact(mut self) -> Self {
        let mut index = HashMap::new();
        let mut points = Vec::new();
        for v in self.faces.iter_mut().flatten() {
            *v = *index.entry(*v).or_insert_with(|| {
                points.push(self.points[*v]);
                points.len() - 1
            });
        }
        self.points = points;
        self
    }

    /// The solid as a STEP (ISO 10303-21) file, the form in which a design holds imported bodies.
    pub fn to_step(&self) -> String {
        let mut w = StepWriter::default();
        let corners: Vec<_> = self
            .points
            .iter()
            .map(|p| {
                let point = w.triple("CARTESIAN_POINT", *p);
                (point, w.add(format!("VERTEX_POINT('',#{point})")))
            })
            .collect();
        let mut edges: HashMap<(usize, usize), usize> = HashMap::new();
        let mut faces = Vec::with_capacity(self.faces.len());
        for f in &self.faces {
            let mut uses = Vec::with_capacity(f.len());
            for k in 0..f.len() {
                let (u, v) = (f[k], f[(k + 1) % f.len()]);
                let (edge, forward) = match edges.get(&(v, u)) {
                    Some(e) => (*e, ".F."),
                    None => {
                        let along = unit(sub(self.points[v], self.points[u])).unwrap_or([1.0, 0.0, 0.0]);
                        let dir = w.triple("DIRECTION", along);
                        let vector = w.add(format!("VECTOR('',#{dir},1.)"));
                        let line = w.add(format!("LINE('',#{},#{vector})", corners[u].0));
                        let e = w.add(format!("EDGE_CURVE('',#{},#{},#{line},.T.)", corners[u].1, corners[v].1));
                        edges.insert((u, v), e);
                        (e, ".T.")
                    }
                };
                uses.push(w.add(format!("ORIENTED_EDGE('',*,*,#{edge},{forward})")));
            }
            let rim = w.add(format!("EDGE_LOOP('',({}))", refs(&uses)));
            let bound = w.add(format!("FACE_OUTER_BOUND('',#{rim},.T.)"));
            let n = unit(normal(&self.points, f)).unwrap_or([0.0, 0.0, 1.0]);
            let side = sub(self.points[f[1]], self.points[f[0]]);
            // The reference direction must stand square to the normal.
            let x = unit(cross(cross(n, side), n)).unwrap_or([1.0, 0.0, 0.0]);
            let (n, x) = (w.triple("DIRECTION", n), w.triple("DIRECTION", x));
            let place = w.add(format!("AXIS2_PLACEMENT_3D('',#{},#{n},#{x})", corners[f[0]].0));
            let plane = w.add(format!("PLANE('',#{place})"));
            faces.push(w.add(format!("ADVANCED_FACE('',(#{bound}),#{plane},.T.)")));
        }
        let shell = w.add(format!("CLOSED_SHELL('',({}))", refs(&faces)));
        let solid = w.add(format!("MANIFOLD_SOLID_BREP('',#{shell})"));
        let origin = w.triple("CARTESIAN_POINT", [0.0; 3]);
        let place = w.add(format!("AXIS2_PLACEMENT_3D('',#{origin},$,$)"));
        let mm = w.add("(LENGTH_UNIT()NAMED_UNIT(*)SI_UNIT(.MILLI.,.METRE.))".to_string());
        let rad = w.add("(NAMED_UNIT(*)PLANE_ANGLE_UNIT()SI_UNIT($,.RADIAN.))".to_string());
        let sr = w.add("(NAMED_UNIT(*)SI_UNIT($,.STERADIAN.)SOLID_ANGLE_UNIT())".to_string());
        let tol = w.add(format!(
            "UNCERTAINTY_MEASURE_WITH_UNIT(LENGTH_MEASURE(1.E-6),#{mm},'distance_accuracy_value','')"
        ));
        let context = w.add(format!(
            "(GEOMETRIC_REPRESENTATION_CONTEXT(3)GLOBAL_UNCERTAINTY_ASSIGNED_CONTEXT((#{tol}))GLOBAL_UNIT_ASSIGNED_CONTEXT((#{mm},#{rad},#{sr}))REPRESENTATION_CONTEXT('',''))"
        ));
        w.add(format!("ADVANCED_BREP_SHAPE_REPRESENTATION('',(#{place},#{solid}),#{context})"));
        format!(
            "ISO-10303-21;\nHEADER;\nFILE_DESCRIPTION((''),'2;1');\nFILE_NAME('','',(''),(''),'','','');\nFILE_SCHEMA(('AUTOMOTIVE_DESIGN {{ 1 0 10303 214 1 1 1 1 }}'));\nENDSEC;\nDATA;\n{}ENDSEC;\nEND-ISO-10303-21;\n",
            w.text
        )
    }
}

fn refs(ids: &[usize]) -> String {
    ids.iter().map(|i| format!("#{i}")).collect::<Vec<_>>().join(",")
}

#[derive(Default)]
struct StepWriter {
    text: String,
    count: usize,
}

impl StepWriter {
    fn add(&mut self, entity: String) -> usize {
        self.count += 1;
        let _ = writeln!(self.text, "#{}={entity};", self.count);
        self.count
    }

    fn triple(&mut self, kind: &str, p: P3) -> usize {
        let [x, y, z] = p.map(real);
        self.add(format!("{kind}('',({x},{y},{z}))"))
    }
}

/// A STEP real always has a point, and an upper-case exponent.
fn real(x: f64) -> String {
    let s = format!("{:?}", if x == 0.0 { 0.0 } else { x });
    match s.split_once('e') {
        Some((m, e)) if m.contains('.') => format!("{m}E{e}"),
        Some((m, e)) => format!("{m}.E{e}"),
        None => s,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cube(a: f64) -> Vec<P3> {
        (0..8)
            .map(|i| [f64::from(i & 1) * a, f64::from(i >> 1 & 1) * a, f64::from(i >> 2 & 1) * a])
            .collect()
    }

    #[test]
    fn hull_of_a_cube_has_six_faces() {
        let mut p = cube(10.0);
        p.extend([[5.0, 5.0, 5.0], [5.0, 0.0, 0.0], [5.0, 5.0, 10.0]]);
        let s = convex_hull(&p).unwrap();
        assert_eq!((s.faces.len(), s.points.len()), (6, 8));
        assert!((s.volume() - 1000.0).abs() < 1e-9);
    }

    #[test]
    fn hull_of_a_turned_prism_and_a_ball() {
        let turn = crate::node::Affine::rotation([1.0, 2.0, 3.0], 37.0);
        let ring = crate::flat::regular_polygon(5.0, 48);
        let prism: Vec<P3> = ring
            .iter()
            .flat_map(|p| [[p[0], p[1], 0.0], [p[0], p[1], 7.0]])
            .map(|p| turn.point(p))
            .collect();
        let s = convex_hull(&prism).unwrap();
        assert_eq!(s.faces.len(), 50);
        let mut ball = Vec::new();
        for i in 0..20 {
            let (z, r) = (crate::node::cos_deg(9.0 * f64::from(i) + 4.5), crate::node::sin_deg(9.0 * f64::from(i) + 4.5));
            ball.extend(crate::flat::regular_polygon(5.0 * r, 40).iter().map(|p| [p[0], p[1], 5.0 * z]));
        }
        let s = convex_hull(&ball).unwrap();
        assert_eq!(s.faces.len(), 19 * 40 + 2);
        assert!(s.volume() > 0.97 * 523.6 && s.volume() < 523.6);
    }

    #[test]
    fn flat_points_have_no_hull() {
        assert!(convex_hull(&[[0.0; 3], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [1.0, 1.0, 0.0]]).is_none());
        assert!(convex_hull(&[]).is_none());
    }

    #[test]
    fn faces_either_way_round_make_a_solid() {
        let p = cube(2.0);
        let out = vec![vec![0, 2, 3, 1], vec![4, 5, 7, 6], vec![0, 1, 5, 4], vec![1, 3, 7, 5], vec![3, 2, 6, 7], vec![2, 0, 4, 6]];
        assert!((Solid::from_faces(&p, &out).unwrap().volume() - 8.0).abs() < 1e-9);
        let mut inside_out = out.clone();
        inside_out.iter_mut().for_each(|f| f.reverse());
        assert!((Solid::from_faces(&p, &inside_out).unwrap().volume() - 8.0).abs() < 1e-9);
        assert!(Solid::from_faces(&p, &out[1..]).is_err());
        assert!(Solid::from_faces(&p, &[vec![0, 1, 99]]).is_err());
    }

    #[test]
    fn step_reals() {
        assert_eq!([0.0, -0.0, 1e-7, 2.5e-9, 10.0].map(real), ["0.0", "0.0", "1.E-7", "2.5E-9", "10.0"]);
    }
}
