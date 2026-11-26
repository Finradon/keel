//! Aggregates one directory into the metrics JSON and the detail report.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

use serde::Serialize;

use crate::callables::{Callable, callables, mass};
use crate::clones::clone_lines;
use crate::error::Error;
use crate::prod::{ProdFile, macro_defs, parse_file};
use crate::rules::{self, Hit};
use crate::{config, files};

/// CC above this counts as high (Radon's bound, as in SlopCodeBench).
pub const HIGH_CC: u32 = 10;

/// The contract. Field order is the output order.
#[derive(Debug, Serialize)]
pub struct Metrics {
    pub version: &'static str,
    pub loc: usize,
    pub max_cc: u32,
    pub high_cc_fns: usize,
    pub erosion: f64,
    pub verbosity: f64,
    pub clone_ratio: f64,
    pub lint_ratio: f64,
    pub callables: usize,
    /// Token lines of test code. Every other count is over production code only.
    pub test_loc: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verbosity_local: Option<f64>,
}

pub struct Analysis {
    pub metrics: Metrics,
    pub callables: Vec<Callable>,
    pub clone_lines: BTreeSet<(PathBuf, usize)>,
    pub hits: Vec<Hit>,
    pub local_hits: Vec<Hit>,
    pub macros: Vec<(PathBuf, String, usize)>,
}

pub fn analyze(root: &Path) -> Result<Analysis, Error> {
    if !root.is_dir() {
        return Err(Error::Usage(format!(
            "{} is not a directory",
            root.display()
        )));
    }
    let cfg = config::load(root)?;
    let parsed = files::discover(root, &cfg)?
        .iter()
        .map(|rel| parse_file(root, rel))
        .collect::<Result<Vec<_>, _>>()?;
    let (prod, test_modules) = split_test_modules(parsed);
    // Test files that don't parse are fixtures, not tests: they are skipped.
    let test_files: Vec<ProdFile> = files::discover_tests(root, &cfg)?
        .iter()
        .filter_map(|rel| parse_file(root, rel).ok())
        .collect();

    let loc: usize = prod.iter().map(|f| f.lines.len()).sum();
    let all_callables: Vec<Callable> = prod.iter().flat_map(callables).collect();
    let clone_lines = clone_lines(&prod);
    let core = rules::core();
    let hits: Vec<Hit> = prod.iter().flat_map(|f| rules::scan(&core, f)).collect();
    let local_hits = match &cfg.local_rules {
        Some(dir) => {
            let local = rules::load_local(dir)?;
            Some(
                prod.iter()
                    .flat_map(|f| rules::scan(&local, f))
                    .collect::<Vec<_>>(),
            )
        }
        None => None,
    };

    let rule_lines = hit_lines(&hits);
    let flagged = rule_lines.union(&clone_lines).count();
    let metrics = Metrics {
        version: env!("CARGO_PKG_VERSION"),
        loc,
        max_cc: all_callables.iter().map(|c| c.cc).max().unwrap_or(0),
        high_cc_fns: all_callables.iter().filter(|c| c.cc > HIGH_CC).count(),
        erosion: erosion(&all_callables),
        verbosity: ratio(flagged, loc),
        clone_ratio: ratio(clone_lines.len(), loc),
        lint_ratio: ratio(rule_lines.len(), loc),
        callables: all_callables.len(),
        test_loc: test_loc(&prod, test_modules.iter().chain(&test_files)),
        verbosity_local: local_hits.as_ref().map(|h| ratio(hit_lines(h).len(), loc)),
    };
    let macros = prod
        .iter()
        .flat_map(|f| {
            macro_defs(f)
                .into_iter()
                .map(|(name, line)| (f.path.clone(), name, line))
        })
        .collect();
    Ok(Analysis {
        metrics,
        callables: all_callables,
        clone_lines,
        hits,
        local_hits: local_hits.unwrap_or_default(),
        macros,
    })
}

/// Splits off files declared as test modules elsewhere
/// (`#[cfg(test)] mod tests;`) and everything under their directories:
/// returns (production files, test module files).
fn split_test_modules(files: Vec<ProdFile>) -> (Vec<ProdFile>, Vec<ProdFile>) {
    let test_paths: BTreeSet<PathBuf> = files.iter().flat_map(|f| f.test_paths.clone()).collect();
    files
        .into_iter()
        .partition(|f| !test_paths.iter().any(|t| f.path.starts_with(t)))
}

/// Test lines inside production files, plus every line of the test-only files.
fn test_loc<'a>(prod: &[ProdFile], test_only: impl Iterator<Item = &'a ProdFile>) -> usize {
    let inline: usize = prod
        .iter()
        .map(|f| f.all_lines.difference(&f.lines).count())
        .sum();
    inline + test_only.map(|f| f.all_lines.len()).sum::<usize>()
}

fn hit_lines(hits: &[Hit]) -> BTreeSet<(PathBuf, usize)> {
    hits.iter().map(|h| (h.path.clone(), h.line)).collect()
}

fn erosion(all: &[Callable]) -> f64 {
    let total: f64 = all.iter().map(mass).sum();
    let high: f64 = all.iter().filter(|c| c.cc > HIGH_CC).map(mass).sum();
    if total == 0.0 {
        0.0
    } else {
        round4(high / total)
    }
}

fn ratio(part: usize, whole: usize) -> f64 {
    if whole == 0 {
        0.0
    } else {
        round4(part as f64 / whole as f64)
    }
}

fn round4(x: f64) -> f64 {
    // `+ 0.0` turns -0.0 (an empty f64 sum) into 0.0, so the output never shows a sign.
    (x * 10_000.0).round() / 10_000.0 + 0.0
}

/// Plain text for a human reading diffs. Not part of the contract.
pub fn render_detail(a: &Analysis) -> String {
    let mut out = String::new();
    let mut heaviest: Vec<&Callable> = a.callables.iter().collect();
    heaviest.sort_by(|x, y| {
        mass(y)
            .total_cmp(&mass(x))
            .then_with(|| (&x.path, x.line).cmp(&(&y.path, y.line)))
    });
    section(&mut out, "Heaviest callables (top 10 by CC * sqrt(SLOC))");
    for c in heaviest.iter().take(10) {
        let _ = writeln!(
            out,
            "  {}:{} {} cc={} sloc={} mass={:.2}",
            c.path.display(),
            c.line,
            c.name,
            c.cc,
            c.sloc,
            mass(c)
        );
    }
    section(&mut out, "Clone regions");
    for (path, first, last) in regions(&a.clone_lines) {
        let _ = writeln!(out, "  {}:{first}-{last}", path.display());
    }
    section(&mut out, "Rule hits");
    for h in a.hits.iter().chain(&a.local_hits) {
        let _ = writeln!(out, "  {} {}:{}", h.rule, h.path.display(), h.line);
    }
    section(&mut out, "Macro definitions (not measured for CC)");
    for (path, name, line) in &a.macros {
        let _ = writeln!(out, "  {}:{line} {name}!", path.display());
    }
    out
}

fn section(out: &mut String, title: &str) {
    if !out.is_empty() {
        out.push('\n');
    }
    out.push_str(title);
    out.push('\n');
}

/// Runs of consecutive clone lines per file.
fn regions(lines: &BTreeSet<(PathBuf, usize)>) -> Vec<(PathBuf, usize, usize)> {
    let mut out: Vec<(PathBuf, usize, usize)> = Vec::new();
    for (path, line) in lines {
        match out.last_mut() {
            Some((p, _, last)) if p == path && *last + 1 == *line => *last = *line,
            _ => out.push((path.clone(), *line, *line)),
        }
    }
    out
}
