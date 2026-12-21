use crate::parser::{Arg, BinOp, Expr, ParamDecl, Stmt, UnOp};
use std::collections::HashMap;
use std::f64::consts::PI;

#[derive(Debug, Clone)]
pub enum Val {
    Num(f64),
    Bool(bool),
    Str(String),
    Vec(Vec<Val>),
    Range(f64, f64, f64),
    Undef,
}

impl Val {
    pub fn as_num(&self) -> Option<f64> {
        match self {
            Val::Num(n) => Some(*n),
            _ => None,
        }
    }

    pub fn as_bool(&self) -> bool {
        match self {
            Val::Bool(b) => *b,
            Val::Num(n) => *n != 0.0,
            Val::Str(s) => !s.is_empty(),
            Val::Vec(v) => !v.is_empty(),
            Val::Range(_, _, _) => true,
            Val::Undef => false,
        }
    }

    pub fn as_vec2(&self) -> Option<[f64; 2]> {
        match self {
            Val::Num(n) => Some([*n, *n]),
            Val::Vec(v) if v.len() >= 2 => Some([v[0].as_num()?, v[1].as_num()?]),
            _ => None,
        }
    }

    pub fn as_vec3(&self, default_z: f64) -> Option<[f64; 3]> {
        match self {
            Val::Num(n) => Some([*n, *n, *n]),
            Val::Vec(v) if v.len() >= 3 => {
                Some([v[0].as_num()?, v[1].as_num()?, v[2].as_num()?])
            }
            Val::Vec(v) if v.len() == 2 => Some([v[0].as_num()?, v[1].as_num()?, default_z]),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub enum Shape2D {
    Square { size: [f64; 2], center: bool },
    Circle { r: f64 },
    Polygon { points: Vec<[f64; 2]> },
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
    },
    Sphere {
        r: f64,
    },
    LinearExtrude {
        height: f64,
        center: bool,
        shape: Shape2D,
    },
    Translate([f64; 3], Vec<CsgNode>),
    RotateEuler([f64; 3], Vec<CsgNode>),
    RotateAxis {
        angle: f64,
        axis: [f64; 3],
        children: Vec<CsgNode>,
    },
    Scale([f64; 3], Vec<CsgNode>),
    Union(Vec<CsgNode>),
    Difference(Vec<CsgNode>),
    Intersection(Vec<CsgNode>),
}

#[derive(Debug, Clone)]
pub struct LossWarning {
    pub title: String,
    pub subject: String,
    pub message: String,
    pub code: &'static str,
}

#[derive(Debug, Clone)]
struct ModuleDef {
    params: Vec<ParamDecl>,
    body: Vec<Stmt>,
}

#[derive(Debug, Clone)]
struct FuncDef {
    params: Vec<ParamDecl>,
    expr: Expr,
}

pub struct Evaluator {
    scopes: Vec<HashMap<String, Val>>,
    modules: HashMap<String, ModuleDef>,
    funcs: HashMap<String, FuncDef>,
    module_children: Vec<Vec<Stmt>>,
    pub max_loop_iterations: usize,
    pub warnings: Vec<LossWarning>,
    pub skipped_constructs: usize,
    depth: usize,
}

impl Evaluator {
    pub fn new(max_loop_iterations: usize) -> Self {
        let mut root = HashMap::new();
        root.insert("PI".to_string(), Val::Num(PI));
        Self {
            scopes: vec![root],
            modules: HashMap::new(),
            funcs: HashMap::new(),
            module_children: Vec::new(),
            max_loop_iterations,
            warnings: Vec::new(),
            skipped_constructs: 0,
            depth: 0,
        }
    }

    pub fn eval_program(&mut self, stmts: &[Stmt]) -> Result<Vec<CsgNode>, String> {
        let mut nodes = Vec::new();
        for s in stmts {
            nodes.extend(self.eval_stmt(s)?);
        }
        Ok(nodes)
    }

    fn get_var(&self, name: &str) -> Val {
        for scope in self.scopes.iter().rev() {
            if let Some(v) = scope.get(name) {
                return v.clone();
            }
        }
        Val::Undef
    }

    fn set_var(&mut self, name: String, val: Val) {
        if let Some(top) = self.scopes.last_mut() {
            top.insert(name, val);
        }
    }

    fn push_warning(&mut self, title: &str, subject: &str, message: &str, code: &'static str) {
        self.skipped_constructs += 1;
        if self.warnings.len() < 32 {
            self.warnings.push(LossWarning {
                title: title.to_string(),
                subject: subject.to_string(),
                message: message.to_string(),
                code,
            });
        }
    }

    fn eval_stmt(&mut self, stmt: &Stmt) -> Result<Vec<CsgNode>, String> {
        match stmt {
            Stmt::Assign { name, value } => {
                let v = self.eval_expr(value)?;
                self.set_var(name.clone(), v);
                Ok(Vec::new())
            }
            Stmt::ModuleDef { name, params, body } => {
                self.modules.insert(
                    name.clone(),
                    ModuleDef {
                        params: params.clone(),
                        body: body.clone(),
                    },
                );
                Ok(Vec::new())
            }
            Stmt::FuncDef { name, params, expr } => {
                self.funcs.insert(
                    name.clone(),
                    FuncDef {
                        params: params.clone(),
                        expr: expr.clone(),
                    },
                );
                Ok(Vec::new())
            }
            Stmt::UseInclude(dir) => {
                self.push_warning(
                    "External file directive skipped",
                    dir,
                    "External use/include files cannot be read in the sandboxed importer.",
                    "external_include_skipped",
                );
                Ok(Vec::new())
            }
            Stmt::Block(stmts) => {
                let mut out = Vec::new();
                for s in stmts {
                    out.extend(self.eval_stmt(s)?);
                }
                Ok(out)
            }
            Stmt::If {
                cond,
                then_branch,
                else_branch,
            } => {
                let c = self.eval_expr(cond)?.as_bool();
                if c {
                    self.eval_stmt(then_branch)
                } else if let Some(eb) = else_branch {
                    self.eval_stmt(eb)
                } else {
                    Ok(Vec::new())
                }
            }
            Stmt::For { var, iter, body } => {
                let items = self.expand_iter(iter)?;
                if items.len() > self.max_loop_iterations {
                    return Err(format!(
                        "for({var}) loop exceeded max_loop_iterations ({})",
                        self.max_loop_iterations
                    ));
                }
                let mut out = Vec::new();
                for val in items {
                    self.scopes.push(HashMap::new());
                    self.set_var(var.clone(), val);
                    let res = self.eval_stmt(body);
                    self.scopes.pop();
                    out.extend(res?);
                }
                Ok(out)
            }
            Stmt::Call {
                name,
                args,
                children,
                modifier,
            } => {
                if *modifier == Some('*') {
                    return Ok(Vec::new());
                }
                self.eval_call_stmt(name, args, children)
            }
        }
    }

    fn expand_iter(&mut self, expr: &Expr) -> Result<Vec<Val>, String> {
        match self.eval_expr(expr)? {
            Val::Vec(v) => Ok(v),
            Val::Range(start, step, end) => {
                if step == 0.0 {
                    return Err("range step cannot be 0".to_string());
                }
                let mut out = Vec::new();
                let mut cur = start;
                let eps = step.abs() * 1e-6;
                while (step > 0.0 && cur <= end + eps) || (step < 0.0 && cur >= end - eps) {
                    out.push(Val::Num(cur));
                    if out.len() > self.max_loop_iterations {
                        return Err(format!(
                            "range loop exceeded max_loop_iterations ({})",
                            self.max_loop_iterations
                        ));
                    }
                    cur += step;
                }
                Ok(out)
            }
            _ => Err("for() iterator must be a vector or range [start:end]".to_string()),
        }
    }

    fn eval_args(&mut self, args: &[Arg]) -> Result<(Vec<Val>, HashMap<String, Val>), String> {
        let mut pos = Vec::new();
        let mut named = HashMap::new();
        for a in args {
            let v = self.eval_expr(&a.value)?;
            if let Some(n) = &a.name {
                named.insert(n.clone(), v);
            } else {
                pos.push(v);
            }
        }
        Ok((pos, named))
    }

    fn bind_params(
        &mut self,
        params: &[ParamDecl],
        pos: &[Val],
        named: &HashMap<String, Val>,
    ) -> Result<HashMap<String, Val>, String> {
        let mut map = HashMap::new();
        for (i, p) in params.iter().enumerate() {
            let val = if let Some(v) = named.get(&p.name) {
                v.clone()
            } else if let Some(v) = pos.get(i) {
                v.clone()
            } else if let Some(def) = &p.default {
                self.eval_expr(def)?
            } else {
                Val::Undef
            };
            map.insert(p.name.clone(), val);
        }
        Ok(map)
    }

    fn eval_children(&mut self, children: &[Stmt]) -> Result<Vec<CsgNode>, String> {
        let mut out = Vec::new();
        for c in children {
            out.extend(self.eval_stmt(c)?);
        }
        Ok(out)
    }

    fn eval_call_stmt(
        &mut self,
        name: &str,
        args: &[Arg],
        children: &[Stmt],
    ) -> Result<Vec<CsgNode>, String> {
        let (pos, named) = self.eval_args(args)?;

        if let Some(m) = self.modules.get(name).cloned() {
            if self.depth >= 32 {
                return Err("module recursion depth exceeded 32".to_string());
            }
            let bound = self.bind_params(&m.params, &pos, &named)?;
            self.depth += 1;
            self.scopes.push(bound);
            self.module_children.push(children.to_vec());
            let res = self.eval_children(&m.body);
            self.module_children.pop();
            self.scopes.pop();
            self.depth -= 1;
            return res;
        }

        if name == "children" {
            if let Some(ch) = self.module_children.last().cloned() {
                if let Some(idx_val) = pos.first().and_then(Val::as_num) {
                    let idx = idx_val as usize;
                    return if let Some(s) = ch.get(idx) {
                        self.eval_stmt(s)
                    } else {
                        Ok(Vec::new())
                    };
                }
                return self.eval_children(&ch);
            }
            return Ok(Vec::new());
        }

        let get_arg = |idx: usize, key: &str| -> Option<&Val> {
            named.get(key).or_else(|| pos.get(idx))
        };

        match name {
            "cube" => {
                let size = get_arg(0, "size")
                    .and_then(|v| v.as_vec3(1.0))
                    .unwrap_or([1.0, 1.0, 1.0]);
                let center = get_arg(1, "center").is_some_and(Val::as_bool);
                Ok(vec![CsgNode::Cube { size, center }])
            }
            "cylinder" => {
                let h = get_arg(0, "h").and_then(Val::as_num).unwrap_or(1.0);
                let (r1, r2) = if let Some(d) = named.get("d").and_then(Val::as_num) {
                    (d * 0.5, d * 0.5)
                } else if named.contains_key("d1") || named.contains_key("d2") {
                    let d1 = named.get("d1").and_then(Val::as_num).unwrap_or(2.0);
                    let d2 = named.get("d2").and_then(Val::as_num).unwrap_or(d1);
                    (d1 * 0.5, d2 * 0.5)
                } else if let Some(r) = named.get("r").and_then(Val::as_num) {
                    (r, r)
                } else if named.contains_key("r1") || named.contains_key("r2") {
                    let r1 = named.get("r1").and_then(Val::as_num).unwrap_or(1.0);
                    let r2 = named.get("r2").and_then(Val::as_num).unwrap_or(r1);
                    (r1, r2)
                } else {
                    let r1 = pos.get(1).and_then(Val::as_num).unwrap_or(1.0);
                    let r2 = pos.get(2).and_then(Val::as_num).unwrap_or(r1);
                    (r1, r2)
                };
                let center = named
                    .get("center")
                    .or_else(|| pos.get(3))
                    .is_some_and(Val::as_bool);
                Ok(vec![CsgNode::Cylinder { h, r1, r2, center }])
            }
            "sphere" => {
                let r = if let Some(d) = named.get("d").and_then(Val::as_num) {
                    d * 0.5
                } else {
                    get_arg(0, "r").and_then(Val::as_num).unwrap_or(1.0)
                };
                Ok(vec![CsgNode::Sphere { r }])
            }
            "linear_extrude" => {
                let height = get_arg(0, "height").and_then(Val::as_num).unwrap_or(10.0);
                let center = get_arg(1, "center").is_some_and(Val::as_bool);
                let shapes = self.eval_2d_children(children)?;
                Ok(shapes
                    .into_iter()
                    .map(|shape| CsgNode::LinearExtrude {
                        height,
                        center,
                        shape,
                    })
                    .collect())
            }
            "translate" => {
                let v = get_arg(0, "v")
                    .and_then(|x| x.as_vec3(0.0))
                    .unwrap_or([0.0, 0.0, 0.0]);
                let ch = self.eval_children(children)?;
                if ch.is_empty() {
                    Ok(Vec::new())
                } else {
                    Ok(vec![CsgNode::Translate(v, ch)])
                }
            }
            "rotate" => {
                let ch = self.eval_children(children)?;
                if ch.is_empty() {
                    return Ok(Vec::new());
                }
                if let Some(axis_val) = named.get("v").or_else(|| pos.get(1))
                    && let Some(angle) = get_arg(0, "a").and_then(Val::as_num)
                    && let Some(axis) = axis_val.as_vec3(0.0)
                {
                    return Ok(vec![CsgNode::RotateAxis {
                        angle,
                        axis,
                        children: ch,
                    }]);
                }
                let a = get_arg(0, "a");
                let euler = match a {
                    Some(Val::Num(z)) => [0.0, 0.0, *z],
                    Some(v) => v.as_vec3(0.0).unwrap_or([0.0, 0.0, 0.0]),
                    None => [0.0, 0.0, 0.0],
                };
                Ok(vec![CsgNode::RotateEuler(euler, ch)])
            }
            "scale" => {
                let v = get_arg(0, "v")
                    .and_then(|x| x.as_vec3(1.0))
                    .unwrap_or([1.0, 1.0, 1.0]);
                let ch = self.eval_children(children)?;
                if ch.is_empty() {
                    Ok(Vec::new())
                } else {
                    Ok(vec![CsgNode::Scale(v, ch)])
                }
            }
            "union" => {
                let ch = self.eval_children(children)?;
                if ch.is_empty() {
                    Ok(Vec::new())
                } else {
                    Ok(vec![CsgNode::Union(ch)])
                }
            }
            "difference" => {
                let ch = self.eval_children(children)?;
                if ch.is_empty() {
                    Ok(Vec::new())
                } else {
                    Ok(vec![CsgNode::Difference(ch)])
                }
            }
            "intersection" => {
                let ch = self.eval_children(children)?;
                if ch.is_empty() {
                    Ok(Vec::new())
                } else {
                    Ok(vec![CsgNode::Intersection(ch)])
                }
            }
            "color" | "render" => self.eval_children(children),
            "echo" => Ok(Vec::new()),
            other => {
                self.push_warning(
                    "Unsupported OpenSCAD module skipped",
                    other,
                    "This OpenSCAD module is outside the supported clean-room subset.",
                    "unsupported_module",
                );
                Ok(Vec::new())
            }
        }
    }

    fn eval_2d_children(&mut self, children: &[Stmt]) -> Result<Vec<Shape2D>, String> {
        let mut out = Vec::new();
        for c in children {
            match c {
                Stmt::Block(inner) => out.extend(self.eval_2d_children(inner)?),
                Stmt::Call {
                    name,
                    args,
                    modifier,
                    ..
                } => {
                    if *modifier == Some('*') {
                        continue;
                    }
                    let (pos, named) = self.eval_args(args)?;
                    let get_arg = |idx: usize, key: &str| -> Option<&Val> {
                        named.get(key).or_else(|| pos.get(idx))
                    };
                    match name.as_str() {
                        "square" => {
                            let size = get_arg(0, "size")
                                .and_then(Val::as_vec2)
                                .unwrap_or([1.0, 1.0]);
                            let center = get_arg(1, "center").is_some_and(Val::as_bool);
                            out.push(Shape2D::Square { size, center });
                        }
                        "circle" => {
                            let r = if let Some(d) = named.get("d").and_then(Val::as_num) {
                                d * 0.5
                            } else {
                                get_arg(0, "r").and_then(Val::as_num).unwrap_or(1.0)
                            };
                            out.push(Shape2D::Circle { r });
                        }
                        "polygon" => {
                            let pts = get_arg(0, "points")
                                .and_then(|v| match v {
                                    Val::Vec(arr) => Some(
                                        arr.iter().filter_map(Val::as_vec2).collect::<Vec<_>>(),
                                    ),
                                    _ => None,
                                })
                                .unwrap_or_default();
                            if pts.len() >= 3 {
                                out.push(Shape2D::Polygon { points: pts });
                            }
                        }
                        other => {
                            self.push_warning(
                                "Unsupported 2D shape in linear_extrude",
                                other,
                                "Only square(), circle(), and polygon() are supported inside linear_extrude().",
                                "unsupported_2d_shape",
                            );
                        }
                    }
                }
                _ => {
                    let _ = self.eval_stmt(c)?;
                }
            }
        }
        Ok(out)
    }

    fn eval_expr(&mut self, expr: &Expr) -> Result<Val, String> {
        match expr {
            Expr::Number(n) => Ok(Val::Num(*n)),
            Expr::Bool(b) => Ok(Val::Bool(*b)),
            Expr::Str(s) => Ok(Val::Str(s.clone())),
            Expr::Undef => Ok(Val::Undef),
            Expr::Var(name) => Ok(self.get_var(name)),
            Expr::VecLit(items) => {
                let mut out = Vec::with_capacity(items.len());
                for it in items {
                    out.push(self.eval_expr(it)?);
                }
                Ok(Val::Vec(out))
            }
            Expr::Range { start, step, end } => {
                let s = self
                    .eval_expr(start)?
                    .as_num()
                    .ok_or_else(|| "range start must be a number".to_string())?;
                let e = self
                    .eval_expr(end)?
                    .as_num()
                    .ok_or_else(|| "range end must be a number".to_string())?;
                let st = if let Some(sp) = step {
                    self.eval_expr(sp)?
                        .as_num()
                        .ok_or_else(|| "range step must be a number".to_string())?
                } else if e >= s {
                    1.0
                } else {
                    -1.0
                };
                Ok(Val::Range(s, st, e))
            }
            Expr::Unary { op, expr } => {
                let v = self.eval_expr(expr)?;
                match op {
                    UnOp::Neg => match v {
                        Val::Num(n) => Ok(Val::Num(-n)),
                        Val::Vec(arr) => Ok(Val::Vec(
                            arr.into_iter()
                                .map(|x| x.as_num().map(|n| Val::Num(-n)).unwrap_or(Val::Undef))
                                .collect(),
                        )),
                        _ => Ok(Val::Undef),
                    },
                    UnOp::Not => Ok(Val::Bool(!v.as_bool())),
                }
            }
            Expr::Binary { op, lhs, rhs } => {
                let l = self.eval_expr(lhs)?;
                let r = self.eval_expr(rhs)?;
                Ok(self.eval_binop(*op, l, r))
            }
            Expr::Ternary {
                cond,
                then_e,
                else_e,
            } => {
                if self.eval_expr(cond)?.as_bool() {
                    self.eval_expr(then_e)
                } else {
                    self.eval_expr(else_e)
                }
            }
            Expr::Index { target, idx } => {
                let t = self.eval_expr(target)?;
                let i = self.eval_expr(idx)?.as_num();
                match (t, i) {
                    (Val::Vec(arr), Some(n)) if n >= 0.0 => {
                        Ok(arr.get(n as usize).cloned().unwrap_or(Val::Undef))
                    }
                    _ => Ok(Val::Undef),
                }
            }
            Expr::Call { name, args } => self.eval_func_call(name, args),
        }
    }

    fn eval_binop(&self, op: BinOp, l: Val, r: Val) -> Val {
        match op {
            BinOp::And => Val::Bool(l.as_bool() && r.as_bool()),
            BinOp::Or => Val::Bool(l.as_bool() || r.as_bool()),
            BinOp::Eq => match (&l, &r) {
                (Val::Num(a), Val::Num(b)) => Val::Bool((a - b).abs() < 1e-12),
                (Val::Bool(a), Val::Bool(b)) => Val::Bool(a == b),
                (Val::Str(a), Val::Str(b)) => Val::Bool(a == b),
                (Val::Undef, Val::Undef) => Val::Bool(true),
                _ => Val::Bool(false),
            },
            BinOp::Ne => {
                let eq = self.eval_binop(BinOp::Eq, l, r);
                Val::Bool(!eq.as_bool())
            }
            _ => match (l, r) {
                (Val::Num(a), Val::Num(b)) => match op {
                    BinOp::Add => Val::Num(a + b),
                    BinOp::Sub => Val::Num(a - b),
                    BinOp::Mul => Val::Num(a * b),
                    BinOp::Div => Val::Num(a / b),
                    BinOp::Mod => Val::Num(a % b),
                    BinOp::Pow => Val::Num(a.powf(b)),
                    BinOp::Lt => Val::Bool(a < b),
                    BinOp::Le => Val::Bool(a <= b),
                    BinOp::Gt => Val::Bool(a > b),
                    BinOp::Ge => Val::Bool(a >= b),
                    _ => Val::Undef,
                },
                (Val::Vec(va), Val::Num(b)) if op == BinOp::Mul || op == BinOp::Div => Val::Vec(
                    va.into_iter()
                        .map(|x| match x {
                            Val::Num(a) => Val::Num(if op == BinOp::Mul { a * b } else { a / b }),
                            _ => Val::Undef,
                        })
                        .collect(),
                ),
                (Val::Vec(va), Val::Vec(vb)) if op == BinOp::Add || op == BinOp::Sub => Val::Vec(
                    va.into_iter()
                        .zip(vb)
                        .map(|(x, y)| match (x, y) {
                            (Val::Num(a), Val::Num(b)) => {
                                Val::Num(if op == BinOp::Add { a + b } else { a - b })
                            }
                            _ => Val::Undef,
                        })
                        .collect(),
                ),
                _ => Val::Undef,
            },
        }
    }

    fn eval_func_call(&mut self, name: &str, args: &[Arg]) -> Result<Val, String> {
        let (pos, named) = self.eval_args(args)?;
        if let Some(f) = self.funcs.get(name).cloned() {
            if self.depth >= 32 {
                return Err("function recursion depth exceeded 32".to_string());
            }
            let bound = self.bind_params(&f.params, &pos, &named)?;
            self.depth += 1;
            self.scopes.push(bound);
            let res = self.eval_expr(&f.expr);
            self.scopes.pop();
            self.depth -= 1;
            return res;
        }

        let n0 = pos.first().and_then(Val::as_num);
        let n1 = pos.get(1).and_then(Val::as_num);
        let nums = || pos.iter().filter_map(Val::as_num);

        let val = match name {
            // OpenSCAD trig functions use degrees
            "sin" => Val::Num(n0.unwrap_or(0.0).to_radians().sin()),
            "cos" => Val::Num(n0.unwrap_or(0.0).to_radians().cos()),
            "tan" => Val::Num(n0.unwrap_or(0.0).to_radians().tan()),
            "asin" => Val::Num(n0.unwrap_or(0.0).asin().to_degrees()),
            "acos" => Val::Num(n0.unwrap_or(0.0).acos().to_degrees()),
            "atan" => Val::Num(n0.unwrap_or(0.0).atan().to_degrees()),
            "atan2" => Val::Num(n0.unwrap_or(0.0).atan2(n1.unwrap_or(1.0)).to_degrees()),
            "sqrt" => Val::Num(n0.unwrap_or(0.0).sqrt()),
            "abs" => Val::Num(n0.unwrap_or(0.0).abs()),
            "floor" => Val::Num(n0.unwrap_or(0.0).floor()),
            "ceil" => Val::Num(n0.unwrap_or(0.0).ceil()),
            "round" => Val::Num(n0.unwrap_or(0.0).round()),
            "sign" => Val::Num(n0.unwrap_or(0.0).signum()),
            "exp" => Val::Num(n0.unwrap_or(0.0).exp()),
            "ln" => Val::Num(n0.unwrap_or(1.0).ln()),
            "log" => Val::Num(n0.unwrap_or(1.0).log10()),
            "pow" => Val::Num(n0.unwrap_or(0.0).powf(n1.unwrap_or(1.0))),
            "min" => nums().reduce(f64::min).map_or(Val::Undef, Val::Num),
            "max" => nums().reduce(f64::max).map_or(Val::Undef, Val::Num),
            "len" => match pos.first() {
                Some(Val::Vec(v)) => Val::Num(v.len() as f64),
                Some(Val::Str(s)) => Val::Num(s.chars().count() as f64),
                _ => Val::Undef,
            },
            _ => Val::Undef,
        };
        Ok(val)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::tokenize;
    use crate::parser::parse;

    #[test]
    fn evaluates_loop_and_module() {
        let src = r#"
        r = 2.5;
        module peg(h=10) { cylinder(h=h, r=r); }
        for (i = [0:2]) { translate([i * 10, 0, 0]) peg(12); }
        "#;
        let ast = parse(&tokenize(src).unwrap()).unwrap();
        let mut ev = Evaluator::new(256);
        let nodes = ev.eval_program(&ast).unwrap();
        assert_eq!(nodes.len(), 3);
    }
}
