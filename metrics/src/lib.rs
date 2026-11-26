//! Code-quality metrics for production Rust code. See the design doc in
//! `docs/superpowers/specs/2026-11-26-rust-metrics-design.md`.

pub mod callables;
pub mod clones;
pub mod config;
pub mod error;
pub mod files;
pub mod prod;
pub mod report;
pub mod rules;
