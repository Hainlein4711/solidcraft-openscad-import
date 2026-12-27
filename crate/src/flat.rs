//! Outlines in the plane: discs, polygons, and what `offset`, `hull` and `minkowski` make of them.

use crate::node::{Affine, CsgNode, Report, Roundness, Severity};
use std::f64::consts::TAU;

pub type P2 = [f64; 2];

/// A circle, or a point when `r` is 0.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Disc {
    pub c: P2,
    pub r: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Outline {
    /// The convex hull of the discs, with exact arcs.
    Discs(Vec<Disc>),
    /// Closed polygons; where they overlap, every second one is a hole.
    Loops(Vec<Vec<P2>>),
}

#[derive(Debug, Clone)]
pub enum Tree {
    Leaf(Outline),
    Union(Vec<Tree>),
    Difference(Box<Tree>, Vec<Tree>),
    Intersection(Vec<Tree>),
}

/// One piece of a closed outline, counter-clockwise.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Seg {
    Line(P2, P2),
    Arc { c: P2, a: P2, b: P2 },
}

pub fn signed_area(p: &[P2]) -> f64 {
    (0..p.len())
        .map(|i| {
            let (a, b) = (p[i], p[(i + 1) % p.len()]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f64>()
        * 0.5
}

fn turn(a: P2, b: P2, c: P2) -> f64 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}

fn dist(a: P2, b: P2) -> f64 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

/// Without repeated points; empty when nothing is left to fill.
fn clean(points: &[P2]) -> Vec<P2> {
    let mut out: Vec<P2> = Vec::new();
    for p in points {
        if out.last().is_none_or(|q| dist(*q, *p) > 1e-6) {
            out.push(*p);
        }
    }
    while out.len() > 1 && dist(out[0], out[out.len() - 1]) <= 1e-6 {
        out.pop();
    }
    if out.len() < 3 || signed_area(&out).abs() < 1e-9 {
        out.clear();
    }
    out
}

pub fn is_convex(p: &[P2]) -> bool {
    let n = p.len();
    let sign = signed_area(p).signum();
    let mut total = 0.0;
    for i in 0..n {
        let (a, b, c) = (p[i], p[(i + 1) % n], p[(i + 2) % n]);
        if turn(a, b, c) * sign < -1e-9 {
            return false;
        }
        total += turn(a, b, c).atan2((b[0] - a[0]) * (c[0] - b[0]) + (b[1] - a[1]) * (c[1] - b[1]));
    }
    // A pentagram turns the same way everywhere, but twice around.
    (total.abs() - TAU).abs() < 1e-3
}

/// The convex hull of points, counter-clockwise, without points along its sides.
pub fn hull_points(points: &[P2]) -> Vec<P2> {
    let mut p = points.to_vec();
    p.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    p.dedup_by(|a, b| dist(*a, *b) < 1e-7);
    if p.len() < 3 {
        return Vec::new();
    }
    let half = |points: &mut dyn Iterator<Item = &P2>| {
        let mut chain: Vec<P2> = Vec::new();
        for q in points {
            while chain.len() >= 2 && turn(chain[chain.len() - 2], chain[chain.len() - 1], *q) <= 1e-9 {
                chain.pop();
            }
            chain.push(*q);
        }
        chain.pop();
        chain
    };
    let mut out = half(&mut p.iter());
    out.extend(half(&mut p.iter().rev()));
    clean(&out)
}

pub fn regular_polygon(r: f64, sides: usize) -> Vec<P2> {
    (0..sides)
        .map(|i| {
            let a = 360.0 * i as f64 / sides as f64;
            [r * crate::node::cos_deg(a), r * crate::node::sin_deg(a)]
        })
        .collect()
}

fn at(d: Disc, angle: f64) -> P2 {
    [d.c[0] + d.r * angle.cos(), d.c[1] + d.r * angle.sin()]
}

/// The outline around discs: arcs on the discs and their common tangents.
pub fn hull_discs(discs: &[Disc]) -> Vec<Seg> {
    // Only discs that no other disc covers can touch the outline.
    let mut keep: Vec<Disc> = Vec::new();
    for (i, d) in discs.iter().enumerate() {
        let covered = discs.iter().enumerate().any(|(j, e)| {
            let inside = dist(d.c, e.c) + d.r <= e.r + 1e-7;
            // Of two equal discs the first stays.
            inside && j != i && (j < i || dist(d.c, e.c) + e.r > d.r + 1e-7)
        });
        if !covered {
            keep.push(*d);
        }
    }
    if keep.iter().all(|d| d.r <= 1e-7) {
        let p = hull_points(&keep.iter().map(|d| d.c).collect::<Vec<_>>());
        return (0..p.len()).map(|i| Seg::Line(p[i], p[(i + 1) % p.len()])).collect();
    }
    if let [d] = keep[..] {
        let (a, b) = (at(d, 0.0), [d.c[0] - d.r, d.c[1]]);
        return vec![Seg::Arc { c: d.c, a, b }, Seg::Arc { c: d.c, a: b, b: a }];
    }

    // Roll a line around the discs. An odd start angle keeps it off the symmetric cases.
    const START: f64 = 0.734_567_8;
    let reach = |d: &Disc| d.c[0] * START.cos() + d.c[1] * START.sin() + d.r;
    let Some(first) = (0..keep.len()).max_by(|a, b| reach(&keep[*a]).total_cmp(&reach(&keep[*b]))) else {
        return Vec::new();
    };
    let mut hops: Vec<(f64, usize, usize)> = Vec::new();
    let (mut now, mut angle) = (first, 0.0);
    while hops.len() <= 4 * keep.len() {
        let from = keep[now];
        let mut best: Option<(f64, f64, usize)> = None;
        for (j, to) in keep.iter().enumerate() {
            let d = dist(from.c, to.c);
            if j == now || d < 1e-9 {
                continue;
            }
            let heading = (to.c[1] - from.c[1]).atan2(to.c[0] - from.c[0]);
            let tangent = heading - ((from.r - to.r) / d).clamp(-1.0, 1.0).acos();
            let mut step = (tangent - START - angle).rem_euclid(TAU);
            if step > TAU - 1e-9 {
                step = 0.0;
            }
            let better = best.is_none_or(|(s, far, _)| step < s - 1e-9 || (step < s + 1e-9 && d > far));
            if better {
                best = Some((step, d, j));
            }
        }
        let Some((step, _, next)) = best else { break };
        if angle + step >= TAU {
            break;
        }
        angle += step;
        hops.push((angle + START, now, next));
        now = next;
    }

    let mut out = Vec::new();
    for (k, (leave, disc, next)) in hops.iter().enumerate() {
        let enter = hops[(k + hops.len() - 1) % hops.len()].0;
        let d = keep[*disc];
        let (a, b) = (at(d, enter), at(d, *leave));
        if d.r > 1e-7 && dist(a, b) > 1e-6 {
            out.push(Seg::Arc { c: d.c, a, b });
        }
        let to = at(keep[*next], *leave);
        if dist(b, to) > 1e-6 {
            out.push(Seg::Line(b, to));
        }
    }
    out
}

fn sample_discs(discs: &[Disc], sides: usize) -> Vec<P2> {
    let mut points = Vec::new();
    for d in discs {
        if d.r <= 1e-7 {
            points.push(d.c);
        } else {
            points.extend(regular_polygon(d.r, sides).iter().map(|p| [p[0] + d.c[0], p[1] + d.c[1]]));
        }
    }
    points
}

impl Outline {
    pub fn is_empty(&self) -> bool {
        match self {
            Self::Discs(d) => hull_discs(d).is_empty(),
            Self::Loops(l) => l.iter().all(Vec::is_empty),
        }
    }

    /// The discs whose hull this is, when it is convex.
    pub fn convex(&self) -> Option<Vec<Disc>> {
        match self {
            Self::Discs(d) => Some(d.clone()),
            Self::Loops(l) => match &l[..] {
                [one] if is_convex(one) => Some(one.iter().map(|c| Disc { c: *c, r: 0.0 }).collect()),
                _ => None,
            },
        }
    }

    /// Discs with the same convex hull as this outline.
    pub fn spanning(&self) -> Vec<Disc> {
        match self {
            Self::Discs(d) => d.clone(),
            Self::Loops(l) => l.iter().flatten().map(|c| Disc { c: *c, r: 0.0 }).collect(),
        }
    }

    pub fn polygons(&self, sides: usize) -> Vec<Vec<P2>> {
        match self {
            Self::Discs(d) => {
                let p = hull_points(&sample_discs(d, sides));
                if p.is_empty() { Vec::new() } else { vec![p] }
            }
            Self::Loops(l) => l.clone(),
        }
    }

    fn transformed(&self, m: &Affine) -> Self {
        let map = |p: P2| {
            let q = m.point([p[0], p[1], 0.0]);
            [q[0], q[1]]
        };
        // Only the part in the plane counts, so a circle stays one when that part is a similarity.
        let (x, y) = (m.column(0), m.column(1));
        let s = x[0].hypot(x[1]);
        let round = (s - y[0].hypot(y[1])).abs() < 1e-9 * s.max(1.0)
            && (x[0] * y[0] + x[1] * y[1]).abs() < 1e-9 * (s * s).max(1.0);
        match self {
            Self::Discs(d) if round || d.iter().all(|d| d.r <= 0.0) => {
                Self::Discs(d.iter().map(|d| Disc { c: map(d.c), r: d.r * s }).collect())
            }
            Self::Discs(d) => {
                let p: Vec<P2> = sample_discs(d, 72).into_iter().map(map).collect();
                Self::Loops(Some(hull_points(&p)).filter(|p| !p.is_empty()).into_iter().collect())
            }
            Self::Loops(l) => Self::Loops(
                l.iter()
                    .map(|p| clean(&p.iter().map(|q| map(*q)).collect::<Vec<_>>()))
                    .filter(|p| !p.is_empty())
                    .collect(),
            ),
        }
    }
}

impl Tree {
    pub fn leaves(&self) -> Vec<&Outline> {
        match self {
            Self::Leaf(o) => vec![o],
            Self::Union(t) | Self::Intersection(t) => t.iter().flat_map(Self::leaves).collect(),
            Self::Difference(first, _) => first.leaves(),
        }
    }

    /// Lowest and highest corner of a box around the outline.
    pub fn bounds(&self) -> Option<(P2, P2)> {
        match self {
            Self::Intersection(parts) => {
                let mut all = parts.iter().map(Self::bounds);
                let mut out = all.next()??;
                for b in all {
                    let b = b?;
                    for i in 0..2 {
                        out.0[i] = out.0[i].max(b.0[i]);
                        out.1[i] = out.1[i].min(b.1[i]);
                    }
                }
                (out.0[0] < out.1[0] - 1e-9 && out.0[1] < out.1[1] - 1e-9).then_some(out)
            }
            Self::Difference(first, _) => first.bounds(),
            Self::Union(parts) => parts.iter().filter_map(Self::bounds).reduce(|a, b| {
                let low = |i: usize| a.0[i].min(b.0[i]);
                let high = |i: usize| a.1[i].max(b.1[i]);
                ([low(0), low(1)], [high(0), high(1)])
            }),
            Self::Leaf(o) => {
                let span = o.spanning();
                let edge = |i: usize, sign: f64| {
                    span.iter().map(|d| sign * d.c[i] + d.r).reduce(f64::max).map(|x| sign * x)
                };
                Some(([edge(0, -1.0)?, edge(1, -1.0)?], [edge(0, 1.0)?, edge(1, 1.0)?]))
            }
        }
    }
}

fn union(mut parts: Vec<Tree>) -> Option<Tree> {
    if parts.len() > 1 { Some(Tree::Union(parts)) } else { parts.pop() }
}

/// The outline of `node` moved by `m`, or `None` when it has none.
pub fn flatten(node: &CsgNode, m: &Affine, report: &mut Report) -> Option<Tree> {
    let leaf = |o: Outline| {
        let o = o.transformed(m);
        (!o.is_empty()).then_some(Tree::Leaf(o))
    };
    match node {
        CsgNode::Square { size: [w, h], center } => {
            let [x, y] = if *center { [-w * 0.5, -h * 0.5] } else { [0.0, 0.0] };
            leaf(Outline::Loops(vec![vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]]]))
        }
        CsgNode::Circle { r, round } => leaf(circle(*r, *round)),
        CsgNode::Polygon { loops } => leaf(Outline::Loops(loops.clone())),
        CsgNode::Transform(motion, children) => {
            let inner = m.then_inner(&motion.matrix());
            flatten_all(children, &inner, report)
        }
        CsgNode::Group(children) | CsgNode::Union(children) => flatten_all(children, m, report),
        CsgNode::Difference(children) => {
            let (first, rest) = children.split_first()?;
            let base = flatten(first, m, report)?;
            let tools: Vec<_> = rest.iter().filter_map(|c| flatten(c, m, report)).collect();
            Some(if tools.is_empty() { base } else { Tree::Difference(Box::new(base), tools) })
        }
        CsgNode::Intersection(children) => {
            let parts: Option<Vec<_>> = children.iter().map(|c| flatten(c, m, report)).collect();
            let mut parts = parts?;
            if parts.len() < 2 {
                return parts.pop();
            }
            let tree = Tree::Intersection(parts);
            tree.bounds().is_some().then_some(tree)
        }
        CsgNode::Hull(children) => {
            let all = flatten_all(children, m, report)?;
            note_hull_of_difference(children, report);
            let discs = all.leaves().into_iter().flat_map(Outline::spanning).collect();
            leaf_of(Outline::Discs(discs))
        }
        CsgNode::Minkowski(children) => {
            let parts: Vec<_> = children.iter().filter_map(|c| flatten(c, m, report)).collect();
            let mut sum: Option<Vec<Disc>> = None;
            for p in &parts {
                let convex = match p {
                    Tree::Leaf(o) => o.convex(),
                    _ => None,
                };
                let Some(convex) = convex else {
                    note_minkowski(report);
                    return parts.into_iter().next();
                };
                sum = Some(match sum {
                    None => convex,
                    Some(a) => sum_discs(&a, &convex),
                });
            }
            // The transform's shift belongs to the sum once, not once for each part.
            let extra = parts.len().saturating_sub(1) as f64;
            let shift = m.column(3);
            let discs = sum?
                .into_iter()
                .map(|d| Disc {
                    c: [d.c[0] - extra * shift[0], d.c[1] - extra * shift[1]],
                    r: d.r,
                })
                .collect();
            leaf_of(Outline::Discs(discs))
        }
        CsgNode::Offset {
            amount,
            round,
            children,
        } => {
            // The offset is measured before the transform around it.
            let tree = flatten_all(children, &Affine::IDENTITY, report)?;
            let grown = offset(&tree, *amount, *round, report)?;
            transform_tree(&grown, m)
        }
        _ => {
            report.add(
                Severity::Dropped,
                "Solid inside a flat outline skipped",
                "3D object",
                "linear_extrude(), rotate_extrude() and offset() take flat outlines only.",
                "solid_in_outline",
            );
            None
        }
    }
}

pub fn flatten_all(nodes: &[CsgNode], m: &Affine, report: &mut Report) -> Option<Tree> {
    union(nodes.iter().filter_map(|n| flatten(n, m, report)).collect())
}

fn leaf_of(o: Outline) -> Option<Tree> {
    (!o.is_empty()).then_some(Tree::Leaf(o))
}

fn circle(r: f64, round: Roundness) -> Outline {
    match round.sides {
        Some(n) => Outline::Loops(vec![regular_polygon(r, n)]),
        None => Outline::Discs(vec![Disc { c: [0.0, 0.0], r }]),
    }
}

pub fn sum_discs(a: &[Disc], b: &[Disc]) -> Vec<Disc> {
    a.iter()
        .flat_map(|p| {
            b.iter().map(|q| Disc {
                c: [p.c[0] + q.c[0], p.c[1] + q.c[1]],
                r: p.r + q.r,
            })
        })
        .collect()
}

pub fn note_minkowski(report: &mut Report) {
    report.add(
        Severity::Dropped,
        "minkowski() left out",
        "minkowski",
        "minkowski() works on convex shapes only (boxes, cylinders, spheres, their hulls). Its first object is imported alone.",
        "minkowski_not_convex",
    );
}

/// A hull is worked out from the first object of a `difference()`, which is right unless a cut
/// takes away an outer corner.
pub fn note_hull_of_difference(children: &[CsgNode], report: &mut Report) {
    fn cuts(n: &CsgNode) -> bool {
        matches!(n, CsgNode::Difference(c) if c.len() > 1)
            || matches!(n, CsgNode::Intersection(c) if c.len() > 1)
            || n.children().iter().any(cuts)
    }
    if children.iter().any(cuts) {
        report.add(
            Severity::Dropped,
            "Cuts inside hull() ignored",
            "hull",
            "The hull goes around the uncut objects. Check it where a cut takes away an outer corner.",
            "hull_of_cut",
        );
    }
}

fn transform_tree(tree: &Tree, m: &Affine) -> Option<Tree> {
    let all = |parts: &[Tree]| -> Vec<Tree> { parts.iter().filter_map(|t| transform_tree(t, m)).collect() };
    match tree {
        Tree::Leaf(o) => leaf_of(o.transformed(m)),
        Tree::Union(parts) => union(all(parts)),
        Tree::Difference(first, rest) => Some(Tree::Difference(Box::new(transform_tree(first, m)?), all(rest))),
        Tree::Intersection(parts) => Some(Tree::Intersection(all(parts))),
    }
}

fn offset(tree: &Tree, by: f64, round: bool, report: &mut Report) -> Option<Tree> {
    if by == 0.0 {
        return Some(tree.clone());
    }
    match tree {
        Tree::Leaf(o) => offset_leaf(o, by, round),
        Tree::Union(parts) if by > 0.0 => {
            union(parts.iter().filter_map(|t| offset(t, by, round, report)).collect())
        }
        Tree::Difference(first, rest) => {
            let base = offset(first, by, round, report)?;
            let tools: Vec<_> = rest.iter().filter_map(|t| offset(t, -by, round, report)).collect();
            Some(if tools.is_empty() { base } else { Tree::Difference(Box::new(base), tools) })
        }
        _ => {
            report.add(
                Severity::Dropped,
                "offset() left out",
                "offset",
                "An inward offset of joined outlines, or an offset of an intersection, is not supported. The outline is imported without it.",
                "offset_skipped",
            );
            Some(tree.clone())
        }
    }
}

fn offset_leaf(o: &Outline, by: f64, round: bool) -> Option<Tree> {
    if let Outline::Discs(discs) = o {
        let least = discs.iter().map(|d| d.r).fold(f64::INFINITY, f64::min);
        if least + by >= 0.0 && (round || discs.len() == 1) {
            return leaf_of(Outline::Discs(discs.iter().map(|d| Disc { c: d.c, r: d.r + by }).collect()));
        }
    }
    if round
        && by > 0.0
        && let Some(discs) = o.convex()
    {
        return leaf_of(Outline::Discs(discs.iter().map(|d| Disc { c: d.c, r: d.r + by }).collect()));
    }
    let loops = o.polygons(72);
    if let [one] = &loops[..]
        && is_convex(one)
    {
        let moved = if by < 0.0 { inset(one, -by) } else { miter(one, by) };
        return leaf_of(Outline::Loops(vec![moved]));
    }
    if !round {
        let moved = loops
            .iter()
            .map(|p| {
                // A hole shrinks when the outline grows.
                let hole = depth(p, &loops) % 2 == 1;
                clean(&miter(p, if hole { -by } else { by }))
            })
            .filter(|p| signed_area(p) > 0.0)
            .collect();
        return leaf_of(Outline::Loops(moved));
    }
    // Round: the outline and a band of the offset's width along its edge, exact for any polygon.
    let mut band = Vec::new();
    let w = by.abs();
    for p in &loops {
        for i in 0..p.len() {
            let (a, b) = (p[i], p[(i + 1) % p.len()]);
            band.push(Tree::Leaf(Outline::Discs(vec![Disc { c: a, r: w }, Disc { c: b, r: w }])));
        }
    }
    let base = Tree::Leaf(Outline::Loops(loops));
    Some(if by > 0.0 {
        band.insert(0, base);
        Tree::Union(band)
    } else {
        Tree::Difference(Box::new(base), band)
    })
}

fn reversed(p: &[P2]) -> Vec<P2> {
    p.iter().rev().copied().collect()
}

/// Every side of a counter-clockwise polygon moved out by `by`, the corners kept sharp.
fn miter(p: &[P2], by: f64) -> Vec<P2> {
    let p = if signed_area(p) < 0.0 { reversed(p) } else { p.to_vec() };
    let n = p.len();
    let normal = |a: P2, b: P2| {
        let l = dist(a, b).max(1e-12);
        [(b[1] - a[1]) / l, (a[0] - b[0]) / l]
    };
    (0..n)
        .map(|i| {
            let (u, v) = (normal(p[(i + n - 1) % n], p[i]), normal(p[i], p[(i + 1) % n]));
            let k = by / (1.0 + u[0] * v[0] + u[1] * v[1]).max(0.05);
            [p[i][0] + k * (u[0] + v[0]), p[i][1] + k * (u[1] + v[1])]
        })
        .collect()
}

/// A convex polygon with every side moved in by `by`: cut by each moved side in turn.
fn inset(p: &[P2], by: f64) -> Vec<P2> {
    let p = if signed_area(p) < 0.0 { reversed(p) } else { p.to_vec() };
    let mut out = p.clone();
    for i in 0..p.len() {
        let (a, b) = (p[i], p[(i + 1) % p.len()]);
        let l = dist(a, b).max(1e-12);
        let height = |q: P2| turn(a, b, q) / l - by;
        let mut next = Vec::new();
        for k in 0..out.len() {
            let (s, e) = (out[k], out[(k + 1) % out.len()]);
            let (hs, he) = (height(s), height(e));
            if hs >= 0.0 {
                next.push(s);
            }
            if (hs > 0.0 && he < 0.0) || (hs < 0.0 && he > 0.0) {
                let t = hs / (hs - he);
                next.push([s[0] + t * (e[0] - s[0]), s[1] + t * (e[1] - s[1])]);
            }
        }
        out = next;
    }
    clean(&out)
}

fn contains(p: &[P2], q: P2) -> bool {
    let mut inside = false;
    for i in 0..p.len() {
        let (a, b) = (p[i], p[(i + 1) % p.len()]);
        if (a[1] > q[1]) != (b[1] > q[1]) && q[0] < (b[0] - a[0]) * (q[1] - a[1]) / (b[1] - a[1]) + a[0] {
            inside = !inside;
        }
    }
    inside
}

/// How many of the other loops go around this one.
fn depth(p: &[P2], loops: &[Vec<P2>]) -> usize {
    let probe = [
        (p[0][0] + p[1][0]) * 0.5,
        (p[0][1] + p[1][1]) * 0.5,
    ];
    loops.iter().filter(|q| q.as_slice() != p && contains(q, probe)).count()
}

/// Loops sorted into pieces: each an outer loop and the holes right inside it.
pub fn pieces(loops: &[Vec<P2>]) -> Vec<(Vec<P2>, Vec<Vec<P2>>)> {
    let depths: Vec<_> = loops.iter().map(|p| depth(p, loops)).collect();
    let mut out = Vec::new();
    for (p, d) in loops.iter().zip(&depths) {
        if d % 2 == 1 {
            continue;
        }
        let holes = loops
            .iter()
            .zip(&depths)
            .filter(|(q, e)| **e == d + 1 && contains(p, [(q[0][0] + q[1][0]) * 0.5, (q[0][1] + q[1][1]) * 0.5]))
            .map(|(q, _)| q.clone())
            .collect();
        out.push((p.clone(), holes));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f64::consts::PI;

    fn area(segs: &[Seg]) -> f64 {
        segs.iter()
            .map(|s| match *s {
                Seg::Line(a, b) => (a[0] * b[1] - b[0] * a[1]) * 0.5,
                Seg::Arc { c, a, b } => {
                    let r = dist(c, a);
                    let from = (a[1] - c[1]).atan2(a[0] - c[0]);
                    let sweep = ((b[1] - c[1]).atan2(b[0] - c[0]) - from).rem_euclid(TAU);
                    0.5 * (r * r * sweep + c[0] * (b[1] - a[1]) - c[1] * (b[0] - a[0]))
                }
            })
            .sum()
    }

    fn d(x: f64, y: f64, r: f64) -> Disc {
        Disc { c: [x, y], r }
    }

    #[test]
    fn hull_of_equal_discs_is_a_slot_or_rounded_plate() {
        let slot = hull_discs(&[d(0.0, 0.0, 5.0), d(20.0, 0.0, 5.0)]);
        assert_eq!(slot.len(), 4);
        assert!((area(&slot) - (200.0 + 25.0 * PI)).abs() < 1e-6);
        let plate = hull_discs(&[d(0.0, 0.0, 2.0), d(30.0, 0.0, 2.0), d(30.0, 10.0, 2.0), d(0.0, 10.0, 2.0)]);
        assert_eq!(plate.len(), 8);
        assert!((area(&plate) - (300.0 + 2.0 * 80.0 + 4.0 * PI)).abs() < 1e-6);
    }

    #[test]
    fn hull_of_unequal_discs_and_points() {
        // A point 10 from the centre of a disc of radius 6: tangents of length 8.
        let drop = hull_discs(&[d(0.0, 0.0, 6.0), d(10.0, 0.0, 0.0), d(1.0, 1.0, 2.0)]);
        assert_eq!(drop.len(), 3);
        let half = (6.0f64 / 10.0).acos();
        assert!((area(&drop) - (48.0 + 36.0 * (PI - half))).abs() < 1e-6);
        let covered = hull_discs(&[d(0.0, 0.0, 6.0), d(1.0, 0.0, 2.0), d(0.0, 0.0, 6.0)]);
        assert!((area(&covered) - 36.0 * PI).abs() < 1e-6);
    }

    #[test]
    fn offsets() {
        let square = Outline::Loops(vec![vec![[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]]]);
        let flat = |t: Option<Tree>| match t {
            Some(Tree::Leaf(Outline::Discs(d))) => area(&hull_discs(&d)),
            Some(Tree::Leaf(Outline::Loops(l))) => signed_area(&l[0]).abs(),
            other => panic!("{other:?}"),
        };
        assert!((flat(offset_leaf(&square, 2.0, true)) - (100.0 + 80.0 + 4.0 * PI)).abs() < 1e-6);
        assert!((flat(offset_leaf(&square, 2.0, false)) - 196.0).abs() < 1e-6);
        assert!((flat(offset_leaf(&square, -2.0, true)) - 36.0).abs() < 1e-6);
        assert!(offset_leaf(&square, -5.0, true).is_none());
    }

    #[test]
    fn holes_belong_to_the_loop_around_them() {
        let ring = |a: f64| vec![[-a, -a], [a, -a], [a, a], [-a, a]];
        let found = pieces(&[ring(10.0), ring(8.0), ring(3.0)]);
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].1, [ring(8.0)]);
        assert!(found[1].1.is_empty());
    }

    #[test]
    fn a_star_is_not_convex() {
        let star: Vec<_> = (0..5).map(|i| regular_polygon(5.0, 5)[i * 2 % 5]).collect();
        assert!(!is_convex(&star));
        assert!(is_convex(&regular_polygon(5.0, 5)));
    }
}
