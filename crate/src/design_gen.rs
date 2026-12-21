use crate::eval::{CsgNode, LossWarning, Shape2D};
use serde_json::{Map, Value, json};

#[derive(Debug, Clone)]
pub struct ImportOptions {
    pub default_scale: f64,
    pub merge_top_level: bool,
    pub max_loop_iterations: usize,
    pub default_color: String,
}

impl Default for ImportOptions {
    fn default() -> Self {
        Self {
            default_scale: 1.0,
            merge_top_level: false,
            max_loop_iterations: 256,
            default_color: "amber".to_string(),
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

struct Emitter {
    features: Vec<Value>,
    next_id: u64,
    body_counter: usize,
    scale: f64,
}

impl Emitter {
    fn new(scale: f64) -> Self {
        Self {
            features: Vec::new(),
            next_id: 1,
            body_counter: 0,
            scale,
        }
    }

    fn fresh_body(&mut self) -> String {
        self.body_counter += 1;
        format!("scad_{}", self.body_counter)
    }

    fn next_fid(&mut self) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        id
    }

    fn emit_node(&mut self, node: &CsgNode) -> Vec<String> {
        match node {
            CsgNode::Cube { size, center } => {
                let lx = (size[0] * self.scale).max(0.01);
                let ly = (size[1] * self.scale).max(0.01);
                let lz = (size[2] * self.scale).max(0.01);
                let corner = if *center {
                    [round6(-lx * 0.5), round6(-ly * 0.5), round6(-lz * 0.5)]
                } else {
                    [0.0, 0.0, 0.0]
                };
                let bname = self.fresh_body();
                let id = self.next_fid();
                self.features.push(json!({
                    "id": id,
                    "name": format!("Box{id}"),
                    "suppressed": false,
                    "body_names": [bname],
                    "type": "box",
                    "corner": corner,
                    "length": fmt(lx),
                    "width": fmt(ly),
                    "height": fmt(lz),
                    "operation": "new_body"
                }));
                vec![bname]
            }
            CsgNode::Cylinder { h, r1, r2, center } => {
                let hh = (h * self.scale).max(0.01);
                let rr1 = (r1 * self.scale).max(0.005);
                let rr2 = (r2 * self.scale).max(0.0);
                let z0 = if *center { round6(-hh * 0.5) } else { 0.0 };
                let bname = self.fresh_body();
                let id = self.next_fid();
                if (rr1 - rr2).abs() < 1e-6 {
                    self.features.push(json!({
                        "id": id,
                        "name": format!("Cylinder{id}"),
                        "suppressed": false,
                        "body_names": [bname],
                        "type": "cylinder",
                        "base": [0.0, 0.0, z0],
                        "axis": [0.0, 0.0, 1.0],
                        "radius": fmt(rr1),
                        "height": fmt(hh),
                        "operation": "new_body"
                    }));
                } else {
                    self.features.push(json!({
                        "id": id,
                        "name": format!("Cone{id}"),
                        "suppressed": false,
                        "body_names": [bname],
                        "type": "cone",
                        "base": [0.0, 0.0, z0],
                        "axis": [0.0, 0.0, 1.0],
                        "radius": fmt(rr1),
                        "top_radius": fmt(rr2),
                        "height": fmt(hh),
                        "operation": "new_body"
                    }));
                }
                vec![bname]
            }
            CsgNode::Sphere { r } => {
                let rr = (r * self.scale).max(0.01);
                let bname = self.fresh_body();
                let id = self.next_fid();
                self.features.push(json!({
                    "id": id,
                    "name": format!("Sphere{id}"),
                    "suppressed": false,
                    "body_names": [bname],
                    "type": "sphere",
                    "center": [0.0, 0.0, 0.0],
                    "radius": fmt(rr),
                    "operation": "new_body"
                }));
                vec![bname]
            }
            CsgNode::LinearExtrude {
                height,
                center,
                shape,
            } => self.emit_extrude(*height, *center, shape),
            CsgNode::Translate(v, children) => {
                let bodies = self.emit_list(children);
                if !bodies.is_empty()
                    && (v[0].abs() > 1e-9 || v[1].abs() > 1e-9 || v[2].abs() > 1e-9)
                {
                    let id = self.next_fid();
                    self.features.push(json!({
                        "id": id,
                        "name": format!("Move{id}"),
                        "suppressed": false,
                        "type": "move",
                        "bodies": bodies,
                        "translate": [
                            fmt(v[0] * self.scale),
                            fmt(v[1] * self.scale),
                            fmt(v[2] * self.scale)
                        ]
                    }));
                }
                bodies
            }
            CsgNode::RotateEuler(angles, children) => {
                let bodies = self.emit_list(children);
                if !bodies.is_empty() {
                    let axes = [
                        (angles[0], [1.0, 0.0, 0.0]),
                        (angles[1], [0.0, 1.0, 0.0]),
                        (angles[2], [0.0, 0.0, 1.0]),
                    ];
                    for (deg, axis) in axes {
                        if deg.abs() > 1e-7 {
                            let id = self.next_fid();
                            self.features.push(json!({
                                "id": id,
                                "name": format!("Rotate{id}"),
                                "suppressed": false,
                                "type": "move",
                                "bodies": bodies,
                                "translate": ["0", "0", "0"],
                                "rotate_axis": axis,
                                "origin": [0.0, 0.0, 0.0],
                                "angle": format!("{} deg", round6(deg))
                            }));
                        }
                    }
                }
                bodies
            }
            CsgNode::RotateAxis {
                angle,
                axis,
                children,
            } => {
                let bodies = self.emit_list(children);
                if !bodies.is_empty() && angle.abs() > 1e-7 {
                    let len = (axis[0] * axis[0] + axis[1] * axis[1] + axis[2] * axis[2]).sqrt();
                    if len > 1e-9 {
                        let id = self.next_fid();
                        self.features.push(json!({
                            "id": id,
                            "name": format!("Rotate{id}"),
                            "suppressed": false,
                            "type": "move",
                            "bodies": bodies,
                            "translate": ["0", "0", "0"],
                            "rotate_axis": [round6(axis[0] / len), round6(axis[1] / len), round6(axis[2] / len)],
                            "origin": [0.0, 0.0, 0.0],
                            "angle": format!("{} deg", round6(*angle))
                        }));
                    }
                }
                bodies
            }
            CsgNode::Scale(factors, children) => {
                let bodies = self.emit_list(children);
                if !bodies.is_empty()
                    && ((factors[0] - 1.0).abs() > 1e-6
                        || (factors[1] - 1.0).abs() > 1e-6
                        || (factors[2] - 1.0).abs() > 1e-6)
                {
                    let id = self.next_fid();
                    self.features.push(json!({
                        "id": id,
                        "name": format!("Scale{id}"),
                        "suppressed": false,
                        "type": "scale",
                        "bodies": bodies,
                        "origin": [0.0, 0.0, 0.0],
                        "factor": "1",
                        "factors": [fmt(factors[0]), fmt(factors[1]), fmt(factors[2])]
                    }));
                }
                bodies
            }
            CsgNode::Union(children) => {
                let bodies = self.emit_list(children);
                self.combine_union(bodies)
            }
            CsgNode::Difference(children) => {
                if children.is_empty() {
                    return Vec::new();
                }
                let first_bodies = self.emit_node(&children[0]);
                let target_list = self.combine_union(first_bodies);
                let Some(target) = target_list.first().cloned() else {
                    return Vec::new();
                };
                let mut tools = Vec::new();
                for ch in &children[1..] {
                    tools.extend(self.emit_node(ch));
                }
                if !tools.is_empty() {
                    let id = self.next_fid();
                    self.features.push(json!({
                        "id": id,
                        "name": format!("Difference{id}"),
                        "suppressed": false,
                        "type": "combine",
                        "target": target,
                        "tools": tools,
                        "operation": "cut",
                        "keep_tools": false
                    }));
                }
                vec![target]
            }
            CsgNode::Intersection(children) => {
                let mut groups: Vec<String> = Vec::new();
                for ch in children {
                    let emitted = self.emit_node(ch);
                    let bs = self.combine_union(emitted);
                    if let Some(b) = bs.into_iter().next() {
                        groups.push(b);
                    }
                }
                if groups.len() <= 1 {
                    return groups;
                }
                let target = groups[0].clone();
                for tool in groups.into_iter().skip(1) {
                    let id = self.next_fid();
                    self.features.push(json!({
                        "id": id,
                        "name": format!("Intersect{id}"),
                        "suppressed": false,
                        "type": "combine",
                        "target": target,
                        "tools": [tool],
                        "operation": "intersect",
                        "keep_tools": false
                    }));
                }
                vec![target]
            }
        }
    }

    fn emit_list(&mut self, nodes: &[CsgNode]) -> Vec<String> {
        let mut out = Vec::new();
        for n in nodes {
            out.extend(self.emit_node(n));
        }
        out
    }

    fn combine_union(&mut self, bodies: Vec<String>) -> Vec<String> {
        if bodies.len() <= 1 {
            return bodies;
        }
        let target = bodies[0].clone();
        let tools: Vec<String> = bodies.into_iter().skip(1).collect();
        let id = self.next_fid();
        self.features.push(json!({
            "id": id,
            "name": format!("Union{id}"),
            "suppressed": false,
            "type": "combine",
            "target": target,
            "tools": tools,
            "operation": "join",
            "keep_tools": false
        }));
        vec![target]
    }

    fn emit_extrude(&mut self, height: f64, center: bool, shape: &Shape2D) -> Vec<String> {
        let hh = (height * self.scale).max(0.01);
        let mut points = vec![json!({"id": "origin", "pos": [0.0, 0.0], "fixed": true})];
        let mut curves = Vec::new();
        let (line_cnt, circle_cnt) = match shape {
            Shape2D::Square { size, center: c2 } => {
                let w = (size[0] * self.scale).max(0.01);
                let h = (size[1] * self.scale).max(0.01);
                let (x0, y0) = if *c2 { (-w * 0.5, -h * 0.5) } else { (0.0, 0.0) };
                let coords = [(x0, y0), (x0 + w, y0), (x0 + w, y0 + h), (x0, y0 + h)];
                for (i, (x, y)) in coords.iter().enumerate() {
                    points.push(json!({"id": format!("p{}", i + 1), "pos": [round6(*x), round6(*y)], "fixed": false}));
                }
                curves.push(json!({"id": "l1", "type": "line", "a": 1, "b": 2, "construction": false}));
                curves.push(json!({"id": "l2", "type": "line", "a": 2, "b": 3, "construction": false}));
                curves.push(json!({"id": "l3", "type": "line", "a": 3, "b": 4, "construction": false}));
                curves.push(json!({"id": "l4", "type": "line", "a": 4, "b": 1, "construction": false}));
                (4, 0)
            }
            Shape2D::Circle { r } => {
                let rr = (r * self.scale).max(0.01);
                points.push(json!({"id": "c1.center", "pos": [0.0, 0.0], "fixed": false}));
                curves.push(json!({"id": "c1", "type": "circle", "c": 1, "r": round6(rr), "construction": false}));
                (0, 1)
            }
            Shape2D::Polygon { points: poly } => {
                for (i, p) in poly.iter().enumerate() {
                    points.push(json!({
                        "id": format!("p{}", i + 1),
                        "pos": [round6(p[0] * self.scale), round6(p[1] * self.scale)],
                        "fixed": false
                    }));
                }
                let n = poly.len();
                for i in 0..n {
                    let a = i + 1;
                    let b = ((i + 1) % n) + 1;
                    curves.push(json!({"id": format!("l{}", i + 1), "type": "line", "a": a, "b": b, "construction": false}));
                }
                (n, 0)
            }
        };

        let sk_id = self.next_fid();
        self.features.push(json!({
            "id": sk_id,
            "name": format!("Sketch{sk_id}"),
            "suppressed": false,
            "type": "sketch",
            "plane": {"type": "origin", "name": "XY"},
            "sketch": {
                "points": points,
                "curves": curves,
                "constraints": [],
                "counters": {"line": line_cnt, "arc": 0, "circle": circle_cnt}
            }
        }));

        let bname = self.fresh_body();
        let ex_id = self.next_fid();
        self.features.push(json!({
            "id": ex_id,
            "name": format!("Extrude{ex_id}"),
            "suppressed": false,
            "body_names": [bname],
            "type": "extrude",
            "sketch": sk_id,
            "profiles": {"type": "drawn_material"},
            "extent": {"distance": fmt(hh), "convention": "total_distance", "direction": "positive"},
            "operation": "new_body"
        }));

        if center {
            let mv_id = self.next_fid();
            self.features.push(json!({
                "id": mv_id,
                "name": format!("CenterZ{mv_id}"),
                "suppressed": false,
                "type": "move",
                "bodies": [bname],
                "translate": ["0", "0", fmt(-hh * 0.5)]
            }));
        }

        vec![bname]
    }
}

pub fn build_design(
    nodes: &[CsgNode],
    warnings: &[LossWarning],
    skipped_constructs: usize,
    opts: &ImportOptions,
) -> Result<(String, Value), String> {
    let mut emitter = Emitter::new(opts.default_scale);
    let mut top_bodies = emitter.emit_list(nodes);
    if opts.merge_top_level && top_bodies.len() > 1 {
        top_bodies = emitter.combine_union(top_bodies);
    }

    if top_bodies.is_empty() {
        return Err("OpenSCAD script produced no solid bodies".to_string());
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

    let loss_items: Vec<Value> = warnings
        .iter()
        .map(|w| {
            json!({
                "severity": "warning",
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
