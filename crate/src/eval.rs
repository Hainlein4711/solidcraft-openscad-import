use crate::node::{Affine, CsgNode, Motion, Report, Roundness, Severity, cos_deg, sin_deg};
use crate::parser::{Arg, BinOp, Expr, ListItem, ParamDecl, Stmt, UnOp};
use std::cell::RefCell;
use std::collections::HashMap;
use std::f64::consts::PI;
use std::rc::Rc;

/// Module and function calls inside each other. A plugin's stack is small.
/// How deep a script may go before its import is refused, so that it cannot use up the plugin's
/// 512 KiB stack. The two weights follow how much of the stack each step was seen to need.
const MAX_DEPTH: usize = 2700;
const EXPR_DEPTH: usize = 2;
const STMT_DEPTH: usize = 4;
/// Entries one list comprehension may make.
const MAX_LIST: usize = 20_000;
/// Objects one script may make.
const MAX_OBJECTS: usize = 20_000;

#[derive(Debug, Clone, PartialEq)]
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
            Val::Num(n) if !n.is_nan() => Some(*n),
            _ => None,
        }
    }

    fn finite(&self) -> Option<f64> {
        self.as_num().filter(|n| n.is_finite())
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
            Val::Num(_) => self.finite().map(|n| [n, n]),
            Val::Vec(v) if v.len() >= 2 => Some([v[0].finite()?, v[1].finite()?]),
            _ => None,
        }
    }

    pub fn as_vec3(&self, default_z: f64) -> Option<[f64; 3]> {
        match self {
            Val::Num(_) => self.finite().map(|n| [n, n, n]),
            Val::Vec(v) if v.len() >= 3 => Some([v[0].finite()?, v[1].finite()?, v[2].finite()?]),
            Val::Vec(v) if v.len() == 2 => Some([v[0].finite()?, v[1].finite()?, default_z]),
            _ => None,
        }
    }

    fn as_list(&self) -> &[Val] {
        match self {
            Val::Vec(v) => v,
            _ => &[],
        }
    }

    fn text(&self, quoted: bool) -> String {
        match self {
            Val::Num(n) => format!("{n}"),
            Val::Bool(b) => format!("{b}"),
            Val::Str(s) if quoted => format!("\"{s}\""),
            Val::Str(s) => s.clone(),
            Val::Vec(v) => {
                let inner: Vec<_> = v.iter().map(|x| x.text(true)).collect();
                format!("[{}]", inner.join(", "))
            }
            Val::Range(a, s, b) => format!("[{a} : {s} : {b}]"),
            Val::Undef => "undef".to_string(),
        }
    }
}

type Env = Rc<Scope>;
type Vars = HashMap<String, Val>;

struct Module {
    params: Rc<Vec<ParamDecl>>,
    body: Rc<Vec<Stmt>>,
}

struct Function {
    params: Rc<Vec<ParamDecl>>,
    expr: Rc<Expr>,
}

/// The objects a module call was given, with the scope they were written in.
struct GivenChildren {
    stmts: Rc<Vec<Stmt>>,
    env: Env,
}

/// One block of the script. Names are looked up outwards through `parent`, so a module sees the
/// variables around its definition and not those of its caller.
#[derive(Default)]
struct Scope {
    vars: RefCell<Vars>,
    modules: RefCell<HashMap<String, Rc<Module>>>,
    functions: RefCell<HashMap<String, Rc<Function>>>,
    /// Set on a module's own scope only.
    children: Option<GivenChildren>,
    parent: Option<Env>,
}

impl Scope {
    fn inside(parent: &Env, vars: Vars) -> Env {
        Rc::new(Self {
            vars: RefCell::new(vars),
            parent: Some(parent.clone()),
            ..Self::default()
        })
    }

    fn find<T>(self: &Env, look: impl Fn(&Scope) -> Option<T>) -> Option<(T, Env)> {
        let mut at = Some(self.clone());
        while let Some(scope) = at {
            if let Some(found) = look(&scope) {
                return Some((found, scope));
            }
            at = scope.parent.clone();
        }
        None
    }
}

struct Args {
    pos: Vec<Val>,
    named: Vars,
}

impl Args {
    fn get(&self, idx: usize, key: &str) -> Option<&Val> {
        self.named.get(key).or_else(|| self.pos.get(idx))
    }

    fn named_num(&self, key: &str) -> Option<f64> {
        self.named.get(key).and_then(Val::finite)
    }

    fn num(&self, idx: usize, key: &str) -> Option<f64> {
        self.get(idx, key).and_then(Val::finite)
    }

    fn flag(&self, idx: usize, key: &str) -> bool {
        self.get(idx, key).is_some_and(Val::as_bool)
    }

    /// A radius given as `r` or as the diameter `d`.
    fn radius(&self, idx: usize, r: &str, d: &str) -> Option<f64> {
        self.named_num(d).map(|d| d * 0.5).or_else(|| self.num(idx, r))
    }

    /// The special variables among the arguments: they hold for everything below the call.
    fn specials(&self) -> Vars {
        self.named
            .iter()
            .filter(|(k, _)| k.starts_with('$'))
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }
}

pub struct Evaluator {
    /// `$fn` and its like follow the calls, not the blocks.
    specials: Vec<Vars>,
    max_loop_iterations: usize,
    polygon_max_sides: usize,
    pub report: Report,
    depth: usize,
    objects: usize,
    list_entries: usize,
    /// What a `!` marked: it replaces the whole model.
    root: Option<Vec<CsgNode>>,
}

impl Evaluator {
    pub fn new(max_loop_iterations: usize, polygon_max_sides: usize) -> Self {
        let specials = [
            ("$fn", Val::Num(0.0)),
            ("$fa", Val::Num(12.0)),
            ("$fs", Val::Num(2.0)),
            ("$t", Val::Num(0.0)),
            ("$preview", Val::Bool(false)),
        ];
        Self {
            specials: vec![specials.into_iter().map(|(k, v)| (k.to_string(), v)).collect()],
            max_loop_iterations,
            polygon_max_sides,
            report: Report::default(),
            depth: 0,
            objects: 0,
            list_entries: 0,
            root: None,
        }
    }

    pub fn eval_program(&mut self, stmts: &[Stmt]) -> Result<Vec<CsgNode>, String> {
        let env: Env = Rc::new(Scope::default());
        env.vars.borrow_mut().insert("PI".to_string(), Val::Num(PI));
        let nodes = self.eval_block(stmts, &env)?;
        Ok(self.root.take().unwrap_or(nodes))
    }

    fn skip(&mut self, title: &str, subject: &str, message: &str, code: &'static str) {
        self.report.add(Severity::Dropped, title, subject, message, code);
    }

    // ---- Scopes ----------------------------------------------------------------------------

    fn get_var(&self, env: &Env, name: &str) -> Val {
        if name.starts_with('$') && name != "$children" {
            return self
                .specials
                .iter()
                .rev()
                .find_map(|s| s.get(name).cloned())
                .unwrap_or(Val::Undef);
        }
        env.find(|s| s.vars.borrow().get(name).cloned())
            .map_or(Val::Undef, |(v, _)| v)
    }

    fn set_var(&mut self, env: &Env, name: &str, val: Val) {
        if name.starts_with('$') {
            if let Some(top) = self.specials.last_mut() {
                top.insert(name.to_string(), val);
            }
        } else {
            env.vars.borrow_mut().insert(name.to_string(), val);
        }
    }

    fn with_specials<T>(
        &mut self,
        vars: Vars,
        run: impl FnOnce(&mut Self) -> Result<T, String>,
    ) -> Result<T, String> {
        self.specials.push(vars);
        let out = run(self);
        self.specials.pop();
        out
    }

    fn deeper<T>(
        &mut self,
        weight: usize,
        run: impl FnOnce(&mut Self) -> Result<T, String>,
    ) -> Result<T, String> {
        if self.depth + weight > MAX_DEPTH {
            return Err("a module or function calls itself too many times inside itself".to_string());
        }
        self.depth += weight;
        let out = run(self);
        self.depth -= weight;
        out
    }

    /// Definitions first, then the assignments (the last value of a name wins, as in OpenSCAD).
    fn declare(&mut self, stmts: &[Stmt], env: &Env) -> Result<(), String> {
        let mut assigns: Vec<(&str, &Expr)> = Vec::new();
        for s in stmts {
            match s {
                Stmt::ModuleDef { name, params, body } => {
                    let module = Module {
                        params: params.clone(),
                        body: body.clone(),
                    };
                    env.modules.borrow_mut().insert(name.clone(), Rc::new(module));
                }
                Stmt::FuncDef { name, params, expr } => {
                    let function = Function {
                        params: params.clone(),
                        expr: expr.clone(),
                    };
                    env.functions.borrow_mut().insert(name.clone(), Rc::new(function));
                }
                Stmt::Assign { name, value } => match assigns.iter_mut().find(|(n, _)| n == name) {
                    Some(known) => known.1 = value,
                    None => assigns.push((name, value)),
                },
                _ => {}
            }
        }
        for (name, value) in assigns {
            let v = self.eval_expr(value, env)?;
            self.set_var(env, name, v);
        }
        Ok(())
    }

    /// Runs `stmts` as a block of its own in `env`, which must be new.
    fn eval_block(&mut self, stmts: &[Stmt], env: &Env) -> Result<Vec<CsgNode>, String> {
        self.declare(stmts, env)?;
        let mut out = Vec::new();
        for s in stmts {
            out.extend(self.eval_stmt(s, env)?);
        }
        Ok(out)
    }

    fn eval_children(&mut self, stmts: &[Stmt], env: &Env) -> Result<Vec<CsgNode>, String> {
        let inner = Scope::inside(env, Vars::new());
        self.with_specials(Vars::new(), |ev| ev.eval_block(stmts, &inner))
    }

    // ---- Statements ------------------------------------------------------------------------

    /// The one object a statement makes, or `None` when it makes none.
    fn eval_stmt(&mut self, stmt: &Stmt, env: &Env) -> Result<Option<CsgNode>, String> {
        self.deeper(STMT_DEPTH, |ev| ev.eval_stmt_inner(stmt, env))
    }

    fn eval_stmt_inner(&mut self, stmt: &Stmt, env: &Env) -> Result<Option<CsgNode>, String> {
        match stmt {
            Stmt::Assign { .. } | Stmt::ModuleDef { .. } | Stmt::FuncDef { .. } | Stmt::Disabled => Ok(None),
            Stmt::UseInclude(dir) => {
                self.skip(
                    "External file directive skipped",
                    dir,
                    "External use/include files cannot be read in the sandboxed importer.",
                    "external_include_skipped",
                );
                Ok(None)
            }
            Stmt::Block(stmts) if stmts.is_empty() => Ok(None),
            Stmt::Block(stmts) => Ok(Some(CsgNode::Group(self.eval_children(stmts, env)?))),
            Stmt::Root(inner) => {
                let node = self.eval_stmt(inner, env)?;
                self.root.get_or_insert_default().extend(node.clone());
                Ok(node)
            }
            Stmt::If {
                cond,
                then_branch,
                else_branch,
            } => {
                let branch = if self.eval_expr(cond, env)?.as_bool() {
                    then_branch
                } else {
                    else_branch
                };
                if branch.is_empty() {
                    return Ok(None);
                }
                Ok(Some(CsgNode::Group(self.eval_children(branch, env)?)))
            }
            Stmt::Call { name, args, children } => {
                self.objects += 1;
                if self.objects > MAX_OBJECTS {
                    return Err(format!("the script makes more than {MAX_OBJECTS} objects"));
                }
                self.eval_call(name, args, children, env)
            }
        }
    }

    fn expand_iter(&mut self, val: &Val, limit: usize) -> Result<Vec<Val>, String> {
        match val {
            Val::Vec(v) => Ok(v.clone()),
            Val::Str(s) => Ok(s.chars().map(|c| Val::Str(c.to_string())).collect()),
            Val::Range(start, step, end) => {
                let count = (end - start) / step;
                if *step == 0.0 || !count.is_finite() || count < -1e-9 {
                    return Ok(Vec::new());
                }
                let count = (count + 1e-9).floor() as usize + 1;
                if count > limit {
                    return Err(format!(
                        "a loop runs {count} times, more than the {limit} allowed; raise \"Max loop iterations\" in the import options"
                    ));
                }
                Ok((0..count).map(|i| Val::Num(start + step * i as f64)).collect())
            }
            Val::Undef => Ok(Vec::new()),
            single => Ok(vec![single.clone()]),
        }
    }

    /// Runs `each` once for every combination of the loop variables, the last one fastest.
    fn for_each(
        &mut self,
        vars: &[Arg],
        env: &Env,
        limit: usize,
        each: &mut dyn FnMut(&mut Self, &Env) -> Result<(), String>,
    ) -> Result<(), String> {
        let Some((first, rest)) = vars.split_first() else {
            return each(self, env);
        };
        let Some(name) = &first.name else {
            return Err("for() needs a loop variable, such as i = [0:9]".to_string());
        };
        let val = self.eval_expr(&first.value, env)?;
        let items = self.expand_iter(&val, limit)?;
        if items.len() > limit {
            return Err(format!(
                "for({name}) runs {} times, more than the {limit} allowed; raise \"Max loop iterations\" in the import options",
                items.len()
            ));
        }
        for item in items {
            let inner = Scope::inside(env, Vars::new());
            self.with_specials(Vars::new(), |ev| {
                ev.set_var(&inner, name, item);
                ev.for_each(rest, &inner, limit, each)
            })?;
        }
        Ok(())
    }

    fn eval_args(&mut self, args: &[Arg], env: &Env) -> Result<Args, String> {
        let mut out = Args {
            pos: Vec::new(),
            named: Vars::new(),
        };
        for a in args {
            let v = self.eval_expr(&a.value, env)?;
            match &a.name {
                Some(n) => {
                    out.named.insert(n.clone(), v);
                }
                None => out.pos.push(v),
            }
        }
        Ok(out)
    }

    /// `let(...)`: each value sees the ones before it.
    fn bind_let(&mut self, args: &[Arg], env: &Env) -> Result<Env, String> {
        let inner = Scope::inside(env, Vars::new());
        for a in args {
            let v = self.eval_expr(&a.value, &inner)?;
            if let Some(n) = &a.name {
                self.set_var(&inner, n, v);
            }
        }
        Ok(inner)
    }

    /// The parameters' values; defaults are worked out where the module or function was defined.
    fn bind_params(&mut self, params: &[ParamDecl], args: &Args, home: &Env) -> Result<Vars, String> {
        let mut map = Vars::new();
        for (i, p) in params.iter().enumerate() {
            let val = match (args.get(i, &p.name), &p.default) {
                (Some(v), _) => v.clone(),
                (None, Some(def)) => self.eval_expr(def, home)?,
                (None, None) => Val::Undef,
            };
            map.insert(p.name.clone(), val);
        }
        Ok(map)
    }

    fn call_module(
        &mut self,
        module: &Module,
        home: &Env,
        args: &Args,
        given: GivenChildren,
    ) -> Result<CsgNode, String> {
        let mut vars = self.bind_params(&module.params, args, home)?;
        let count = given.stmts.iter().filter(|s| makes_object(s)).count();
        vars.insert("$children".to_string(), Val::Num(count as f64));
        let mut specials = args.specials();
        specials.extend(vars.iter().filter(|(k, _)| k.starts_with('$')).map(|(k, v)| (k.clone(), v.clone())));
        let scope: Env = Rc::new(Scope {
            vars: RefCell::new(vars),
            children: Some(given),
            parent: Some(home.clone()),
            ..Scope::default()
        });
        let nodes = self.deeper(STMT_DEPTH, |ev| {
            ev.with_specials(specials, |ev| ev.eval_block(&module.body, &scope))
        })?;
        Ok(CsgNode::Group(nodes))
    }

    /// `children()`, `children(i)`, `children([i, j])` and `children([i:j])`.
    fn given_children(&mut self, args: &Args, env: &Env) -> Result<Option<CsgNode>, String> {
        let Some((stmts, home)) = env
            .find(|s| s.children.as_ref().map(|c| (c.stmts.clone(), c.env.clone())))
            .map(|(c, _)| c)
        else {
            return Ok(None);
        };
        let wanted: Option<Vec<usize>> = match args.get(0, "index") {
            None | Some(Val::Undef) => None,
            Some(v) => Some(
                self.expand_iter(v, MAX_LIST)?
                    .iter()
                    .filter_map(Val::finite)
                    .filter(|n| *n >= 0.0)
                    .map(|n| n as usize)
                    .collect(),
            ),
        };
        let scope = Scope::inside(&home, Vars::new());
        let nodes = self.deeper(STMT_DEPTH, |ev| {
            ev.with_specials(Vars::new(), |ev| {
                ev.declare(&stmts, &scope)?;
                let objects: Vec<&Stmt> = stmts.iter().filter(|s| makes_object(s)).collect();
                let picked: Vec<&Stmt> = match &wanted {
                    None => objects,
                    Some(idx) => idx.iter().filter_map(|i| objects.get(*i).copied()).collect(),
                };
                let mut out = Vec::new();
                for s in picked {
                    out.extend(ev.eval_stmt(s, &scope)?);
                }
                Ok(out)
            })
        })?;
        Ok(Some(CsgNode::Group(nodes)))
    }

    fn eval_call(
        &mut self,
        name: &str,
        raw_args: &[Arg],
        children: &Rc<Vec<Stmt>>,
        env: &Env,
    ) -> Result<Option<CsgNode>, String> {
        if let Some((module, home)) = env.find(|s| s.modules.borrow().get(name).cloned()) {
            let args = self.eval_args(raw_args, env)?;
            let given = GivenChildren {
                stmts: children.clone(),
                env: env.clone(),
            };
            return self.call_module(&module, &home, &args, given).map(Some);
        }

        match name {
            "for" | "intersection_for" => {
                let mut nodes = Vec::new();
                let limit = self.max_loop_iterations;
                self.for_each(raw_args, env, limit, &mut |ev, inner| {
                    let made = ev.eval_children(children, inner)?;
                    nodes.push(CsgNode::Group(made));
                    Ok(())
                })?;
                return Ok(Some(if name == "for" {
                    CsgNode::Group(nodes)
                } else {
                    CsgNode::Intersection(nodes)
                }));
            }
            "let" | "assign" => {
                let nodes = self.with_specials(Vars::new(), |ev| {
                    let inner = ev.bind_let(raw_args, env)?;
                    ev.eval_children(children, &inner)
                })?;
                return Ok(Some(CsgNode::Group(nodes)));
            }
            _ => {}
        }

        let args = self.eval_args(raw_args, env)?;
        match name {
            "children" | "child" => return self.given_children(&args, env),
            "echo" if children.is_empty() => return Ok(None),
            "assert" => {
                self.check_assert(&args)?;
                if children.is_empty() {
                    return Ok(None);
                }
            }
            _ => {}
        }
        let specials = args.specials();
        self.with_specials(specials, |ev| ev.eval_builtin(name, &args, children, env))
    }

    fn check_assert(&self, args: &Args) -> Result<(), String> {
        if args.get(0, "condition").is_none_or(Val::as_bool) {
            return Ok(());
        }
        let why = args.get(1, "message").map_or(String::new(), |m| format!(": {}", m.text(false)));
        Err(format!("the script's own assert() failed{why}"))
    }

    fn roundness(&self, r: f64) -> Roundness {
        let special = |name: &str, default: f64| {
            self.specials
                .iter()
                .rev()
                .find_map(|s| s.get(name).and_then(Val::finite))
                .unwrap_or(default)
        };
        let n = special("$fn", 0.0);
        if n > 0.0 {
            let fragments = n.clamp(3.0, 1000.0) as usize;
            return Roundness {
                sides: (fragments <= self.polygon_max_sides).then_some(fragments),
                fragments,
            };
        }
        let by_angle = 360.0 / special("$fa", 12.0).max(0.01);
        let by_size = r.abs() * 2.0 * PI / special("$fs", 2.0).max(0.01);
        Roundness {
            sides: None,
            fragments: by_angle.min(by_size).max(5.0).ceil().min(1000.0) as usize,
        }
    }

    fn eval_builtin(
        &mut self,
        name: &str,
        args: &Args,
        children: &[Stmt],
        env: &Env,
    ) -> Result<Option<CsgNode>, String> {
        let nothing = Ok(Some(CsgNode::Group(Vec::new())));
        let node = match name {
            "cube" => {
                let size = args.get(0, "size").and_then(|v| v.as_vec3(1.0)).unwrap_or([1.0; 3]);
                if size.iter().any(|s| *s <= 0.0) {
                    return nothing;
                }
                CsgNode::Cube {
                    size,
                    center: args.flag(1, "center"),
                }
            }
            "cylinder" => {
                let h = args.num(0, "h").unwrap_or(1.0);
                let both = args.named_num("d").map(|d| d * 0.5).or_else(|| args.named_num("r"));
                let r1 = args.radius(1, "r1", "d1").or(both).unwrap_or(1.0);
                let r2 = args.radius(2, "r2", "d2").or(both).unwrap_or(1.0);
                if h <= 0.0 || r1 < 0.0 || r2 < 0.0 || r1.max(r2) <= 0.0 {
                    return nothing;
                }
                CsgNode::Cylinder {
                    h,
                    r1,
                    r2,
                    center: args.flag(3, "center"),
                    round: self.roundness(r1.max(r2)),
                }
            }
            "sphere" | "circle" => {
                let r = args.radius(0, "r", "d").unwrap_or(1.0);
                if r <= 0.0 {
                    return nothing;
                }
                let round = self.roundness(r);
                if name == "sphere" {
                    CsgNode::Sphere { r, round }
                } else {
                    CsgNode::Circle { r, round }
                }
            }
            "square" => {
                let size = args.get(0, "size").and_then(Val::as_vec2).unwrap_or([1.0, 1.0]);
                if size.iter().any(|s| *s <= 0.0) {
                    return nothing;
                }
                CsgNode::Square {
                    size,
                    center: args.flag(1, "center"),
                }
            }
            "polygon" => {
                let points: Vec<_> = args
                    .get(0, "points")
                    .map_or(&[][..], Val::as_list)
                    .iter()
                    .filter_map(Val::as_vec2)
                    .collect();
                let paths = args.get(1, "paths").map_or(&[][..], Val::as_list);
                let pick = |path: &[Val]| -> Vec<[f64; 2]> {
                    index_list(path).iter().filter_map(|i| points.get(*i).copied()).collect()
                };
                let loops = match paths.first() {
                    None => vec![points],
                    Some(Val::Num(_)) => vec![pick(paths)],
                    Some(_) => paths.iter().map(|p| pick(p.as_list())).collect(),
                };
                CsgNode::Polygon { loops }
            }
            "polyhedron" => {
                let faces = args.get(1, "faces").or_else(|| args.named.get("triangles"));
                CsgNode::Polyhedron {
                    points: args
                        .get(0, "points")
                        .map_or(&[][..], Val::as_list)
                        .iter()
                        .filter_map(|p| p.as_vec3(0.0))
                        .collect(),
                    faces: faces
                        .map_or(&[][..], Val::as_list)
                        .iter()
                        .map(|f| index_list(f.as_list()))
                        .collect(),
                }
            }
            "linear_extrude" => {
                let height = args.num(0, "height").or_else(|| args.named_num("h")).unwrap_or(100.0);
                let children = self.eval_children(children, env)?;
                if height <= 0.0 {
                    return nothing;
                }
                CsgNode::LinearExtrude {
                    height,
                    center: args.named.get("center").is_some_and(Val::as_bool),
                    twist: args.named_num("twist").unwrap_or(0.0),
                    slices: args.named_num("slices").filter(|n| *n >= 1.0).map(|n| n as usize),
                    scale: args.named.get("scale").and_then(Val::as_vec2).unwrap_or([1.0, 1.0]).map(|s| s.max(0.0)),
                    children,
                }
            }
            "rotate_extrude" => {
                let angle = args.num(0, "angle").unwrap_or(360.0);
                if let Some(sides) = self.roundness(1.0).sides {
                    self.report.add(
                        Severity::Info,
                        "rotate_extrude made round",
                        &format!("$fn = {sides}"),
                        "OpenSCAD turns the outline in a few straight steps; SolidCraft turns it as a true round.",
                        "rotate_extrude_round",
                    );
                }
                let children = self.eval_children(children, env)?;
                if angle == 0.0 {
                    return nothing;
                }
                CsgNode::RotateExtrude {
                    angle: angle.clamp(-360.0, 360.0),
                    start: args.named_num("start").unwrap_or(0.0),
                    children,
                }
            }
            "offset" => {
                let round = args.get(0, "r").and_then(Val::finite);
                let delta = args.named_num("delta");
                if args.flag(2, "chamfer") {
                    self.report.add(
                        Severity::Info,
                        "offset() corners not chamfered",
                        "offset(chamfer = true)",
                        "The outline is offset with sharp corners.",
                        "offset_chamfer",
                    );
                }
                CsgNode::Offset {
                    amount: delta.or(round).unwrap_or(1.0),
                    round: delta.is_none(),
                    children: self.eval_children(children, env)?,
                }
            }
            "translate" | "rotate" | "scale" | "mirror" | "multmatrix" => {
                let motion = motion(name, args);
                CsgNode::Transform(motion, self.eval_children(children, env)?)
            }
            "union" => CsgNode::Union(self.eval_children(children, env)?),
            "difference" => CsgNode::Difference(self.eval_children(children, env)?),
            "intersection" => CsgNode::Intersection(self.eval_children(children, env)?),
            "hull" => CsgNode::Hull(self.eval_children(children, env)?),
            "minkowski" => CsgNode::Minkowski(self.eval_children(children, env)?),
            "color" | "render" | "group" | "echo" | "assert" => CsgNode::Group(self.eval_children(children, env)?),
            "resize" => {
                self.skip(
                    "resize() left out",
                    "resize",
                    "The object is imported at the size it has without resize().",
                    "resize_skipped",
                );
                CsgNode::Group(self.eval_children(children, env)?)
            }
            other => {
                self.skip(
                    "Unsupported OpenSCAD module skipped",
                    other,
                    "This OpenSCAD module is outside the supported clean-room subset.",
                    "unsupported_module",
                );
                return Ok(None);
            }
        };
        Ok(Some(node))
    }

    // ---- Expressions -----------------------------------------------------------------------

    fn eval_expr(&mut self, expr: &Expr, env: &Env) -> Result<Val, String> {
        self.deeper(EXPR_DEPTH, |ev| ev.eval_expr_inner(expr, env))
    }

    fn eval_expr_inner(&mut self, expr: &Expr, env: &Env) -> Result<Val, String> {
        match expr {
            Expr::Number(n) => Ok(Val::Num(*n)),
            Expr::Bool(b) => Ok(Val::Bool(*b)),
            Expr::Str(s) => Ok(Val::Str(s.clone())),
            Expr::Undef => Ok(Val::Undef),
            Expr::Var(name) => Ok(self.get_var(env, name)),
            Expr::VecLit(items) => {
                let mut out = Vec::with_capacity(items.len());
                for it in items {
                    self.eval_list_item(it, env, &mut out)?;
                }
                Ok(Val::Vec(out))
            }
            Expr::Range { start, step, end } => {
                let start = self.eval_expr(start, env)?.as_num();
                let end = self.eval_expr(end, env)?.as_num();
                let step = match step {
                    Some(s) => self.eval_expr(s, env)?.as_num().map(Some),
                    None => Some(None),
                };
                Ok(match (start, step, end) {
                    (Some(s), Some(Some(st)), Some(e)) => Val::Range(s, st, e),
                    // Without a step OpenSCAD counts up, from whichever end is lower.
                    (Some(s), Some(None), Some(e)) => Val::Range(s.min(e), 1.0, s.max(e)),
                    _ => Val::Undef,
                })
            }
            Expr::Unary { op, expr } => {
                let v = self.eval_expr(expr, env)?;
                Ok(match op {
                    UnOp::Neg => negate(v),
                    UnOp::Not => Val::Bool(!v.as_bool()),
                })
            }
            Expr::Binary { op, lhs, rhs } => {
                let l = self.eval_expr(lhs, env)?;
                match op {
                    BinOp::And if !l.as_bool() => return Ok(Val::Bool(false)),
                    BinOp::Or if l.as_bool() => return Ok(Val::Bool(true)),
                    _ => {}
                }
                let r = self.eval_expr(rhs, env)?;
                Ok(binop(*op, &l, &r))
            }
            Expr::Ternary {
                cond,
                then_e,
                else_e,
            } => {
                let branch = if self.eval_expr(cond, env)?.as_bool() {
                    then_e
                } else {
                    else_e
                };
                self.eval_expr(branch, env)
            }
            Expr::Index { target, idx } => {
                let t = self.eval_expr(target, env)?;
                let i = self.eval_expr(idx, env)?.finite();
                Ok(match (t, i) {
                    (Val::Vec(arr), Some(n)) if n >= 0.0 => arr.get(n as usize).cloned().unwrap_or(Val::Undef),
                    (Val::Str(s), Some(n)) if n >= 0.0 => {
                        s.chars().nth(n as usize).map_or(Val::Undef, |c| Val::Str(c.to_string()))
                    }
                    (Val::Range(a, s, b), Some(n)) => {
                        [a, s, b].get(n as usize).map_or(Val::Undef, |x| Val::Num(*x))
                    }
                    _ => Val::Undef,
                })
            }
            Expr::Member { target, name } => {
                let t = self.eval_expr(target, env)?;
                let i = match name.as_str() {
                    "x" => 0,
                    "y" => 1,
                    "z" => 2,
                    _ => return Ok(Val::Undef),
                };
                Ok(t.as_list().get(i).cloned().unwrap_or(Val::Undef))
            }
            Expr::Call { name, args } => self.eval_func_call(name, args, env),
            Expr::Let { args, body } => {
                self.with_specials(Vars::new(), |ev| {
                    let inner = ev.bind_let(args, env)?;
                    ev.eval_expr(body, &inner)
                })
            }
            Expr::Assert { args, body } => {
                let args = self.eval_args(args, env)?;
                self.check_assert(&args)?;
                self.eval_expr(body, env)
            }
        }
    }

    fn push_entry(&mut self, out: &mut Vec<Val>, val: Val) -> Result<(), String> {
        // The whole script shares one budget, so that nested lists cannot fill the memory.
        self.list_entries += 1;
        if self.list_entries > 50 * MAX_LIST {
            return Err("the script's lists are too long".to_string());
        }
        out.push(val);
        Ok(())
    }

    fn eval_list_item(&mut self, item: &ListItem, env: &Env, out: &mut Vec<Val>) -> Result<(), String> {
        self.deeper(EXPR_DEPTH, |ev| ev.eval_list_item_inner(item, env, out))
    }

    fn eval_list_item_inner(&mut self, item: &ListItem, env: &Env, out: &mut Vec<Val>) -> Result<(), String> {
        match item {
            ListItem::Expr(e) => {
                let v = self.eval_expr(e, env)?;
                self.push_entry(out, v)
            }
            ListItem::Each(inner) => {
                let mut made = Vec::new();
                self.eval_list_item(inner, env, &mut made)?;
                for v in made {
                    for x in self.expand_iter(&v, MAX_LIST)? {
                        self.push_entry(out, x)?;
                    }
                }
                Ok(())
            }
            ListItem::If {
                cond,
                then_item,
                else_item,
            } => {
                if self.eval_expr(cond, env)?.as_bool() {
                    self.eval_list_item(then_item, env, out)
                } else if let Some(e) = else_item {
                    self.eval_list_item(e, env, out)
                } else {
                    Ok(())
                }
            }
            ListItem::Let { args, body } => {
                let inner = self.bind_let(args, env)?;
                self.eval_list_item(body, &inner, out)
            }
            ListItem::For { vars, body } => self.for_each(vars, env, MAX_LIST, &mut |ev, inner| {
                ev.eval_list_item(body, inner, out)
            }),
            ListItem::ForC { init, cond, next, body } => {
                let mut scope = self.bind_let(init, env)?;
                let mut rounds = 0;
                while self.eval_expr(cond, &scope)?.as_bool() {
                    rounds += 1;
                    if rounds > MAX_LIST {
                        return Err(format!("a list loop runs more than {MAX_LIST} times"));
                    }
                    self.eval_list_item(body, &scope, out)?;
                    // The new values are worked out from the old ones, in a scope beside it.
                    let mut vars = scope.vars.borrow().clone();
                    let values = self.eval_args(next, &scope)?;
                    vars.extend(values.named);
                    scope = Scope::inside(env, vars);
                }
                Ok(())
            }
        }
    }

    fn eval_func_call(&mut self, name: &str, raw_args: &[Arg], env: &Env) -> Result<Val, String> {
        let args = self.eval_args(raw_args, env)?;
        if let Some((f, home)) = env.find(|s| s.functions.borrow().get(name).cloned()) {
            let vars = self.bind_params(&f.params, &args, &home)?;
            let scope = Scope::inside(&home, vars);
            return self.deeper(EXPR_DEPTH, |ev| {
                ev.with_specials(args.specials(), |ev| ev.eval_expr(&f.expr, &scope))
            });
        }
        if let Some(v) = builtin_function(name, &args.pos) {
            return Ok(v);
        }
        self.skip(
            "Unsupported OpenSCAD function",
            name,
            "The function's value is unknown, so what depends on it is missing or wrong.",
            "unsupported_function",
        );
        Ok(Val::Undef)
    }
}

fn makes_object(stmt: &Stmt) -> bool {
    match stmt {
        Stmt::Assign { .. } | Stmt::ModuleDef { .. } | Stmt::FuncDef { .. } | Stmt::UseInclude(_) | Stmt::Disabled => {
            false
        }
        Stmt::Block(s) => !s.is_empty(),
        _ => true,
    }
}

fn index_list(items: &[Val]) -> Vec<usize> {
    items
        .iter()
        .filter_map(Val::finite)
        .filter(|n| *n >= 0.0)
        .map(|n| n as usize)
        .collect()
}

fn motion(name: &str, args: &Args) -> Motion {
    let zero = [0.0; 3];
    match name {
        "translate" => Motion::Translate(args.get(0, "v").and_then(|v| v.as_vec3(0.0)).unwrap_or(zero)),
        "scale" => Motion::Scale(args.get(0, "v").and_then(|v| v.as_vec3(1.0)).unwrap_or([1.0; 3])),
        "mirror" => Motion::Mirror(args.get(0, "v").and_then(|v| v.as_vec3(0.0)).unwrap_or(zero)),
        "multmatrix" => {
            let mut m = Affine::IDENTITY;
            let rows = args.get(0, "m").map_or(&[][..], Val::as_list);
            for (row, given) in m.0.iter_mut().zip(rows) {
                for (cell, v) in row.iter_mut().zip(given.as_list()) {
                    *cell = v.finite().unwrap_or(*cell);
                }
            }
            Motion::Matrix(m)
        }
        _ => {
            let a = args.get(0, "a");
            if let (Some(angle), Some(axis @ Val::Vec(_))) = (a.and_then(Val::finite), args.get(1, "v")) {
                let axis = axis.as_vec3(0.0).unwrap_or(zero);
                return Motion::RotateAxis { angle, axis };
            }
            match a {
                Some(Val::Num(_)) => Motion::RotateEuler([0.0, 0.0, a.and_then(Val::finite).unwrap_or(0.0)]),
                Some(v) => {
                    let at = |i: usize| v.as_list().get(i).and_then(Val::finite).unwrap_or(0.0);
                    Motion::RotateEuler([at(0), at(1), at(2)])
                }
                None => Motion::RotateEuler(zero),
            }
        }
    }
}

fn negate(v: Val) -> Val {
    match v {
        Val::Num(n) => Val::Num(-n),
        Val::Vec(arr) => Val::Vec(arr.into_iter().map(negate).collect()),
        _ => Val::Undef,
    }
}

fn binop(op: BinOp, l: &Val, r: &Val) -> Val {
    match op {
        BinOp::And => Val::Bool(l.as_bool() && r.as_bool()),
        BinOp::Or => Val::Bool(l.as_bool() || r.as_bool()),
        BinOp::Eq => Val::Bool(l == r),
        BinOp::Ne => Val::Bool(l != r),
        BinOp::Lt | BinOp::Le | BinOp::Gt | BinOp::Ge => {
            let order = match (l, r) {
                (Val::Str(a), Val::Str(b)) => Some(a.cmp(b)),
                (Val::Num(a), Val::Num(b)) => a.partial_cmp(b),
                _ => return Val::Undef,
            };
            Val::Bool(order.is_some_and(|o| match op {
                BinOp::Lt => o.is_lt(),
                BinOp::Le => o.is_le(),
                BinOp::Gt => o.is_gt(),
                _ => o.is_ge(),
            }))
        }
        BinOp::Mul => multiply(l, r),
        _ => match (l, r) {
            (Val::Num(a), Val::Num(b)) => Val::Num(match op {
                BinOp::Add => a + b,
                BinOp::Sub => a - b,
                BinOp::Div => a / b,
                BinOp::Mod => a % b,
                _ => a.powf(*b),
            }),
            (Val::Vec(a), Val::Vec(b)) if matches!(op, BinOp::Add | BinOp::Sub) => {
                Val::Vec(a.iter().zip(b).map(|(x, y)| binop(op, x, y)).collect())
            }
            (Val::Vec(a), Val::Num(_)) if op == BinOp::Div => Val::Vec(a.iter().map(|x| binop(op, x, r)).collect()),
            _ => Val::Undef,
        },
    }
}

/// Numbers, a vector times a number, and the vector and matrix products.
fn multiply(l: &Val, r: &Val) -> Val {
    match (l, r) {
        (Val::Num(a), Val::Num(b)) => Val::Num(a * b),
        (Val::Vec(v), n @ Val::Num(_)) | (n @ Val::Num(_), Val::Vec(v)) => {
            Val::Vec(v.iter().map(|x| multiply(x, n)).collect())
        }
        (Val::Vec(a), Val::Vec(b)) => {
            let is_matrix = |v: &[Val]| matches!(v.first(), Some(Val::Vec(_)));
            match (is_matrix(a), is_matrix(b)) {
                (true, _) => Val::Vec(a.iter().map(|row| multiply(row, r)).collect()),
                (false, true) => {
                    // row vector times matrix
                    let width = b.first().map_or(0, |row| row.as_list().len());
                    let column = |j: usize| {
                        let col = b.iter().map(|row| row.as_list().get(j).cloned().unwrap_or(Val::Undef));
                        Val::Vec(col.collect())
                    };
                    Val::Vec((0..width).map(|j| multiply(l, &column(j))).collect())
                }
                (false, false) if a.len() == b.len() => {
                    let sum: Option<f64> = a.iter().zip(b).map(|(x, y)| Some(x.as_num()? * y.as_num()?)).sum();
                    sum.map_or(Val::Undef, Val::Num)
                }
                _ => Val::Undef,
            }
        }
        _ => Val::Undef,
    }
}

/// `None` for a function this importer does not know.
fn builtin_function(name: &str, pos: &[Val]) -> Option<Val> {
    let first = pos.first().unwrap_or(&Val::Undef);
    let n0 = first.as_num();
    let n1 = pos.get(1).and_then(Val::as_num);
    let one = |f: fn(f64) -> f64| n0.map_or(Val::Undef, |n| Val::Num(f(n)));
    let nums = || -> Vec<f64> {
        match pos {
            [Val::Vec(v)] => v.iter().filter_map(Val::as_num).collect(),
            _ => pos.iter().filter_map(Val::as_num).collect(),
        }
    };
    Some(match name {
        // OpenSCAD's trigonometry is in degrees.
        "sin" => one(sin_deg),
        "cos" => one(cos_deg),
        "tan" => one(|d| sin_deg(d) / cos_deg(d)),
        "asin" => one(|n| n.asin().to_degrees()),
        "acos" => one(|n| n.acos().to_degrees()),
        "atan" => one(|n| n.atan().to_degrees()),
        "atan2" => match (n0, n1) {
            (Some(y), Some(x)) => Val::Num(y.atan2(x).to_degrees()),
            _ => Val::Undef,
        },
        "sqrt" => one(f64::sqrt),
        "abs" => one(f64::abs),
        "floor" => one(f64::floor),
        "ceil" => one(f64::ceil),
        "round" => one(f64::round),
        "sign" => one(|n| if n == 0.0 { 0.0 } else { n.signum() }),
        "exp" => one(f64::exp),
        "ln" => one(f64::ln),
        "log" => match (n0, n1) {
            (Some(base), Some(n)) => Val::Num(n.log(base)),
            _ => one(f64::log10),
        },
        "pow" => match (n0, n1) {
            (Some(a), Some(b)) => Val::Num(a.powf(b)),
            _ => Val::Undef,
        },
        "min" => nums().into_iter().reduce(f64::min).map_or(Val::Undef, Val::Num),
        "max" => nums().into_iter().reduce(f64::max).map_or(Val::Undef, Val::Num),
        "norm" => Val::Num(first.as_list().iter().filter_map(Val::as_num).map(|n| n * n).sum::<f64>().sqrt()),
        "cross" => match (first.as_list(), pos.get(1).map_or(&[][..], Val::as_list)) {
            ([ax, ay], [bx, by]) => match (ax.as_num(), ay.as_num(), bx.as_num(), by.as_num()) {
                (Some(ax), Some(ay), Some(bx), Some(by)) => Val::Num(ax * by - ay * bx),
                _ => Val::Undef,
            },
            _ => match (first.as_vec3(0.0), pos.get(1).and_then(|v| v.as_vec3(0.0))) {
                (Some(a), Some(b)) => Val::Vec(crate::node::cross(a, b).map(Val::Num).to_vec()),
                _ => Val::Undef,
            },
        },
        "len" => match first {
            Val::Vec(v) => Val::Num(v.len() as f64),
            Val::Str(s) => Val::Num(s.chars().count() as f64),
            _ => Val::Undef,
        },
        "concat" => {
            let mut out = Vec::new();
            for v in pos {
                match v {
                    Val::Vec(items) => out.extend(items.iter().cloned()),
                    single => out.push(single.clone()),
                }
            }
            Val::Vec(out)
        }
        "str" => Val::Str(pos.iter().map(|v| v.text(false)).collect()),
        "chr" => match n0.and_then(|n| char::from_u32(n as u32)) {
            Some(c) => Val::Str(c.to_string()),
            None => Val::Undef,
        },
        "ord" => match first {
            Val::Str(s) => s.chars().next().map_or(Val::Undef, |c| Val::Num(f64::from(c as u32))),
            _ => Val::Undef,
        },
        "lookup" => lookup(n0, pos.get(1).map_or(&[][..], Val::as_list)),
        "is_undef" => Val::Bool(*first == Val::Undef),
        "is_num" => Val::Bool(n0.is_some()),
        "is_bool" => Val::Bool(matches!(first, Val::Bool(_))),
        "is_string" => Val::Bool(matches!(first, Val::Str(_))),
        "is_list" => Val::Bool(matches!(first, Val::Vec(_))),
        "is_function" => Val::Bool(false),
        "version" => Val::Vec([2021.0, 1.0, 0.0].map(Val::Num).to_vec()),
        "version_num" => Val::Num(20_210_100.0),
        _ => return None,
    })
}

/// Straight lines between the table's `[key, value]` pairs, flat beyond its ends.
fn lookup(key: Option<f64>, table: &[Val]) -> Val {
    let Some(key) = key else {
        return Val::Undef;
    };
    let mut pairs: Vec<[f64; 2]> = table.iter().filter_map(Val::as_vec2).collect();
    pairs.sort_by(|a, b| a[0].total_cmp(&b[0]));
    let (Some(first), Some(last)) = (pairs.first(), pairs.last()) else {
        return Val::Undef;
    };
    if key <= first[0] {
        return Val::Num(first[1]);
    }
    for w in pairs.windows(2) {
        let ([x0, y0], [x1, y1]) = (w[0], w[1]);
        if key <= x1 {
            let t = if x1 > x0 { (key - x0) / (x1 - x0) } else { 1.0 };
            return Val::Num(y0 + (y1 - y0) * t);
        }
    }
    Val::Num(last[1])
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::tokenize;
    use crate::parser::parse;

    fn run(src: &str) -> (Vec<CsgNode>, Evaluator) {
        let ast = parse(&tokenize(src).unwrap()).unwrap();
        let mut ev = Evaluator::new(256, 8);
        let nodes = ev.eval_program(&ast).unwrap();
        (nodes, ev)
    }

    /// Every cube's x size, in order: a way to look at values.
    fn sizes(nodes: &[CsgNode]) -> Vec<f64> {
        nodes
            .iter()
            .flat_map(|n| match n {
                CsgNode::Cube { size, .. } => vec![size[0]],
                other => sizes(other.children()),
            })
            .collect()
    }

    fn cubes(src: &str) -> Vec<f64> {
        sizes(&run(src).0)
    }

    #[test]
    fn a_loop_or_module_is_one_object() {
        let (nodes, _) = run("module m() { cube(1); cube(2); } difference() { m(); for (i = [3:4]) cube(i); }");
        let CsgNode::Difference(parts) = &nodes[0] else { panic!("{nodes:?}") };
        assert_eq!(parts.len(), 2);
        assert_eq!(sizes(&parts[..1]), [1.0, 2.0]);
        assert_eq!(sizes(&parts[1..]), [3.0, 4.0]);
    }

    #[test]
    fn definitions_may_follow_their_use() {
        assert_eq!(cubes("m(); module m() cube(f(2)); function f(x) = x * k; k = 5;"), [10.0]);
        assert_eq!(cubes("a = 1; cube(a); a = 2;"), [2.0]);
    }

    #[test]
    fn a_module_does_not_see_its_callers_variables() {
        assert_eq!(cubes("r = 2; module p() cube(r); module b(r = 10) p(); b();"), [2.0]);
        assert_eq!(cubes("v = 1; if (true) { v = 2; cube(v); } cube(v);"), [2.0, 1.0]);
    }

    #[test]
    fn children_keep_their_own_scope() {
        assert_eq!(cubes("module c() children(); module d() c() children(); d() cube(3);"), [3.0]);
        assert_eq!(cubes("module c(i = 9) children(); for (i = [1:2]) c() cube(i);"), [1.0, 2.0]);
        assert_eq!(
            cubes("module c() for (i = [0:$children - 1]) children($children - 1 - i); c() { cube(1); cube(2); cube(3); }"),
            [3.0, 2.0, 1.0]
        );
    }

    #[test]
    fn endless_recursion_is_refused() {
        // A debug build needs more stack than a test thread has.
        let run = || {
            let ast = parse(&tokenize("module m() m(); m();").unwrap()).unwrap();
            Evaluator::new(256, 8).eval_program(&ast).unwrap_err()
        };
        let error = std::thread::Builder::new().stack_size(64 << 20).spawn(run).unwrap().join().unwrap();
        assert!(error.contains("calls itself"), "{error}");
    }

    #[test]
    fn lists_and_vectors() {
        assert_eq!(cubes("p = [for (i = [0:3]) if (i != 1) i * 2 else 9]; for (x = p) cube(x + 1);"), [1.0, 10.0, 5.0, 7.0]);
        assert_eq!(cubes("v = [1, 2] + [3, 4]; cube(v.x + v.y); cube([1, 2] * [3, 4]);"), [10.0, 11.0]);
        assert_eq!(cubes("l = [for (i = 1, s = 0; i < 4; s = s + i, i = i + 1) s]; cube(1 + l[2]);"), [4.0]);
        assert_eq!(cubes("for (x = [1, 2], y = [10, 20]) cube(x + y);"), [11.0, 21.0, 12.0, 22.0]);
        assert_eq!(cubes("cube(len(concat([1], [2, 3], 4)));"), [4.0]);
    }

    #[test]
    fn modifiers_leave_out_or_single_out() {
        assert_eq!(cubes("*cube(1); %cube(2); #cube(3); cube(4);"), [3.0, 4.0]);
        assert_eq!(cubes("cube(1); translate([1, 0, 0]) !cube(2);"), [2.0]);
    }

    #[test]
    fn low_fn_means_a_polygon() {
        let sides = |src: &str| match &run(src).0[0] {
            CsgNode::Cylinder { round, .. } => *round,
            other => panic!("{other:?}"),
        };
        assert_eq!(sides("cylinder(r = 3, h = 2, $fn = 6);").sides, Some(6));
        assert_eq!(sides("$fn = 60; cylinder(r = 3, h = 2);").sides, None);
        assert_eq!(sides("cylinder(r = 10, h = 2);").fragments, 30);
    }

    #[test]
    fn unknown_names_are_reported() {
        let (_, ev) = run("cube(search(1, [1])); surface(\"a.png\"); surface(\"b.png\");");
        assert_eq!(ev.report.items.len(), 2);
        assert_eq!(ev.report.skipped, 3);
    }

    #[test]
    fn lookup_interpolates() {
        assert_eq!(cubes("cube(lookup(5, [[0, 10], [10, 20]])); cube(lookup(99, [[0, 10], [10, 20]]));"), [15.0, 20.0]);
    }
}
