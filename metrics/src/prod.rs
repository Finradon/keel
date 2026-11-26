//! The production model of one file: its syntax tree without test code,
//! the lines that hold production tokens, and the test modules it declares
//! in other files.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use proc_macro2::{Delimiter, TokenStream, TokenTree};
use quote::ToTokens;
use syn::visit::Visit;
use syn::visit_mut::VisitMut;
use syn::{Attribute, ImplItem, Item, Stmt, TraitItem};

use crate::error::Error;

pub struct ProdFile {
    /// Relative to the measured root.
    pub path: PathBuf,
    pub source: String,
    /// The syntax tree with every test item removed.
    pub ast: syn::File,
    /// 1-based lines holding at least one production token (doc comments excluded).
    pub lines: BTreeSet<usize>,
    /// The same, counting test code too.
    pub all_lines: BTreeSet<usize>,
    /// Files and directories, relative to the root, declared here as test modules.
    pub test_paths: Vec<PathBuf>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawTok {
    pub text: String,
    pub is_literal: bool,
    /// 1-based line where the token starts.
    pub line: usize,
    /// 1-based line where it ends (differs only for multi-line literals).
    pub end_line: usize,
    /// 0-based column, in characters.
    pub col: usize,
}

impl RawTok {
    /// Every line the token spans.
    pub fn lines(&self) -> std::ops::RangeInclusive<usize> {
        self.line..=self.end_line
    }
}

pub fn parse_file(root: &Path, rel: &Path) -> Result<ProdFile, Error> {
    let bytes = fs::read(root.join(rel)).map_err(|e| Error::Io {
        path: rel.to_path_buf(),
        message: e.to_string(),
    })?;
    let source = String::from_utf8(bytes).map_err(|_| Error::Parse {
        path: rel.to_path_buf(),
        line: 0,
        column: 0,
        message: "not valid UTF-8".to_string(),
    })?;
    parse_str(rel, &source)
}

pub fn parse_str(rel: &Path, src: &str) -> Result<ProdFile, Error> {
    let mut ast = syn::parse_file(src).map_err(|e| {
        let start = e.span().start();
        Error::Parse {
            path: rel.to_path_buf(),
            line: start.line,
            column: start.column,
            message: e.to_string(),
        }
    })?;
    let all_lines = token_lines(&ast);
    let mut stripper = TestStripper {
        module_dir: module_dir(rel),
        file_dir: rel.parent().unwrap_or(Path::new("")).to_path_buf(),
        inline: Vec::new(),
        test_paths: Vec::new(),
    };
    if is_test(&ast.attrs) {
        ast.items.clear();
        ast.attrs.clear();
        ast.shebang = None;
    } else {
        stripper.visit_file_mut(&mut ast);
    }
    let lines = token_lines(&ast);
    Ok(ProdFile {
        path: rel.to_path_buf(),
        source: src.to_string(),
        ast,
        lines,
        all_lines,
        test_paths: stripper.test_paths,
    })
}

fn token_lines(ast: &syn::File) -> BTreeSet<usize> {
    tokens(ast.to_token_stream())
        .iter()
        .flat_map(RawTok::lines)
        .collect()
}

/// Flattens a token stream in source order. A group yields its open
/// delimiter, its contents and its close delimiter. Doc-comment attributes
/// (`#[doc = ...]`, `#![doc = ...]`) and tokens without a source position
/// are dropped.
pub fn tokens(ts: TokenStream) -> Vec<RawTok> {
    let mut out = Vec::new();
    flatten(ts, &mut out);
    out
}

fn flatten(ts: TokenStream, out: &mut Vec<RawTok>) {
    let trees: Vec<TokenTree> = ts.into_iter().collect();
    let mut i = 0;
    while i < trees.len() {
        if let Some(len) = doc_attr_len(&trees[i..]) {
            i += len;
            continue;
        }
        match &trees[i] {
            TokenTree::Group(group) => {
                let (open, close) = delimiter_text(group.delimiter());
                push(out, open, false, group.span_open());
                flatten(group.stream(), out);
                push(out, close, false, group.span_close());
            }
            TokenTree::Ident(ident) => push(out, &ident.to_string(), false, ident.span()),
            TokenTree::Punct(punct) => push(out, &punct.as_char().to_string(), false, punct.span()),
            TokenTree::Literal(lit) => push(out, &lit.to_string(), true, lit.span()),
        }
        i += 1;
    }
}

fn push(out: &mut Vec<RawTok>, text: &str, is_literal: bool, span: proc_macro2::Span) {
    let start = span.start();
    if text.is_empty() || start.line == 0 {
        return;
    }
    out.push(RawTok {
        text: text.to_string(),
        is_literal,
        line: start.line,
        end_line: span.end().line.max(start.line),
        col: start.column,
    });
}

fn delimiter_text(delimiter: Delimiter) -> (&'static str, &'static str) {
    match delimiter {
        Delimiter::Parenthesis => ("(", ")"),
        Delimiter::Brace => ("{", "}"),
        Delimiter::Bracket => ("[", "]"),
        Delimiter::None => ("", ""),
    }
}

/// The number of token trees a doc attribute starting here takes, if any.
fn doc_attr_len(trees: &[TokenTree]) -> Option<usize> {
    let TokenTree::Punct(pound) = trees.first()? else {
        return None;
    };
    if pound.as_char() != '#' {
        return None;
    }
    let bang = matches!(trees.get(1), Some(TokenTree::Punct(p)) if p.as_char() == '!');
    let group_at = if bang { 2 } else { 1 };
    let TokenTree::Group(group) = trees.get(group_at)? else {
        return None;
    };
    let mut inner = group.stream().into_iter();
    let is_doc = group.delimiter() == Delimiter::Bracket
        && matches!(inner.next(), Some(TokenTree::Ident(i)) if i == "doc")
        && matches!(inner.next(), Some(TokenTree::Punct(p)) if p.as_char() == '=');
    is_doc.then_some(group_at + 1)
}

/// The `macro_rules!` definitions left in the production tree, with their lines.
pub fn macro_defs(f: &ProdFile) -> Vec<(String, usize)> {
    struct Finder(Vec<(String, usize)>);
    impl<'a> Visit<'a> for Finder {
        fn visit_item_macro(&mut self, node: &'a syn::ItemMacro) {
            if let Some(ident) = &node.ident {
                let line = node.mac.path.segments[0].ident.span().start().line;
                self.0.push((ident.to_string(), line));
            }
            syn::visit::visit_item_macro(self, node);
        }
    }
    let mut finder = Finder(Vec::new());
    finder.visit_file(&f.ast);
    finder.0
}

/// `#[cfg(...)]` mentioning `test` outside `not(...)`, or an attribute whose
/// path ends in `test` (`#[test]`, `#[tokio::test]`, ...).
pub fn is_test(attrs: &[Attribute]) -> bool {
    attrs.iter().any(|attr| {
        let path = attr.path();
        let is_test_attr = path.segments.last().is_some_and(|s| s.ident == "test");
        let is_test_cfg = path.is_ident("cfg")
            && attr
                .meta
                .require_list()
                .is_ok_and(|list| mentions_test(list.tokens.clone()));
        is_test_attr || is_test_cfg
    })
}

fn mentions_test(ts: TokenStream) -> bool {
    let trees: Vec<TokenTree> = ts.into_iter().collect();
    let mut i = 0;
    while i < trees.len() {
        match &trees[i] {
            TokenTree::Ident(ident) if ident == "not" => {
                // Skip the negated predicate together with `not`.
                if matches!(trees.get(i + 1), Some(TokenTree::Group(_))) {
                    i += 1;
                }
            }
            TokenTree::Ident(ident) if ident == "test" => return true,
            TokenTree::Group(group) if mentions_test(group.stream()) => return true,
            _ => {}
        }
        i += 1;
    }
    false
}

/// The directory a file's child modules live in.
fn module_dir(rel: &Path) -> PathBuf {
    let parent = rel.parent().unwrap_or(Path::new(""));
    let owns_dir = rel
        .file_name()
        .is_some_and(|n| n == "lib.rs" || n == "main.rs" || n == "mod.rs");
    match rel.file_stem() {
        Some(stem) if !owns_dir => parent.join(stem),
        _ => parent.to_path_buf(),
    }
}

struct TestStripper {
    module_dir: PathBuf,
    file_dir: PathBuf,
    inline: Vec<String>,
    test_paths: Vec<PathBuf>,
}

impl TestStripper {
    fn record_test_module(&mut self, module: &syn::ItemMod) {
        if module.content.is_some() {
            return;
        }
        let explicit = module.attrs.iter().find_map(|attr| match &attr.meta {
            syn::Meta::NameValue(nv) if nv.path.is_ident("path") => match &nv.value {
                syn::Expr::Lit(syn::ExprLit {
                    lit: syn::Lit::Str(s),
                    ..
                }) => Some(s.value()),
                _ => None,
            },
            _ => None,
        });
        let inline: PathBuf = self.inline.iter().collect();
        if let Some(path) = explicit {
            self.test_paths.push(self.file_dir.join(&inline).join(path));
            return;
        }
        let base = self.module_dir.join(&inline);
        let name = module.ident.to_string();
        self.test_paths.push(base.join(format!("{name}.rs")));
        self.test_paths.push(base.join(&name).join("mod.rs"));
        self.test_paths.push(base.join(&name));
    }

    fn keep_item(&mut self, item: &Item) -> bool {
        if !is_test(item_attrs(item)) {
            return true;
        }
        if let Item::Mod(module) = item {
            self.record_test_module(module);
        }
        false
    }

    fn retain_items(&mut self, items: &mut Vec<Item>) {
        items.retain(|item| self.keep_item(item));
    }
}

impl VisitMut for TestStripper {
    fn visit_file_mut(&mut self, file: &mut syn::File) {
        self.retain_items(&mut file.items);
        syn::visit_mut::visit_file_mut(self, file);
    }

    fn visit_item_mod_mut(&mut self, module: &mut syn::ItemMod) {
        if let Some((_, items)) = &mut module.content {
            self.inline.push(module.ident.to_string());
            self.retain_items(items);
            for item in items.iter_mut() {
                self.visit_item_mut(item);
            }
            self.inline.pop();
        }
    }

    fn visit_item_impl_mut(&mut self, node: &mut syn::ItemImpl) {
        node.items.retain(|item| !is_test(impl_item_attrs(item)));
        syn::visit_mut::visit_item_impl_mut(self, node);
    }

    fn visit_item_trait_mut(&mut self, node: &mut syn::ItemTrait) {
        node.items.retain(|item| !is_test(trait_item_attrs(item)));
        syn::visit_mut::visit_item_trait_mut(self, node);
    }

    fn visit_block_mut(&mut self, block: &mut syn::Block) {
        block.stmts.retain(|stmt| match stmt {
            Stmt::Item(item) => !is_test(item_attrs(item)),
            _ => true,
        });
        syn::visit_mut::visit_block_mut(self, block);
    }
}

fn item_attrs(item: &Item) -> &[Attribute] {
    match item {
        Item::Const(i) => &i.attrs,
        Item::Enum(i) => &i.attrs,
        Item::ExternCrate(i) => &i.attrs,
        Item::Fn(i) => &i.attrs,
        Item::ForeignMod(i) => &i.attrs,
        Item::Impl(i) => &i.attrs,
        Item::Macro(i) => &i.attrs,
        Item::Mod(i) => &i.attrs,
        Item::Static(i) => &i.attrs,
        Item::Struct(i) => &i.attrs,
        Item::Trait(i) => &i.attrs,
        Item::TraitAlias(i) => &i.attrs,
        Item::Type(i) => &i.attrs,
        Item::Union(i) => &i.attrs,
        Item::Use(i) => &i.attrs,
        _ => &[],
    }
}

fn impl_item_attrs(item: &ImplItem) -> &[Attribute] {
    match item {
        ImplItem::Const(i) => &i.attrs,
        ImplItem::Fn(i) => &i.attrs,
        ImplItem::Type(i) => &i.attrs,
        ImplItem::Macro(i) => &i.attrs,
        _ => &[],
    }
}

fn trait_item_attrs(item: &TraitItem) -> &[Attribute] {
    match item {
        TraitItem::Const(i) => &i.attrs,
        TraitItem::Fn(i) => &i.attrs,
        TraitItem::Type(i) => &i.attrs,
        TraitItem::Macro(i) => &i.attrs,
        _ => &[],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::{Path, PathBuf};

    fn ln(src: &str) -> Vec<usize> {
        parse_str(Path::new("src/x.rs"), src)
            .unwrap()
            .lines
            .into_iter()
            .collect()
    }

    fn test_paths(rel: &str, src: &str) -> Vec<PathBuf> {
        parse_str(Path::new(rel), src).unwrap().test_paths
    }

    fn paths(list: &[&str]) -> Vec<PathBuf> {
        list.iter().map(PathBuf::from).collect()
    }

    #[test]
    fn code_lines_only() {
        assert_eq!(
            ln("//! d\n/// d\nfn a() {\n    // c\n\n    1;\n}\n"),
            [3, 6, 7]
        );
    }

    #[test]
    fn multi_line_literal_lines_count() {
        assert_eq!(
            ln("fn a() {\n    let s = \"x\n y\n z\";\n}\n"),
            [1, 2, 3, 4, 5]
        );
    }

    #[test]
    fn cfg_test_mod_dropped() {
        assert_eq!(
            ln("fn a() {}\n#[cfg(test)]\nmod tests {\n    fn b() {}\n}\n"),
            [1]
        );
    }

    #[test]
    fn cfg_all_test_dropped() {
        assert_eq!(
            ln("fn a() {}\n#[cfg(all(test, feature = \"x\"))]\nfn b() {}\n"),
            [1]
        );
    }

    #[test]
    fn cfg_not_test_kept() {
        assert_eq!(ln("fn a() {}\n#[cfg(not(test))]\nfn c() {}\n"), [1, 2, 3]);
    }

    #[test]
    fn test_attrs_dropped() {
        for attr in ["#[test]", "#[tokio::test]", "#[gpui::test]"] {
            let src = format!("fn a() {{}}\n{attr}\nfn t() {{}}\n");
            assert_eq!(ln(&src), [1], "{attr}");
        }
    }

    #[test]
    fn nested_test_items_dropped() {
        let src = "impl S {\n    fn a() {}\n    #[cfg(test)]\n    fn b() {}\n}\n";
        assert_eq!(ln(src), [1, 2, 5]);
    }

    #[test]
    fn test_items_in_fn_bodies_dropped() {
        let src = "fn a() {\n    #[cfg(test)]\n    fn b() {}\n}\n";
        assert_eq!(ln(src), [1, 4]);
    }

    #[test]
    fn whole_file_cfg_test() {
        assert_eq!(ln("#![cfg(test)]\nfn a() {}\n"), Vec::<usize>::new());
    }

    #[test]
    fn test_mod_paths() {
        let decl = "#[cfg(test)]\nmod tests;\n";
        assert_eq!(
            test_paths("src/lib.rs", decl),
            paths(&["src/tests.rs", "src/tests/mod.rs", "src/tests"])
        );
        assert_eq!(
            test_paths("src/foo.rs", decl),
            paths(&["src/foo/tests.rs", "src/foo/tests/mod.rs", "src/foo/tests"])
        );
        assert_eq!(
            test_paths("src/foo/mod.rs", decl),
            paths(&["src/foo/tests.rs", "src/foo/tests/mod.rs", "src/foo/tests"])
        );
        assert_eq!(
            test_paths(
                "src/lib.rs",
                "#[cfg(test)]\n#[path = \"t.rs\"]\nmod tests;\n"
            ),
            paths(&["src/t.rs"])
        );
        assert_eq!(
            test_paths("src/lib.rs", "mod a {\n    #[cfg(test)]\n    mod b;\n}\n"),
            paths(&["src/a/b.rs", "src/a/b/mod.rs", "src/a/b"])
        );
    }

    #[test]
    fn non_test_mod_decl_has_no_test_paths() {
        assert!(test_paths("src/lib.rs", "mod util;\n").is_empty());
    }

    #[test]
    fn parse_error_has_position() {
        match parse_str(Path::new("src/x.rs"), "fn a( {") {
            Err(Error::Parse { path, line, .. }) => {
                assert_eq!(path, PathBuf::from("src/x.rs"));
                assert_eq!(line, 1);
            }
            other => panic!("expected parse error, got {:?}", other.map(|f| f.lines)),
        }
    }

    #[test]
    fn macro_defs_listed() {
        let f = parse_str(Path::new("src/x.rs"), "macro_rules! m { () => {} }").unwrap();
        assert_eq!(macro_defs(&f), [("m".to_string(), 1)]);
    }

    #[test]
    fn tokens_carry_line_and_column() {
        let f = parse_str(Path::new("src/x.rs"), "fn a() {\n    \"s\";\n}\n").unwrap();
        let toks = tokens(quote::ToTokens::to_token_stream(&f.ast));
        let lit = toks.iter().find(|t| t.is_literal).unwrap();
        assert_eq!((lit.line, lit.col), (2, 4));
        assert_eq!(toks.first().unwrap().text, "fn");
        assert_eq!(toks.last().unwrap().text, "}");
    }
}
