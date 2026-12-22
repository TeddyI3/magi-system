//! Text we do not control (output of commands, errors of the CLIs, replies of the
//! models, files that were read):
//!
//! - [`mod@clean`]: cleans it before it reaches the terminal;
//! - [`fence`]: fences it in the prompts, so it cannot pass for instructions;
//! - [`ids`]: random identifiers, for the fences and the temporary folders.
//!
//! No dependencies: it is the lowest layer of the workspace.

pub mod clean;
pub mod fence;
pub mod ids;

pub use clean::{clean, one_line, plain, truncate};

/// The JSON object inside a reply that may have other text around it.
pub fn json_object(text: &str) -> Option<&str> {
    let start = text.find('{')?;
    let end = text.rfind('}').filter(|e| *e > start)?;
    Some(&text[start..=end])
}
