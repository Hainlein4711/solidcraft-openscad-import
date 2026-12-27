use crate::flat::{self, Disc, Outline, P2, Seg, Tree, flatten_all};
use crate::node::{Affine, CsgNode, LossWarning, Motion, Report, Roundness, Severity, cross, dot, length, sub, unit};
use crate::solid::{Solid, convex_hull};
use serde_json::{Map, Value, json};
use std::f64::consts::{PI, TAU};

#[derive(Debug, Clone)]
pub struct ImportOptions {
    pub default_scale: f64,
    pub merge_top_level: bool,
    pub max_loop_iterations: usize,
    pub default_color: String,
    /// Up to this `$fn`, a circle is the polygon OpenSCAD makes of it.
    pub polygon_max_sides: usize,
    /// The most sides a round part of a faceted hull gets.
    pub hull_segments: usize,
}

impl Default for ImportOptions {
    fn default() -> Self {
        Self {
            default_scale: 1.0,
            merge_top_level: false,
            max_loop_iterations: 256,
            default_color: "amber".to_string(),
            polygon_max_sides: 8,
            hull_segments: 32,
        }
    }
}

impl ImportOptions {
    pub fn from_json(v: &Value) -> Self {
        let mut o = Self::default();
        if let Some(n) = v.get("default_scale").and_then(Value::as_f64) {
            o.default_scale = n.clamp(0.01, 100.0);
        }
        if let Some(b) = v.get("merge_top_level").and_then(Value::as_bool) {
            o.merge_top_level = b;
        }
        if let Some(n) = v.get("max_loop_iterations").and_then(Value::as_u64) {
            o.max_loop_iterations = (n as usize).clamp(16, 2000);
        }
        if let Some(s) = v.get("default_color").and_then(Value::as_str) {
            o.default_color = s.to_string();
        }
        if let Some(n) = v.get("polygon_max_sides").and_then(Value::as_u64) {
            o.polygon_max_sides = (n as usize).min(64);
        }
        if let Some(n) = v.get("hull_segments").and_then(Value::as_u64) {
            o.hull_segments = (n as usize).clamp(8, 96);
        }
        o
    }

    fn rgb(&self) -> [u8; 3] {
        match self.default_color.as_str() {
            "steel" => [140, 150, 165],
            "blue" => [55, 118, 185],
            "green" => [34, 128, 68],
            "charcoal" => [52, 58, 64],
            _ => [225, 172, 42], // OpenSCAD amber
        }
    }
}

fn round6(v: f64) -> f64 {
    (v * 1_000_000.0).round() / 1_000_000.0
}

fn fmt(v: f64) -> String {
    format!("{}", round6(v))
}

/// How an outline becomes a solid.
enum Sweep {
    /// Along the frame's z axis, from `z0` to `z1`.
    Straight { frame: Affine, z0: f64, z1: f64 },
    /// Around the z axis, ending at the x axis.
    Around { angle: f64 },
    /// In steps that turn and scale the outline.
    Stepped { z0: f64, height: f64, twist: f64, scale: [f64; 2], slices: Option<usize> },
}

/// A circle in space, `sides` as OpenSCAD would draw it.
struct Ring {
    frame: Affine,
    z: f64,
    disc: Disc,
    sides: usize,
}

struct Ball {
    frame: Affine,
    r: f64,
    sides: usize,
}

/// What a hull goes around.
#[derive(Default)]
struct Cloud {
    points: Vec<[f64; 3]>,
    rings: Vec<Ring>,
    balls: Vec<Ball>,
}

/// A hull that keeps its true curves.
enum Round {
    Prism { frame: Affine, z0: f64, z1: f64, discs: Vec<Disc> },
    /// The half outline (x is the radius, y the height) and the frame it turns in.
    Turned { frame: Affine, half: Vec<Seg> },
}

type Bounds = ([f64; 3], [f64; 3]);

struct Emitter {
    features: Vec<Value>,
    next_id: u64,
    body_counter: usize,
    scale: f64,
    hull_segments: usize,
    report: Report,
}

impl Emitter {
    fn new(opts: &ImportOptions, report: Report) -> Self {
        Self {
            features: Vec::new(),
            next_id: 1,
            body_counter: 0,
            scale: opts.default_scale,
            hull_segments: opts.hull_segments,
            report,
        }
    }

    fn fresh_body(&mut self) -> String {
        self.body_counter += 1;
        format!("scad_{}", self.body_counter)
    }

    /// Adds a feature named `label` with its id behind it, and returns the id.
    fn push(&mut self, label: &str, mut feature: Value) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        feature["id"] = json!(id);
        feature["name"] = json!(format!("{label}{id}"));
        feature["suppressed"] = json!(false);
        self.features.push(feature);
        id
    }

    /// Adds a feature that makes one new body, and returns the body's name.
    fn push_body(&mut self, label: &str, mut feature: Value) -> Vec<String> {
        let name = self.fresh_body();
        feature["body_names"] = json!([name]);
        self.push(label, feature);
        vec![name]
    }

    fn lengths(&self, v: [f64; 3]) -> [f64; 3] {
        v.map(|x| round6(x * self.scale))
    }

    // ---- Objects ---------------------------------------------------------------------------

    fn emit_node(&mut self, node: &CsgNode) -> Vec<String> {
        match node {
            CsgNode::Cube { size, center } => {
                let size = self.lengths(*size);
                let corner = if *center { size.map(|s| round6(-s * 0.5)) } else { [0.0; 3] };
                self.push_body(
                    "Box",
                    json!({
                        "type": "box",
                        "corner": corner,
                        "length": fmt(size[0]),
                        "width": fmt(size[1]),
                        "height": fmt(size[2]),
                        "operation": "new_body"
                    }),
                )
            }
            CsgNode::Cylinder { h, r1, r2, center, round } => self.emit_cylinder(*h, [*r1, *r2], *center, *round),
            CsgNode::Sphere { r, round } => {
                if round.sides.is_some() {
                    return self.emit_facets("Sphere", &ball_points(*r, round.fragments));
                }
                self.push_body(
                    "Sphere",
                    json!({
                        "type": "sphere",
                        "center": [0.0, 0.0, 0.0],
                        "radius": fmt(r * self.scale),
                        "operation": "new_body"
                    }),
                )
            }
            CsgNode::Polyhedron { points, faces } => match Solid::from_faces(points, faces) {
                Ok(solid) if solid.faces.len() <= MAX_FACES => self.emit_solid("Polyhedron", &solid),
                Ok(solid) => self.refuse_polyhedron(&format!("it has {} faces, more than {MAX_FACES}", solid.faces.len())),
                Err(why) => self.refuse_polyhedron(why),
            },
            CsgNode::Square { .. } | CsgNode::Circle { .. } | CsgNode::Polygon { .. } | CsgNode::Offset { .. } => {
                self.report.add(
                    Severity::Dropped,
                    "Flat outline skipped",
                    "2D object",
                    "Only solids are imported. Give the outline a height with linear_extrude().",
                    "flat_object",
                );
                Vec::new()
            }
            CsgNode::LinearExtrude {
                height,
                center,
                twist,
                slices,
                scale,
                children,
            } => {
                let Some(tree) = flatten_all(children, &Affine::IDENTITY, &mut self.report) else {
                    return Vec::new();
                };
                let z0 = if *center { -height * 0.5 } else { 0.0 };
                let sweep = if *twist == 0.0 && *scale == [1.0, 1.0] {
                    Sweep::Straight {
                        frame: Affine::IDENTITY,
                        z0,
                        z1: z0 + height,
                    }
                } else {
                    Sweep::Stepped {
                        z0,
                        height: *height,
                        twist: *twist,
                        scale: *scale,
                        slices: *slices,
                    }
                };
                self.emit_tree(&tree, &sweep, 0.0)
            }
            CsgNode::RotateExtrude { angle, start, children } => {
                let Some(tree) = flatten_all(children, &Affine::IDENTITY, &mut self.report) else {
                    return Vec::new();
                };
                let bodies = self.emit_tree(&tree, &Sweep::Around { angle: angle.abs() }, 0.0);
                // The revolve ends at the x axis; OpenSCAD's starts there.
                let from = if angle.abs() < 360.0 { start + angle.max(0.0) } else { 0.0 };
                self.rotate(&bodies, [0.0, 0.0, 1.0], from);
                bodies
            }
            CsgNode::Transform(motion, children) => {
                let bodies = self.emit_list(children);
                self.emit_motion(motion, bodies)
            }
            CsgNode::Group(children) => self.emit_list(children),
            CsgNode::Union(children) => {
                let bodies = self.emit_list(children);
                self.combine_union(bodies)
            }
            CsgNode::Difference(children) => {
                let Some((first, rest)) = children.split_first() else {
                    return Vec::new();
                };
                let bodies = self.emit_node(first);
                let Some(target) = self.combine_union(bodies).pop() else {
                    return Vec::new();
                };
                let tools = self.emit_list(rest);
                self.combine("Difference", &target, tools, "cut");
                vec![target]
            }
            CsgNode::Intersection(children) => {
                // Objects that do not meet leave nothing, and SolidCraft has no empty body.
                if bounds(node, &Affine::IDENTITY).is_none() {
                    return Vec::new();
                }
                let mut target: Option<String> = None;
                for ch in children {
                    let emitted = self.emit_node(ch);
                    let Some(body) = self.combine_union(emitted).pop() else {
                        continue;
                    };
                    match &target {
                        None => target = Some(body),
                        Some(t) => self.combine("Intersect", &t.clone(), vec![body], "intersect"),
                    }
                }
                target.into_iter().collect()
            }
            CsgNode::Hull(children) => self.emit_hull(node, children),
            CsgNode::Minkowski(children) => self.emit_minkowski(children),
        }
    }

    fn refuse_polyhedron(&mut self, why: &str) -> Vec<String> {
        self.report.add(
            Severity::Dropped,
            "polyhedron() skipped",
            "polyhedron",
            &format!("The polyhedron is not a closed solid SolidCraft can build: {why}."),
            "polyhedron_skipped",
        );
        Vec::new()
    }

    fn emit_list(&mut self, nodes: &[CsgNode]) -> Vec<String> {
        nodes.iter().flat_map(|n| self.emit_node(n)).collect()
    }

    fn combine(&mut self, label: &str, target: &str, tools: Vec<String>, operation: &str) {
        if tools.is_empty() {
            return;
        }
        self.push(
            label,
            json!({
                "type": "combine",
                "target": target,
                "tools": tools,
                "operation": operation,
                "keep_tools": false
            }),
        );
    }

    fn combine_union(&mut self, mut bodies: Vec<String>) -> Vec<String> {
        if bodies.len() > 1 {
            let tools = bodies.split_off(1);
            self.combine("Union", &bodies[0].clone(), tools, "join");
        }
        bodies
    }

    fn emit_cylinder(&mut self, h: f64, r: [f64; 2], center: bool, round: Roundness) -> Vec<String> {
        let z0 = if center { -h * 0.5 } else { 0.0 };
        let straight = (r[0] - r[1]).abs() < 1e-9;
        if let Some(sides) = round.sides {
            if straight {
                let outline = Outline::Loops(vec![flat::regular_polygon(r[0], sides)]);
                let sweep = Sweep::Straight {
                    frame: Affine::IDENTITY,
                    z0,
                    z1: z0 + h,
                };
                return self.emit_leaf(&outline, &sweep, 0.0);
            }
            let ring = |r: f64, z: f64| flat::regular_polygon(r, sides).into_iter().map(move |p| [p[0], p[1], z]);
            let points: Vec<_> = ring(r[0], z0).chain(ring(r[1], z0 + h)).collect();
            return self.emit_facets("Pyramid", &points);
        }
        // A cone stands on its wider end: SolidCraft wants a radius there.
        let (base, up, wide, narrow) = if r[0] >= r[1] {
            (z0, 1.0, r[0], r[1])
        } else {
            (z0 + h, -1.0, r[1], r[0])
        };
        let mut feature = json!({
            "base": self.lengths([0.0, 0.0, base]),
            "axis": [0.0, 0.0, up],
            "radius": fmt(wide * self.scale),
            "height": fmt(h * self.scale),
            "operation": "new_body"
        });
        if straight {
            feature["type"] = json!("cylinder");
            return self.push_body("Cylinder", feature);
        }
        feature["type"] = json!("cone");
        feature["top_radius"] = json!(fmt(narrow * self.scale));
        self.push_body("Cone", feature)
    }

    // ---- Transforms ------------------------------------------------------------------------

    fn emit_motion(&mut self, motion: &Motion, bodies: Vec<String>) -> Vec<String> {
        if bodies.is_empty() {
            return bodies;
        }
        match motion {
            Motion::Translate(v) => self.translate(&bodies, *v),
            Motion::RotateEuler(a) => {
                self.rotate(&bodies, [1.0, 0.0, 0.0], a[0]);
                self.rotate(&bodies, [0.0, 1.0, 0.0], a[1]);
                self.rotate(&bodies, [0.0, 0.0, 1.0], a[2]);
            }
            Motion::RotateAxis { angle, axis } => self.rotate(&bodies, *axis, *angle),
            Motion::Mirror(n) => return self.mirror(bodies, *n),
            Motion::Scale(f) => return self.scale_bodies(bodies, *f),
            Motion::Matrix(m) => return self.emit_matrix(m, bodies),
        }
        bodies
    }

    fn translate(&mut self, bodies: &[String], v: [f64; 3]) {
        let v = self.lengths(v);
        if bodies.is_empty() || v == [0.0; 3] {
            return;
        }
        self.push("Move", json!({"type": "move", "bodies": bodies, "translate": v.map(fmt)}));
    }

    fn rotate(&mut self, bodies: &[String], axis: [f64; 3], degrees: f64) {
        let degrees = degrees % 360.0;
        let Some(axis) = unit(axis) else {
            return;
        };
        if bodies.is_empty() || degrees.abs() < 1e-7 {
            return;
        }
        self.push(
            "Rotate",
            json!({
                "type": "move",
                "bodies": bodies,
                "translate": ["0", "0", "0"],
                "rotate_axis": axis,
                "origin": [0.0, 0.0, 0.0],
                // More digits than a length: a far corner moves by the angle's error times its distance.
                "angle": format!("{degrees:.10} deg")
            }),
        );
    }

    /// SolidCraft mirrors a copy, so the original goes.
    fn mirror(&mut self, bodies: Vec<String>, normal: [f64; 3]) -> Vec<String> {
        let Some(n) = unit(normal) else {
            return bodies;
        };
        let (x, y) = square_to(n);
        let copies: Vec<String> = bodies.iter().map(|_| self.fresh_body()).collect();
        self.push(
            "Mirror",
            json!({
                "type": "mirror",
                "features": [],
                "plane": {"type": "custom", "plane": {"origin": [0.0, 0.0, 0.0], "x_dir": x, "y_dir": y}},
                "bodies": bodies,
                "body_names": copies
            }),
        );
        self.push("Remove", json!({"type": "remove", "bodies": bodies}));
        copies
    }

    fn scale_bodies(&mut self, bodies: Vec<String>, factors: [f64; 3]) -> Vec<String> {
        if factors.iter().any(|f| f.abs() < 1e-6) {
            self.push("Remove", json!({"type": "remove", "bodies": bodies}));
            self.report.add(
                Severity::Dropped,
                "Object scaled to nothing skipped",
                "scale",
                "scale() with a factor of 0 leaves no solid.",
                "scale_zero",
            );
            return Vec::new();
        }
        if factors.iter().any(|f| (f.abs() - 1.0).abs() > 1e-9) {
            self.push(
                "Scale",
                json!({
                    "type": "scale",
                    "bodies": bodies,
                    "origin": [0.0, 0.0, 0.0],
                    "factor": "1",
                    "factors": factors.map(|f| format!("{}", f.abs()))
                }),
            );
        }
        let mut bodies = bodies;
        for i in 0..3 {
            if factors[i] < 0.0 {
                let mut n = [0.0; 3];
                n[i] = 1.0;
                bodies = self.mirror(bodies, n);
            }
        }
        bodies
    }

    /// `multmatrix()`: a scale along the axes, then a rotation, then a shift.
    fn emit_matrix(&mut self, m: &Affine, bodies: Vec<String>) -> Vec<String> {
        let columns = [m.column(0), m.column(1), m.column(2)];
        let mut factors = columns.map(length);
        let square = (0..3).all(|i| {
            let j = (i + 1) % 3;
            dot(columns[i], columns[j]).abs() < 1e-6 * (factors[i] * factors[j]).max(1e-9)
        });
        if !square {
            self.report.add(
                Severity::Dropped,
                "Skewing multmatrix() left out",
                "multmatrix",
                "The matrix skews the object, which SolidCraft has no feature for. Only its shift is imported.",
                "multmatrix_skew",
            );
            self.translate(&bodies, m.column(3));
            return bodies;
        }
        if m.determinant() < 0.0 {
            factors[2] = -factors[2];
        }
        let bodies = self.scale_bodies(bodies, factors);
        let turn = |j: usize| columns[j].map(|x| x / factors[j]);
        if factors.iter().all(|f| f.abs() >= 1e-6) {
            self.place(&bodies, &Affine::frame(turn(0), turn(1), turn(2), m.column(3)));
        }
        bodies
    }

    /// Moves bodies by a rotation and a shift.
    fn place(&mut self, bodies: &[String], m: &Affine) {
        let r = &m.0;
        let cos = ((r[0][0] + r[1][1] + r[2][2] - 1.0) * 0.5).clamp(-1.0, 1.0);
        let twice = [r[2][1] - r[1][2], r[0][2] - r[2][0], r[1][0] - r[0][1]];
        let angle = (length(twice) * 0.5).atan2(cos).to_degrees();
        // Half a turn has no sense of rotation; its axis is a column of R + 1.
        let axis = if angle > 179.9 {
            (0..3)
                .map(|j| {
                    let mut c = m.column(j);
                    c[j] += 1.0;
                    c
                })
                .max_by(|a, b| length(*a).total_cmp(&length(*b)))
                .unwrap_or(twice)
        } else {
            twice
        };
        self.rotate(bodies, axis, angle);
        self.translate(bodies, m.column(3));
    }

    // ---- Outlines --------------------------------------------------------------------------

    /// `margin` lengthens the tools of a cut, so that no two end faces lie on each other.
    fn emit_tree(&mut self, tree: &Tree, sweep: &Sweep, margin: f64) -> Vec<String> {
        match tree {
            Tree::Leaf(o) => self.emit_leaf(o, sweep, margin),
            Tree::Union(parts) => {
                let bodies = parts.iter().flat_map(|t| self.emit_tree(t, sweep, margin)).collect();
                self.combine_union(bodies)
            }
            Tree::Difference(first, rest) => {
                let bodies = self.emit_tree(first, sweep, margin);
                let Some(target) = self.combine_union(bodies).pop() else {
                    return Vec::new();
                };
                let tools = rest.iter().flat_map(|t| self.emit_tree(t, sweep, margin + 1.0)).collect();
                self.combine("Difference", &target, tools, "cut");
                vec![target]
            }
            Tree::Intersection(parts) => {
                let mut target: Option<String> = None;
                for t in parts {
                    let bodies = self.emit_tree(t, sweep, margin);
                    let Some(body) = self.combine_union(bodies).pop() else {
                        continue;
                    };
                    match &target {
                        None => target = Some(body),
                        Some(t) => self.combine("Intersect", &t.clone(), vec![body], "intersect"),
                    }
                }
                target.into_iter().collect()
            }
        }
    }

    fn emit_leaf(&mut self, outline: &Outline, sweep: &Sweep, margin: f64) -> Vec<String> {
        if let Sweep::Stepped { .. } = sweep {
            return self.emit_stepped(outline, sweep, margin);
        }
        let mut bodies = Vec::new();
        match outline {
            Outline::Discs(discs) => bodies.extend(self.emit_outlines(&[flat::hull_discs(discs)], sweep, margin)),
            Outline::Loops(loops) => {
                for (outer, holes) in flat::pieces(loops) {
                    let all: Vec<_> = std::iter::once(&outer).chain(&holes).map(|p| segments(p)).collect();
                    bodies.extend(self.emit_outlines(&all, sweep, margin));
                }
            }
        }
        bodies
    }

    /// One sketch with an outer loop and its holes, extruded or revolved.
    fn emit_outlines(&mut self, loops: &[Vec<Seg>], sweep: &Sweep, margin: f64) -> Vec<String> {
        let (frame, feature) = match sweep {
            Sweep::Straight { frame, z0, z1 } => {
                let low = frame.point([0.0, 0.0, z0 - margin]);
                (
                    Affine::frame(frame.column(0), frame.column(1), frame.column(2), low),
                    json!({
                        "type": "extrude",
                        "extent": {
                            "distance": fmt((z1 - z0 + 2.0 * margin) * self.scale),
                            "convention": "total_distance",
                            "direction": "positive"
                        }
                    }),
                )
            }
            Sweep::Around { angle } => {
                let ends = |s: &Seg| match *s {
                    Seg::Line(a, b) => [a[0], b[0]],
                    Seg::Arc { c, a, b } => {
                        // An arc reaches past its ends only where it runs over the circle's side.
                        let r = (a[0] - c[0]).hypot(a[1] - c[1]);
                        let from = (a[1] - c[1]).atan2(a[0] - c[0]);
                        let turn = |angle: f64| (angle - from).rem_euclid(TAU);
                        let sweep = turn((b[1] - c[1]).atan2(b[0] - c[0]));
                        let side = |angle: f64, x: f64| if turn(angle) < sweep { x } else { a[0] };
                        [side(PI, c[0] - r).min(b[0]), side(0.0, c[0] + r).max(b[0])]
                    }
                };
                let xs: Vec<f64> = loops.iter().flatten().flat_map(ends).collect();
                if xs.iter().any(|x| *x < -1e-6) && xs.iter().any(|x| *x > 1e-6) {
                    self.report.add(
                        Severity::Dropped,
                        "rotate_extrude() across the axis skipped",
                        "rotate_extrude",
                        "The outline lies on both sides of the axis. OpenSCAD refuses it too.",
                        "revolve_across_axis",
                    );
                    return Vec::new();
                }
                // Sketch y is the world's z, and the sketch looks along +y.
                let upright = Affine::frame([1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, -1.0, 0.0], [0.0; 3]);
                (upright, json!({"type": "revolve", "angle": format!("{} deg", round6(*angle))}))
            }
            Sweep::Stepped { .. } => return Vec::new(),
        };
        self.emit_sketch_solid(loops, &frame, feature)
    }

    fn emit_sketch_solid(&mut self, loops: &[Vec<Seg>], frame: &Affine, mut feature: Value) -> Vec<String> {
        let origin = self.lengths(frame.column(3));
        let level = frame.column(0) == [1.0, 0.0, 0.0] && frame.column(1) == [0.0, 1.0, 0.0];
        let plane = if level && origin == [0.0; 3] {
            json!({"type": "origin", "name": "XY"})
        } else {
            json!({"type": "custom", "plane": {"origin": origin, "x_dir": frame.column(0), "y_dir": frame.column(1)}})
        };
        let sketch = self.push("Sketch", json!({"type": "sketch", "plane": plane, "sketch": sketch_json(loops, self.scale)}));
        feature["sketch"] = json!(sketch);
        feature["profiles"] = json!({"type": "drawn_material"});
        feature["operation"] = json!("new_body");
        if feature["type"] == "revolve" {
            feature["axis"] = json!({"type": "sketch_axis", "axis": "y"});
            feature["convention"] = json!("sketch_normal");
            return self.push_body("Revolve", feature);
        }
        self.push_body("Extrude", feature)
    }

    /// `linear_extrude()` with `twist` or `scale`: flat faces between turned copies of the outline.
    fn emit_stepped(&mut self, outline: &Outline, sweep: &Sweep, margin: f64) -> Vec<String> {
        let Sweep::Stepped {
            z0,
            height,
            twist,
            scale,
            slices,
        } = sweep
        else {
            return Vec::new();
        };
        // A longer tool turns on at the same rate. One that also scales keeps its length.
        let (mut z0, mut height, mut twist) = (*z0, *height, *twist);
        let mut offset = 0.0;
        if *scale == [1.0, 1.0] && margin > 0.0 {
            let rate = twist / height;
            z0 -= margin;
            height += 2.0 * margin;
            twist = rate * height;
            offset = rate * margin;
        }
        let even = (scale[0] - scale[1]).abs() < 1e-9;
        if let Outline::Discs(discs) = outline
            && let [Disc { c, r }] = discs[..]
            && c == [0.0, 0.0]
            && even
        {
            // A twist does not show on a circle around the axis.
            let smooth = Roundness {
                sides: None,
                fragments: 0,
            };
            let bodies = self.emit_cylinder(height, [r, r * scale[0]], false, smooth);
            self.translate(&bodies, [0.0, 0.0, z0]);
            return bodies;
        }
        let loops = outline.polygons(self.hull_segments);
        let sides: usize = loops.iter().map(Vec::len).sum();
        let wanted = slices.unwrap_or((twist.abs() / 6.0).ceil() as usize).max(1);
        let steps = if twist == 0.0 && even {
            1
        } else {
            wanted.min((MAX_STEP_FACES / (2 * sides.max(1))).max(1))
        };
        if steps < wanted && twist != 0.0 {
            self.report.add(
                Severity::Info,
                "Twist made in fewer steps",
                "linear_extrude(twist)",
                &format!("The twist has {steps} steps instead of {wanted}, so that SolidCraft can work with the body."),
                "twist_steps",
            );
        }
        let start = Affine::rotation([0.0, 0.0, 1.0], offset);
        let turned = |p: &[P2]| -> Vec<P2> {
            let turn = |q: &P2| start.point([q[0], q[1], 0.0]);
            p.iter().map(|q| [turn(q)[0], turn(q)[1]]).collect()
        };
        let mut out = Vec::new();
        for (outer, holes) in flat::pieces(&loops) {
            let mut bodies = Vec::new();
            for p in std::iter::once(&outer).chain(&holes) {
                let (points, faces) = stepped_faces(&turned(p), z0, height, twist, *scale, steps);
                match Solid::from_faces(&points, &faces) {
                    Ok(solid) => bodies.extend(self.emit_solid("Extrude", &solid)),
                    Err(why) => {
                        self.refuse_polyhedron(why);
                    }
                }
            }
            if !bodies.is_empty() {
                let tools = bodies.split_off(1);
                self.combine("Difference", &bodies[0].clone(), tools, "cut");
                out.extend(bodies);
            }
        }
        out
    }

    // ---- Hulls and flat-faced solids -------------------------------------------------------

    fn emit_solid(&mut self, label: &str, solid: &Solid) -> Vec<String> {
        let mut solid = solid.clone();
        for p in &mut solid.points {
            *p = p.map(|x| x * self.scale);
        }
        self.push_body(
            label,
            json!({
                "type": "import",
                "file": format!("{}.step", label.to_lowercase()),
                "step": solid.to_step()
            }),
        )
    }

    fn emit_facets(&mut self, label: &str, points: &[[f64; 3]]) -> Vec<String> {
        match convex_hull(points) {
            Some(solid) => self.emit_solid(label, &solid),
            None => Vec::new(),
        }
    }

    fn emit_hull(&mut self, node: &CsgNode, children: &[CsgNode]) -> Vec<String> {
        if node.is_flat() == Some(true) {
            return self.emit_node(&CsgNode::Square {
                size: [1.0; 2],
                center: false,
            });
        }
        if let Some(only) = lone_convex(children) {
            return self.emit_node(only);
        }
        flat::note_hull_of_difference(children, &mut self.report);
        let mut cloud = Cloud::default();
        for ch in children {
            self.collect(ch, &Affine::IDENTITY, &mut cloud);
        }
        self.emit_cloud("Hull", &cloud)
    }

    fn emit_cloud(&mut self, label: &str, cloud: &Cloud) -> Vec<String> {
        match cloud.round() {
            Some(Round::Prism { frame, z0, z1, discs }) => {
                let sweep = Sweep::Straight { frame, z0, z1 };
                self.emit_outlines(&[flat::hull_discs(&discs)], &sweep, 0.0)
            }
            Some(Round::Turned { frame, half }) => {
                let bodies = self.emit_outlines(&[half], &Sweep::Around { angle: 360.0 }, 0.0);
                self.place(&bodies, &frame);
                bodies
            }
            None => {
                if !cloud.rings.is_empty() || !cloud.balls.is_empty() {
                    self.report.add(
                        Severity::Info,
                        "Rounded hull made of flat faces",
                        label,
                        "The round parts of this body are flat facets, as in OpenSCAD. \"Facets on rounded hulls\" sets how many.",
                        "hull_faceted",
                    );
                }
                self.emit_facets(label, &cloud.samples(self.hull_segments))
            }
        }
    }

    fn emit_minkowski(&mut self, children: &[CsgNode]) -> Vec<String> {
        let parts: Vec<&CsgNode> = children.iter().filter(|c| c.is_flat().is_some()).collect();
        let (Some(first), true) = (parts.first(), parts.len() > 1) else {
            return parts.first().map_or(Vec::new(), |n| self.emit_node(n));
        };
        if !parts.iter().all(|p| is_convex(p)) {
            flat::note_minkowski(&mut self.report);
            return self.emit_node(first);
        }
        let mut sum = Cloud::default();
        self.collect(first, &Affine::IDENTITY, &mut sum);
        for p in &parts[1..] {
            let mut next = Cloud::default();
            self.collect(p, &Affine::IDENTITY, &mut next);
            sum = sum.plus(&next, self.hull_segments);
        }
        self.emit_cloud("Minkowski", &sum)
    }

    /// Everything the hull of `node`, moved by `m`, has to go around.
    fn collect(&mut self, node: &CsgNode, m: &Affine, cloud: &mut Cloud) {
        match node {
            CsgNode::Cube { size, center } => {
                let low = if *center { size.map(|s| -s * 0.5) } else { [0.0; 3] };
                let corner = |i: usize| {
                    let x = |k: usize| low[k] + if i >> k & 1 == 1 { size[k] } else { 0.0 };
                    m.point([x(0), x(1), x(2)])
                };
                cloud.points.extend((0..8).map(corner));
            }
            CsgNode::Cylinder { h, r1, r2, center, round } => {
                let z0 = if *center { -h * 0.5 } else { 0.0 };
                for (r, z) in [(*r1, z0), (*r2, z0 + h)] {
                    if round.sides.is_some() {
                        let ring = flat::regular_polygon(r, round.fragments);
                        cloud.points.extend(ring.iter().map(|p| m.point([p[0], p[1], z])));
                    } else {
                        cloud.ring(m, z, Disc { c: [0.0, 0.0], r }, round.fragments);
                    }
                }
            }
            CsgNode::Sphere { r, round } => {
                if round.sides.is_some() {
                    cloud.points.extend(ball_points(*r, round.fragments).iter().map(|p| m.point(*p)));
                } else {
                    cloud.balls.push(Ball {
                        frame: *m,
                        r: *r,
                        sides: round.fragments,
                    });
                }
            }
            CsgNode::Polyhedron { points, .. } => cloud.points.extend(points.iter().map(|p| m.point(*p))),
            CsgNode::LinearExtrude {
                height,
                center,
                twist,
                slices: _,
                scale,
                children,
            } => {
                let Some(tree) = flatten_all(children, &Affine::IDENTITY, &mut self.report) else {
                    return;
                };
                let z0 = if *center { -height * 0.5 } else { 0.0 };
                let straight = *twist == 0.0 && *scale == [1.0, 1.0];
                for outline in tree.leaves() {
                    if straight {
                        for d in outline.spanning() {
                            for z in [z0, z0 + height] {
                                cloud.ring(m, z, d, self.hull_segments);
                            }
                        }
                        continue;
                    }
                    for p in outline.polygons(self.hull_segments) {
                        let steps = ((twist.abs() / 6.0).ceil() as usize).clamp(1, 360);
                        let (points, _) = stepped_faces(&p, z0, *height, *twist, *scale, steps);
                        cloud.points.extend(points.iter().map(|q| m.point(*q)));
                    }
                }
            }
            CsgNode::RotateExtrude { angle, start, children } => {
                let Some(tree) = flatten_all(children, &Affine::IDENTITY, &mut self.report) else {
                    return;
                };
                let n = self.hull_segments;
                for p in tree.leaves().iter().flat_map(|o| o.polygons(n)).flatten() {
                    if angle.abs() >= 360.0 {
                        cloud.ring(m, p[1], Disc { c: [0.0, 0.0], r: p[0].abs() }, n);
                        continue;
                    }
                    for i in 0..=n {
                        let turn = Affine::rotation([0.0, 0.0, 1.0], start + angle * i as f64 / n as f64);
                        cloud.points.push(m.point(turn.point([p[0], 0.0, p[1]])));
                    }
                }
            }
            CsgNode::Transform(motion, children) => {
                let inner = m.then_inner(&motion.matrix());
                for c in children {
                    self.collect(c, &inner, cloud);
                }
            }
            CsgNode::Group(children) | CsgNode::Union(children) | CsgNode::Hull(children) => {
                for c in children {
                    self.collect(c, m, cloud);
                }
            }
            CsgNode::Difference(children) | CsgNode::Intersection(children) => {
                if let Some(first) = children.first() {
                    self.collect(first, m, cloud);
                }
            }
            CsgNode::Minkowski(children) => {
                let mut sum: Option<Cloud> = None;
                for c in children {
                    let mut next = Cloud::default();
                    self.collect(c, &Affine::IDENTITY, &mut next);
                    sum = Some(match sum {
                        None => next,
                        Some(s) => s.plus(&next, self.hull_segments),
                    });
                }
                let points = sum.map_or(Vec::new(), |s| s.samples(self.hull_segments));
                cloud.points.extend(points.iter().map(|p| m.point(*p)));
            }
            CsgNode::Square { .. } | CsgNode::Circle { .. } | CsgNode::Polygon { .. } | CsgNode::Offset { .. } => {}
        }
    }
}

/// More flat faces than this make a body SolidCraft can hardly work with.
const MAX_FACES: usize = 3000;
/// The same for a twist, which is often cut and joined again.
const MAX_STEP_FACES: usize = 1000;

impl Cloud {
    fn ring(&mut self, m: &Affine, z: f64, disc: Disc, sides: usize) {
        if disc.r <= 1e-9 {
            self.points.push(m.point([disc.c[0], disc.c[1], z]));
        } else {
            self.rings.push(Ring {
                frame: *m,
                z,
                disc,
                sides,
            });
        }
    }

    /// Points on everything, round parts with at most `most` sides.
    fn samples(&self, most: usize) -> Vec<[f64; 3]> {
        let mut out = self.points.clone();
        for r in &self.rings {
            let ring = flat::regular_polygon(r.disc.r, r.sides.clamp(3, most));
            out.extend(ring.iter().map(|p| r.frame.point([p[0] + r.disc.c[0], p[1] + r.disc.c[1], r.z])));
        }
        for b in &self.balls {
            out.extend(ball_points(b.r, b.sides.clamp(3, most)).iter().map(|p| b.frame.point(*p)));
        }
        out
    }

    /// All rings and points as discs across the z axis of `frame`, with their heights.
    fn discs_in(&self, frame: &Affine) -> Option<Vec<(f64, Disc)>> {
        let back = frame.inverse()?;
        let mut out = Vec::with_capacity(self.points.len() + self.rings.len());
        for p in &self.points {
            let q = back.point(*p);
            out.push((q[2], Disc { c: [q[0], q[1]], r: 0.0 }));
        }
        for r in &self.rings {
            let rel = back.then_inner(&r.frame);
            let (x, y) = (rel.column(0), rel.column(1));
            let s = length(x);
            let level = x[2].abs() + y[2].abs() < 1e-7 * s.max(1.0);
            let round = (length(y) - s).abs() + dot(x, y).abs() < 1e-7 * s.max(1.0);
            if !level || !round {
                return None;
            }
            let c = rel.point([r.disc.c[0], r.disc.c[1], r.z]);
            out.push((c[2], Disc { c: [c[0], c[1]], r: r.disc.r * s }));
        }
        Some(out)
    }

    /// A frame along the axis of the first ring or of a line of balls, without scale.
    fn frame(&self) -> Option<Affine> {
        if let Some(r) = self.rings.first() {
            let (x, y) = (unit(r.frame.column(0))?, unit(r.frame.column(1))?);
            return Some(Affine::frame(x, y, cross(x, y), r.frame.point([r.disc.c[0], r.disc.c[1], 0.0])));
        }
        let first = self.balls.first()?.frame.column(3);
        let far = self
            .balls
            .iter()
            .map(|b| sub(b.frame.column(3), first))
            .max_by(|a, b| length(*a).total_cmp(&length(*b)))?;
        let z = unit(far)?;
        let (x, y) = square_to(z);
        Some(Affine::frame(x, y, z, first))
    }

    fn round(&self) -> Option<Round> {
        if self.rings.is_empty() && self.balls.is_empty() {
            return None;
        }
        let frame = self.frame()?;
        let discs = self.discs_in(&frame)?;
        if self.balls.is_empty()
            && let Some((z0, z1, discs)) = same_ends(&discs)
        {
            return Some(Round::Prism { frame, z0, z1, discs });
        }
        // Everything centred on one axis: turn the hull of the section around it.
        let back = frame.inverse()?;
        let mut section = Vec::new();
        for (z, d) in &discs {
            if d.c[0].hypot(d.c[1]) > 1e-6 {
                return None;
            }
            section.extend([d.r, -d.r].map(|x| Disc { c: [x, *z], r: 0.0 }));
        }
        for b in &self.balls {
            let s = b.frame.similarity()?;
            let c = back.point(b.frame.column(3));
            if c[0].hypot(c[1]) > 1e-6 {
                return None;
            }
            section.push(Disc { c: [0.0, c[2]], r: b.r * s });
        }
        let half = right_half(&flat::hull_discs(&section));
        (half.len() > 2).then_some(Round::Turned { frame, half })
    }

    /// Everything of one cloud moved to every place of the other: their Minkowski sum when both
    /// are convex.
    fn plus(&self, other: &Self, most: usize) -> Self {
        let mut out = Self::default();
        let frame = if self.rings.is_empty() { other.frame() } else { self.frame() };
        if self.balls.is_empty()
            && other.balls.is_empty()
            && let Some(frame) = frame
        {
            // Rings add up around the frame's axis only when its origin adds nothing itself.
            let axes = Affine::frame(frame.column(0), frame.column(1), frame.column(2), [0.0; 3]);
            if let (Some(a), Some(b)) = (self.discs_in(&axes), other.discs_in(&axes)) {
                for (z, p) in &a {
                    for (w, q) in &b {
                        let sum = flat::sum_discs(&[*p], &[*q])[0];
                        out.ring(&axes, z + w, sum, most);
                    }
                }
                return out;
            }
        }
        let corners = |c: &Self| {
            let points = c.samples(most);
            convex_hull(&points).map_or(points, |s| s.points)
        };
        let theirs = corners(other);
        for p in corners(self) {
            out.points.extend(theirs.iter().map(|q| [p[0] + q[0], p[1] + q[1], p[2] + q[2]]));
        }
        out
    }
}

/// The discs of a straight prism: the same at both ends, and nothing else in between.
fn same_ends(discs: &[(f64, Disc)]) -> Option<(f64, f64, Vec<Disc>)> {
    let (z0, z1) = discs
        .iter()
        .fold((f64::INFINITY, f64::NEG_INFINITY), |(lo, hi), (z, _)| (lo.min(*z), hi.max(*z)));
    if z1 - z0 < 1e-6 {
        return None;
    }
    type Key = [i64; 3];
    let key = |d: &Disc| -> Key { [d.c[0], d.c[1], d.r].map(|x| (x * 1e5).round() as i64) };
    let near = |a: &Key, b: &Key| a.iter().zip(b).all(|(x, y)| (x - y).abs() <= 1);
    let at = |end: f64| -> Vec<Key> {
        let mut keys: Vec<Key> = discs.iter().filter(|(z, _)| (z - end).abs() < 1e-6).map(|(_, d)| key(d)).collect();
        keys.sort_unstable();
        keys.dedup();
        keys
    };
    let (low, high) = (at(z0), at(z1));
    let within = |k: &Key, set: &[Key]| set.iter().any(|x| near(k, x));
    let same = low.iter().all(|k| within(k, &high)) && high.iter().all(|k| within(k, &low));
    if !same || !discs.iter().all(|(_, d)| within(&key(d), &low)) {
        return None;
    }
    let ends = discs.iter().filter(|(z, _)| (z - z0).abs() < 1e-6).map(|(_, d)| *d).collect();
    Some((z0, z1, ends))
}

/// The part of a symmetric outline right of the y axis, closed along the axis.
fn right_half(segs: &[Seg]) -> Vec<Seg> {
    let mut out: Vec<Seg> = Vec::new();
    for s in segs {
        match *s {
            Seg::Line(a, b) => {
                let cross = |a: P2, b: P2| [0.0, a[1] + (b[1] - a[1]) * a[0] / (a[0] - b[0])];
                match (a[0] > 1e-9, b[0] > 1e-9) {
                    (true, true) => out.push(Seg::Line(a, b)),
                    (true, false) => out.push(Seg::Line(a, cross(a, b))),
                    (false, true) => out.push(Seg::Line(cross(a, b), b)),
                    (false, false) => {}
                }
            }
            Seg::Arc { c, a, b } => {
                // The balls sit on the axis, so an arc meets it right above or below its centre.
                let r = (a[0] - c[0]).hypot(a[1] - c[1]);
                let from = if a[0] > 1e-9 { a } else { [0.0, c[1] - r] };
                let to = if b[0] > 1e-9 { b } else { [0.0, c[1] + r] };
                let right = a[0] > 1e-9 || b[0] > 1e-9 || (a[1] < c[1] && b[1] > c[1]);
                if right && (from[0] - to[0]).hypot(from[1] - to[1]) > 1e-6 {
                    out.push(Seg::Arc { c, a: from, b: to });
                }
            }
        }
    }
    let end = |s: &Seg| match *s {
        Seg::Line(_, b) | Seg::Arc { b, .. } => b,
    };
    let start = |s: &Seg| match *s {
        Seg::Line(a, _) | Seg::Arc { a, .. } => a,
    };
    // The one gap is the axis.
    let n = out.len();
    let gap = (0..n).find(|i| {
        let (e, s) = (end(&out[*i]), start(&out[(i + 1) % n]));
        (e[0] - s[0]).hypot(e[1] - s[1]) > 1e-6
    });
    if let Some(i) = gap {
        let line = Seg::Line(end(&out[i]), start(&out[(i + 1) % n]));
        out.insert(i + 1, line);
    }
    out
}

fn segments(p: &[P2]) -> Vec<Seg> {
    (0..p.len()).map(|i| Seg::Line(p[i], p[(i + 1) % p.len()])).collect()
}

/// Two directions that make a right-handed frame with `z`.
fn square_to(z: [f64; 3]) -> ([f64; 3], [f64; 3]) {
    let helper = if z[0].abs() < 0.9 { [1.0, 0.0, 0.0] } else { [0.0, 1.0, 0.0] };
    let y = unit(cross(z, helper)).unwrap_or([0.0, 1.0, 0.0]);
    (cross(y, z), y)
}

/// The corners OpenSCAD gives a sphere: rings that miss the poles.
fn ball_points(r: f64, sides: usize) -> Vec<[f64; 3]> {
    let rings = sides.div_ceil(2);
    (0..rings)
        .flat_map(|i| {
            let polar = 180.0 * (i as f64 + 0.5) / rings as f64;
            let z = r * crate::node::cos_deg(polar);
            let ring = flat::regular_polygon(r * crate::node::sin_deg(polar), sides);
            ring.into_iter().map(move |p| [p[0], p[1], z])
        })
        .collect()
}

/// Points and faces of an outline that turns and scales on its way up.
fn stepped_faces(p: &[P2], z0: f64, height: f64, twist: f64, scale: [f64; 2], steps: usize) -> (Vec<[f64; 3]>, Vec<Vec<usize>>) {
    let n = p.len();
    let mut points = Vec::with_capacity(n * (steps + 1));
    for s in 0..=steps {
        let t = s as f64 / steps as f64;
        let k = scale.map(|f| 1.0 + (f - 1.0) * t);
        let turn = Affine::rotation([0.0, 0.0, 1.0], -twist * t);
        points.extend(p.iter().map(|q| turn.point([q[0] * k[0], q[1] * k[1], z0 + height * t])));
    }
    let mut faces = vec![(0..n).rev().collect::<Vec<_>>(), (steps * n..(steps + 1) * n).collect()];
    for s in 0..steps {
        for i in 0..n {
            let j = (i + 1) % n;
            let (a, b, c, d) = (s * n + i, s * n + j, (s + 1) * n + j, (s + 1) * n + i);
            if twist == 0.0 {
                faces.push(vec![a, b, c, d]);
            } else if length(sub(points[a], points[c])) < length(sub(points[b], points[d])) {
                faces.extend([vec![a, b, c], vec![a, c, d]]);
            } else {
                faces.extend([vec![a, b, d], vec![b, c, d]]);
            }
        }
    }
    (points, faces)
}

fn sketch_json(loops: &[Vec<Seg>], scale: f64) -> Value {
    let mut points = vec![json!({"id": "origin", "pos": [0.0, 0.0], "fixed": true})];
    let mut curves = Vec::new();
    let mut counts = [0usize; 3]; // lines, arcs, circles
    let mut point = |p: P2| {
        let id = points.len();
        points.push(json!({
            "id": format!("p{id}"),
            "pos": [round6(p[0] * scale), round6(p[1] * scale)],
            "fixed": false
        }));
        id
    };
    for segs in loops {
        if let [Seg::Arc { c, a, .. }, Seg::Arc { c: c2, .. }] = segs[..]
            && c == c2
        {
            counts[2] += 1;
            let r = (a[0] - c[0]).hypot(a[1] - c[1]);
            curves.push(json!({
                "id": format!("c{}", counts[2]),
                "type": "circle",
                "c": point(c),
                "r": round6(r * scale),
                "construction": false
            }));
            continue;
        }
        let corners: Vec<usize> = segs
            .iter()
            .map(|s| match *s {
                Seg::Line(a, _) | Seg::Arc { a, .. } => point(a),
            })
            .collect();
        for (i, s) in segs.iter().enumerate() {
            let (a, b) = (corners[i], corners[(i + 1) % corners.len()]);
            match *s {
                Seg::Line(..) => {
                    counts[0] += 1;
                    curves.push(json!({"id": format!("l{}", counts[0]), "type": "line", "a": a, "b": b, "construction": false}));
                }
                Seg::Arc { c, .. } => {
                    counts[1] += 1;
                    let c = point(c);
                    curves.push(json!({"id": format!("a{}", counts[1]), "type": "arc", "c": c, "a": a, "b": b, "construction": false}));
                }
            }
        }
    }
    json!({
        "points": points,
        "curves": curves,
        "constraints": [],
        "counters": {"line": counts[0], "arc": counts[1], "circle": counts[2]}
    })
}

fn is_convex(node: &CsgNode) -> bool {
    match node {
        CsgNode::Cube { .. } | CsgNode::Cylinder { .. } | CsgNode::Sphere { .. } | CsgNode::Hull(_) => true,
        CsgNode::Minkowski(c) => c.iter().all(is_convex),
        CsgNode::Transform(_, c) | CsgNode::Group(c) | CsgNode::Union(c) => lone(c).is_some_and(is_convex),
        CsgNode::LinearExtrude { twist, children, .. } if *twist == 0.0 => {
            let tree = flatten_all(children, &Affine::IDENTITY, &mut Report::default());
            matches!(tree, Some(Tree::Leaf(o)) if o.convex().is_some())
        }
        _ => false,
    }
}

/// The only child that holds any geometry.
fn lone(children: &[CsgNode]) -> Option<&CsgNode> {
    let mut solid = children.iter().filter(|c| c.is_flat().is_some());
    solid.next().filter(|_| solid.next().is_none())
}

fn lone_convex(children: &[CsgNode]) -> Option<&CsgNode> {
    lone(children).filter(|c| is_convex(c))
}

/// A box around the object, never too small. `None` when there is no object, or when the boxes of
/// an intersection do not meet.
fn bounds(node: &CsgNode, m: &Affine) -> Option<Bounds> {
    let around = |lo: [f64; 3], hi: [f64; 3]| {
        let corner = |i: usize| m.point([0, 1, 2].map(|k| if i >> k & 1 == 1 { hi[k] } else { lo[k] }));
        (0..8).map(corner).map(|p| (p, p)).reduce(join)
    };
    let all = |nodes: &[CsgNode], m: &Affine| nodes.iter().filter_map(|n| bounds(n, m)).reduce(join);
    match node {
        CsgNode::Cube { size, center: false } => around([0.0; 3], *size),
        CsgNode::Cube { size, center: true } => around(size.map(|s| -s * 0.5), size.map(|s| s * 0.5)),
        CsgNode::Cylinder { h, r1, r2, center, .. } => {
            let (r, z) = (r1.max(*r2), if *center { -h * 0.5 } else { 0.0 });
            around([-r, -r, z], [r, r, z + h])
        }
        CsgNode::Sphere { r, .. } => around([-r; 3], [*r; 3]),
        CsgNode::Polyhedron { points, .. } => points.iter().map(|p| m.point(*p)).map(|p| (p, p)).reduce(join),
        CsgNode::LinearExtrude {
            height,
            center,
            twist,
            scale,
            children,
            ..
        } => {
            let flat = flatten_all(children, &Affine::IDENTITY, &mut Report::default())?.bounds()?;
            let z = if *center { -height * 0.5 } else { 0.0 };
            let (mut lo, mut hi) = flat;
            if *twist != 0.0 || *scale != [1.0, 1.0] {
                let far = [lo, hi].iter().flatten().fold(0.0f64, |a, x| a.max(x.abs()));
                let r = far * 1.5 * scale[0].max(scale[1]).max(1.0);
                (lo, hi) = ([-r; 2], [r; 2]);
            }
            around([lo[0], lo[1], z], [hi[0], hi[1], z + height])
        }
        CsgNode::RotateExtrude { children, .. } => {
            let (lo, hi) = flatten_all(children, &Affine::IDENTITY, &mut Report::default())?.bounds()?;
            let r = lo[0].abs().max(hi[0].abs());
            around([-r, -r, lo[1]], [r, r, hi[1]])
        }
        CsgNode::Transform(motion, children) => all(children, &m.then_inner(&motion.matrix())),
        CsgNode::Group(c) | CsgNode::Union(c) | CsgNode::Hull(c) => all(c, m),
        CsgNode::Difference(c) => bounds(c.first()?, m),
        CsgNode::Intersection(c) => {
            let boxes: Option<Vec<_>> = c.iter().map(|n| bounds(n, m)).collect();
            let meet = boxes?.into_iter().reduce(|a, b| {
                let at = |i: usize| (a.0[i].max(b.0[i]), a.1[i].min(b.1[i]));
                ([at(0).0, at(1).0, at(2).0], [at(0).1, at(1).1, at(2).1])
            })?;
            (0..3).all(|i| meet.0[i] < meet.1[i] - 1e-9).then_some(meet)
        }
        CsgNode::Minkowski(c) => {
            let mut straight = *m;
            for row in &mut straight.0 {
                row[3] = 0.0;
            }
            let mut sum = bounds(c.first()?, m)?;
            for b in c[1..].iter().filter_map(|n| bounds(n, &straight)) {
                for i in 0..3 {
                    sum.0[i] += b.0[i];
                    sum.1[i] += b.1[i];
                }
            }
            Some(sum)
        }
        CsgNode::Square { .. } | CsgNode::Circle { .. } | CsgNode::Polygon { .. } | CsgNode::Offset { .. } => None,
    }
}

fn join(a: Bounds, b: Bounds) -> Bounds {
    let low = |i: usize| a.0[i].min(b.0[i]);
    let high = |i: usize| a.1[i].max(b.1[i]);
    ([low(0), low(1), low(2)], [high(0), high(1), high(2)])
}

pub fn build_design(
    nodes: &[CsgNode],
    report: Report,
    opts: &ImportOptions,
) -> Result<(String, Value), String> {
    let mut emitter = Emitter::new(opts, report);
    let mut top_bodies = emitter.emit_list(nodes);
    if opts.merge_top_level && top_bodies.len() > 1 {
        top_bodies = emitter.combine_union(top_bodies);
    }

    if top_bodies.is_empty() {
        let mut missing: Vec<&str> = Vec::new();
        for w in emitter.report.items.iter().filter(|w| w.severity == Severity::Dropped) {
            if !missing.contains(&w.subject.as_str()) && missing.len() < 6 {
                missing.push(&w.subject);
            }
        }
        if missing.is_empty() {
            return Err("OpenSCAD script produced no solid bodies".to_string());
        }
        return Err(format!(
            "OpenSCAD script produced no solid bodies; left out as not supported: {}",
            missing.join(", ")
        ));
    }

    let color = opts.rgb();
    let mut bodies_appearances = Map::new();
    for b in &top_bodies {
        bodies_appearances.insert(
            b.clone(),
            json!({"name": "Custom", "color": color, "opacity": 1.0}),
        );
    }

    let doc = json!({
        "format": "solidcraft/96",
        "name": "",
        "units": "mm",
        "params": [],
        "features": emitter.features,
        "next_id": emitter.next_id,
        "next_component_color_index": 0,
        "appearances": {
            "bodies": bodies_appearances
        }
    });

    let skipped_constructs = emitter.report.skipped;
    let loss_items: Vec<Value> = emitter
        .report
        .items
        .iter()
        .map(|w: &LossWarning| {
            json!({
                "severity": match w.severity {
                    Severity::Dropped => "dropped",
                    Severity::Info => "info",
                },
                "title": w.title,
                "subject": w.subject,
                "message": w.message,
                "code": w.code
            })
        })
        .collect();

    let report = json!({
        "summary": format!(
            "Imported OpenSCAD design ({} body/bodies, {} feature(s), {} skipped construct(s))",
            top_bodies.len(),
            emitter.next_id - 1,
            skipped_constructs
        ),
        "items": loss_items,
        "details": {
            "bodies_imported": top_bodies.len(),
            "features_generated": emitter.next_id - 1,
            "skipped_constructs": skipped_constructs
        }
    });

    Ok((doc.to_string(), report))
}
