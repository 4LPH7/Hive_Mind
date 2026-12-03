//! Session codices (v2.6.0, CODEX-02). `hive codex write <project> <json>` turns a hive-ace checkpoint
//! record into an immutable vault note `codices/<project>/YYYY-MM-DD-<sha8>.md`; its frontmatter carries the
//! body's sha256 for tamper detection (CODEX-04). Each dead end also becomes a DEAD_END trace.
//! Rendering preserves the legacy codex note format.

mod context;
mod handoff;
mod note;
mod record;
mod store;

pub use context::*;
pub use handoff::*;
pub use note::*;
pub use record::*;
pub use store::*;

#[cfg(test)]
mod tests;
