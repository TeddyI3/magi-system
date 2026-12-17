//! Testo che non controlliamo (output dei comandi, errori delle CLI, risposte
//! dei modelli, file letti):
//!
//! - [`clean`]: lo ripulisce prima che arrivi al terminale;
//! - [`fence`]: lo recinta nei prompt, così non si fa passare per istruzioni;
//! - [`ids`]: identificatori casuali, per i recinti e le cartelle temporanee.
//!
//! Nessuna dipendenza: è lo strato più basso del workspace.

pub mod clean;
pub mod fence;
pub mod ids;

pub use clean::{clean, one_line, truncate};

/// The JSON object inside a reply that may have other text around it.
pub fn json_object(text: &str) -> Option<&str> {
    let start = text.find('{')?;
    let end = text.rfind('}').filter(|e| *e > start)?;
    Some(&text[start..=end])
}
