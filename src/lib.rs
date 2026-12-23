/// `2.9.1+<short HEAD>[-dirty]`: the package version plus the commit it was built from (build.rs). The one
/// version string for `hive --version` and the MCP `serverInfo.version`.
pub const VERSION: &str = concat!(env!("CARGO_PKG_VERSION"), "+", env!("HIVE_GIT_SHA"));

pub mod ace;
pub mod agents;
pub mod artifact;
pub mod bench;
pub mod chunk;
pub mod clients;
pub mod codex;
pub mod common;
pub mod eval;
pub mod exposure;
pub mod fusion;
pub mod git_read;
pub mod governance;
pub mod graph;
pub mod graph_arch;
pub mod graph_impact;
pub mod graph_span;
pub mod health;
pub mod hooks;
pub mod hygiene;
pub mod index;
pub mod ledger;
pub mod lint;
pub mod mcp;
pub mod miner;
pub mod note;
pub mod packer;
pub mod policy;
pub mod quorum;
pub mod ratchet;
pub mod ratchet_rules;
pub mod replay;
pub mod scoring;
pub mod secrets;
#[cfg(feature = "semantic")]
pub mod semantic;
pub mod snapshot;
pub mod tokens;
pub mod trace;
pub mod ui;
pub mod vault_files;
