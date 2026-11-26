//! Callables (functions, methods, closures) with their cyclomatic complexity
//! and source lines, as the design doc defines them.

use std::collections::BTreeSet;
use std::path::PathBuf;

use proc_macro2::TokenStream;
use quote::ToTokens;
use syn::visit::Visit;

use crate::prod::{ProdFile, RawTok, tokens};

#[derive(Debug, Clone, PartialEq)]
pub struct Callable {
    pub path: PathBuf,
    /// The function's name, or `<closure>`.
    pub name: String,
    /// Line of the callable's first token (attributes excluded).
    pub line: usize,
    pub cc: u32,
    pub sloc: usize,
}

pub fn mass(c: &Callable) -> f64 {
    f64::from(c.cc) * (c.sloc as f64).sqrt()
}

/// Every callable in the file, in source order.
pub fn callables(f: &ProdFile) -> Vec<Callable> {
    let mut collector = Collector::default();
    collector.visit_file(&f.ast);
    let found = collector.found;
    found
        .iter()
        .enumerate()
        .map(|(i, c)| {
            let children: Vec<(Pos, Pos)> = found
                .iter()
                .filter(|other| other.parent == Some(i))
                .filter_map(|other| other.extent())
                .collect();
            let lines: BTreeSet<usize> = c
                .toks
                .iter()
                .filter(|t| !children.iter().any(|&(a, b)| (a..=b).contains(&pos(t))))
                .flat_map(RawTok::lines)
                .collect();
            Callable {
                path: f.path.clone(),
                name: c.name.clone(),
                line: c.toks.first().map_or(0, |t| t.line),
                cc: c.cc,
                sloc: lines.len(),
            }
        })
        .collect()
}

type Pos = (usize, usize);

fn pos(t: &RawTok) -> Pos {
    (t.line, t.col)
}

struct Found {
    name: String,
    toks: Vec<RawTok>,
    cc: u32,
    parent: Option<usize>,
}

impl Found {
    fn extent(&self) -> Option<(Pos, Pos)> {
        Some((pos(self.toks.first()?), pos(self.toks.last()?)))
    }
}

#[derive(Default)]
struct Collector {
    found: Vec<Found>,
    stack: Vec<usize>,
}

impl Collector {
    fn enter(&mut self, name: String, ts: TokenStream) {
        self.found.push(Found {
            name,
            toks: tokens(ts),
            cc: 1,
            parent: self.stack.last().copied(),
        });
        self.stack.push(self.found.len() - 1);
    }

    fn leave(&mut self) {
        self.stack.pop();
    }

    fn add(&mut self, n: usize) {
        if let Some(&top) = self.stack.last() {
            self.found[top].cc += n as u32;
        }
    }
}

/// The tokens of a function without its attributes.
fn fn_tokens(vis: &dyn ToTokens, sig: &syn::Signature, block: &syn::Block) -> TokenStream {
    let mut ts = vis.to_token_stream();
    sig.to_tokens(&mut ts);
    block.to_tokens(&mut ts);
    ts
}

impl<'a> Visit<'a> for Collector {
    fn visit_item_fn(&mut self, node: &'a syn::ItemFn) {
        self.enter(
            node.sig.ident.to_string(),
            fn_tokens(&node.vis, &node.sig, &node.block),
        );
        syn::visit::visit_item_fn(self, node);
        self.leave();
    }

    fn visit_impl_item_fn(&mut self, node: &'a syn::ImplItemFn) {
        self.enter(
            node.sig.ident.to_string(),
            fn_tokens(&node.vis, &node.sig, &node.block),
        );
        syn::visit::visit_impl_item_fn(self, node);
        self.leave();
    }

    fn visit_trait_item_fn(&mut self, node: &'a syn::TraitItemFn) {
        let Some(block) = &node.default else {
            return syn::visit::visit_trait_item_fn(self, node);
        };
        self.enter(
            node.sig.ident.to_string(),
            fn_tokens(&TokenStream::new(), &node.sig, block),
        );
        syn::visit::visit_trait_item_fn(self, node);
        self.leave();
    }

    fn visit_expr_closure(&mut self, node: &'a syn::ExprClosure) {
        let mut bare = node.clone();
        bare.attrs.clear();
        self.enter("<closure>".to_string(), bare.to_token_stream());
        syn::visit::visit_expr_closure(self, node);
        self.leave();
    }

    fn visit_expr_if(&mut self, node: &'a syn::ExprIf) {
        self.add(1);
        syn::visit::visit_expr_if(self, node);
    }

    fn visit_expr_while(&mut self, node: &'a syn::ExprWhile) {
        self.add(1);
        syn::visit::visit_expr_while(self, node);
    }

    fn visit_expr_for_loop(&mut self, node: &'a syn::ExprForLoop) {
        self.add(1);
        syn::visit::visit_expr_for_loop(self, node);
    }

    fn visit_local(&mut self, node: &'a syn::Local) {
        if node
            .init
            .as_ref()
            .is_some_and(|init| init.diverge.is_some())
        {
            self.add(1);
        }
        syn::visit::visit_local(self, node);
    }

    fn visit_expr_match(&mut self, node: &'a syn::ExprMatch) {
        self.add(node.arms.len().saturating_sub(1));
        syn::visit::visit_expr_match(self, node);
    }

    /// Arm guards: syn 3 keeps them in the pattern.
    fn visit_pat_guard(&mut self, node: &'a syn::PatGuard) {
        self.add(1);
        syn::visit::visit_pat_guard(self, node);
    }

    fn visit_expr_binary(&mut self, node: &'a syn::ExprBinary) {
        if matches!(node.op, syn::BinOp::And(_) | syn::BinOp::Or(_)) {
            self.add(1);
        }
        syn::visit::visit_expr_binary(self, node);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prod::parse_str;
    use std::path::Path;

    fn calls(src: &str) -> Vec<Callable> {
        callables(&parse_str(Path::new("src/x.rs"), src).unwrap())
    }

    fn cc(body: &str) -> u32 {
        calls(&format!("fn f() {{ {body} }}"))[0].cc
    }

    fn summary(src: &str) -> Vec<(String, u32, usize)> {
        calls(src)
            .into_iter()
            .map(|c| (c.name, c.cc, c.sloc))
            .collect()
    }

    #[test]
    fn straight_line_is_1() {
        assert_eq!(cc("let a = 1; g(a);"), 1);
    }

    #[test]
    fn if_else_if() {
        assert_eq!(cc("if a {} else if b {} else {}"), 3);
    }

    #[test]
    fn if_let() {
        assert_eq!(cc("if let Some(x) = o { g(x); }"), 2);
    }

    #[test]
    fn while_and_while_let() {
        assert_eq!(cc("while a {} while let Some(x) = it.next() { g(x); }"), 3);
    }

    #[test]
    fn for_loop() {
        assert_eq!(cc("for x in xs { g(x); }"), 2);
    }

    #[test]
    fn loop_not_counted() {
        assert_eq!(cc("loop { break; }"), 1);
    }

    #[test]
    fn let_else() {
        assert_eq!(cc("let Some(x) = o else { return };"), 2);
    }

    #[test]
    fn match_arms() {
        assert_eq!(cc("match n { 0 => a(), 1 => b(), 2 => c(), _ => d() }"), 4);
        assert_eq!(
            cc("match n { 0 => a(), 1 if z => b(), 2 => c(), _ => d() }"),
            5
        );
    }

    #[test]
    fn bool_ops() {
        assert_eq!(cc("let x = a && b || c;"), 3);
    }

    #[test]
    fn question_mark_not_counted() {
        assert_eq!(cc("g()?;"), 1);
    }

    #[test]
    fn closure_split() {
        let src = "fn f() { let g = |x: i32| if x > 0 { 1 } else { 2 }; if true {} }";
        let got: Vec<(String, u32)> = calls(src).into_iter().map(|c| (c.name, c.cc)).collect();
        assert_eq!(got, [("f".to_string(), 2), ("<closure>".to_string(), 2)]);
    }

    #[test]
    fn sloc_shared_line() {
        let src = "fn f(v: &[i32]) {\n    v.iter().map(|x| x + 1).count();\n}\n";
        assert_eq!(
            summary(src),
            [("f".to_string(), 1, 3), ("<closure>".to_string(), 1, 1)]
        );
    }

    #[test]
    fn closure_own_lines_leave_parent() {
        let src = "fn f() {\n    let g = |x: i32| {\n        x + 1\n    };\n}\n";
        assert_eq!(
            summary(src),
            [("f".to_string(), 1, 4), ("<closure>".to_string(), 1, 3)]
        );
    }

    #[test]
    fn methods_and_trait_defaults() {
        let src = "impl S { fn a(&self) {} }\ntrait T { fn b(&self) {} fn c(&self); }\n";
        let names: Vec<String> = calls(src).into_iter().map(|c| c.name).collect();
        assert_eq!(names, ["a", "b"]);
    }

    #[test]
    fn nested_fn() {
        let src = "fn outer() { fn inner() { if a {} } if b {} }";
        assert_eq!(
            summary(src)
                .into_iter()
                .map(|(n, c, _)| (n, c))
                .collect::<Vec<_>>(),
            [("outer".to_string(), 2), ("inner".to_string(), 2)]
        );
    }

    #[test]
    fn closure_in_static() {
        let got = summary("static F: fn(i32) -> i32 = |x| x;");
        assert_eq!(got, [("<closure>".to_string(), 1, 1)]);
    }

    #[test]
    fn macro_body_opaque() {
        assert!(calls("macro_rules! m { () => { fn x() { if a {} } } }").is_empty());
    }

    #[test]
    fn attrs_not_in_sloc() {
        assert_eq!(summary("#[inline]\nfn f() {}\n"), [("f".to_string(), 1, 1)]);
    }

    #[test]
    fn line_is_first_token_line() {
        let got = calls("\n#[inline]\npub fn f() {}\n");
        assert_eq!(got[0].line, 3);
    }

    #[test]
    fn mass_is_cc_times_sqrt_sloc() {
        let c = Callable {
            path: "a.rs".into(),
            name: "f".into(),
            line: 1,
            cc: 3,
            sloc: 9,
        };
        assert_eq!(mass(&c), 9.0);
    }
}
