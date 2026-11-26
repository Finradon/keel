//! Clone lines: token windows of length K that occur at least twice
//! without overlapping, after literals are normalised.

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;

use quote::ToTokens;
use syn::visit_mut::VisitMut;

use crate::prod::{ProdFile, RawTok, tokens};

/// Clone window length, in tokens.
pub const K: usize = 50;

const LITERAL: &str = "$lit";

/// The file's production tokens without `use` items, literals replaced by
/// one placeholder.
pub fn clone_tokens(f: &ProdFile) -> Vec<RawTok> {
    let mut ast = f.ast.clone();
    UseStripper.visit_file_mut(&mut ast);
    tokens(ast.to_token_stream())
        .into_iter()
        .map(|mut t| {
            if t.is_literal {
                t.text = LITERAL.to_string();
            }
            t
        })
        .collect()
}

/// Every (file, line) that holds a token of a cloned window.
pub fn clone_lines(files: &[ProdFile]) -> BTreeSet<(PathBuf, usize)> {
    let streams: Vec<Vec<RawTok>> = files.iter().map(clone_tokens).collect();
    let mut ids: HashMap<&str, u32> = HashMap::new();
    let interned: Vec<Vec<u32>> = streams
        .iter()
        .map(|toks| {
            toks.iter()
                .map(|t| {
                    let next = ids.len() as u32;
                    *ids.entry(t.text.as_str()).or_insert(next)
                })
                .collect()
        })
        .collect();

    // Window contents -> occurrences (file index, start), in file and start order.
    let mut windows: HashMap<&[u32], Vec<(usize, usize)>> = HashMap::new();
    for (fi, seq) in interned.iter().enumerate() {
        for (start, window) in seq.windows(K).enumerate() {
            windows.entry(window).or_default().push((fi, start));
        }
    }

    let mut lines = BTreeSet::new();
    for occurrences in windows.values() {
        if !has_two_disjoint(occurrences) {
            continue;
        }
        for &(fi, start) in occurrences {
            for t in &streams[fi][start..start + K] {
                lines.extend(t.lines().map(|line| (files[fi].path.clone(), line)));
            }
        }
    }
    lines
}

/// Whether at least two occurrences can be picked whose token ranges don't
/// overlap. Occurrences arrive sorted by (file, start).
fn has_two_disjoint(occurrences: &[(usize, usize)]) -> bool {
    let Some(&(first_file, first_start)) = occurrences.first() else {
        return false;
    };
    occurrences
        .iter()
        .skip(1)
        .any(|&(fi, start)| fi != first_file || start >= first_start + K)
}

struct UseStripper;

impl VisitMut for UseStripper {
    fn visit_file_mut(&mut self, file: &mut syn::File) {
        file.items.retain(|item| !matches!(item, syn::Item::Use(_)));
        syn::visit_mut::visit_file_mut(self, file);
    }

    fn visit_item_mod_mut(&mut self, module: &mut syn::ItemMod) {
        if let Some((_, items)) = &mut module.content {
            items.retain(|item| !matches!(item, syn::Item::Use(_)));
        }
        syn::visit_mut::visit_item_mod_mut(self, module);
    }

    fn visit_block_mut(&mut self, block: &mut syn::Block) {
        block
            .stmts
            .retain(|stmt| !matches!(stmt, syn::Stmt::Item(syn::Item::Use(_))));
        syn::visit_mut::visit_block_mut(self, block);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::prod::parse_str;
    use std::path::Path;

    fn file(name: &str, src: &str) -> ProdFile {
        parse_str(Path::new(name), src).unwrap()
    }

    fn flagged(files: &[ProdFile], name: &str) -> Vec<usize> {
        clone_lines(files)
            .into_iter()
            .filter(|(p, _)| p == Path::new(name))
            .map(|(_, line)| line)
            .collect()
    }

    /// `n` lines of `let a<i> = g(<lit>);` (8 tokens each), idents from `prefix`.
    fn lets(n: usize, prefix: &str, lit: &str) -> String {
        (0..n)
            .map(|i| format!("    let {prefix}{i} = g({lit});\n"))
            .collect()
    }

    #[test]
    fn literal_only_difference_is_clone() {
        let a = file("a.rs", &format!("fn f() {{\n{}}}\n", lets(8, "a", "1")));
        let b = file("b.rs", &format!("fn f() {{\n{}}}\n", lets(8, "a", "\"s\"")));
        let all: Vec<usize> = (1..=10).collect();
        let files = [a, b];
        assert_eq!(flagged(&files, "a.rs"), all);
        assert_eq!(flagged(&files, "b.rs"), all);
    }

    #[test]
    fn renamed_is_not_clone() {
        let a = file("a.rs", &format!("fn f() {{\n{}}}\n", lets(8, "a", "1")));
        let b = file("b.rs", &format!("fn f() {{\n{}}}\n", lets(8, "z", "1")));
        assert!(clone_lines(&[a, b]).is_empty());
    }

    /// `fn <name>() { ... }` whose tokens from `(` to the final `}` are
    /// exactly `shared` long, the same in every file.
    fn shared_run(name: &str, shared: usize) -> String {
        let body = shared - 4; // `( ) {` and `}`
        let mut stmts: Vec<String> = (0..body / 2).map(|i| format!("    x{i};\n")).collect();
        if body % 2 == 1 {
            stmts.pop();
            stmts.push("    -y;\n".to_string()); // 3 tokens instead of 2
        }
        format!("fn {name}() {{\n{}}}\n", stmts.concat())
    }

    #[test]
    fn threshold_50_is_clone() {
        let files = [
            file("a.rs", &shared_run("fa", 50)),
            file("b.rs", &shared_run("fb", 50)),
        ];
        assert!(!flagged(&files, "a.rs").is_empty());
    }

    #[test]
    fn threshold_49_is_not_clone() {
        let files = [
            file("a.rs", &shared_run("fa", 49)),
            file("b.rs", &shared_run("fb", 49)),
        ];
        assert!(clone_lines(&files).is_empty());
    }

    fn rows(r: usize) -> ProdFile {
        let units = ".child(Label::new(\"x\"))\n".repeat(r);
        file(
            "ui.rs",
            &format!("fn f() {{\n    let v = div()\n{units};\n}}\n"),
        )
    }

    #[test]
    fn periodic_stretch_short_is_not_clone() {
        assert!(clone_lines(&[rows(9)]).is_empty());
    }

    #[test]
    fn periodic_stretch_long_is_clone() {
        assert!(!clone_lines(&[rows(10)]).is_empty());
    }

    #[test]
    fn use_items_ignored() {
        let names: Vec<String> = (0..30).map(|i| format!("b{i}")).collect();
        let use_list = format!("use a::{{{}}};\n", names.join(", "));
        let a = file("a.rs", &format!("{use_list}fn fa() {{}}\n"));
        let b = file("b.rs", &format!("{use_list}fn fb() {{}}\n"));
        assert!(clone_lines(&[a, b]).is_empty());
    }

    #[test]
    fn within_one_file() {
        let src = format!(
            "fn f1() {{\n{}}}\nfn mid() {{\n{}}}\nfn f2() {{\n{}}}\n",
            lets(8, "a", "1"),
            lets(8, "m", "1"),
            lets(8, "a", "2")
        );
        let got = flagged(&[file("one.rs", &src)], "one.rs");
        assert!(got.contains(&2) && got.contains(&9));
        assert!(got.contains(&22) && got.contains(&29));
        assert!(!got.contains(&15));
    }

    #[test]
    fn clone_tokens_normalise_literals_and_skip_use() {
        let f = file("a.rs", "use x::y;\nfn f() { g(\"s\", 1); }\n");
        let texts: Vec<String> = clone_tokens(&f).into_iter().map(|t| t.text).collect();
        assert_eq!(
            texts,
            [
                "fn", "f", "(", ")", "{", "g", "(", "$lit", ",", "$lit", ")", ";", "}"
            ]
        );
    }
}
