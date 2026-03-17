use anyhow::Result;
use crate::context_ledger;

pub fn execute(
    context_file: Option<String>,
    _drop_invalid: bool, // Kept for compatibility, but not needed for plain text
) -> Result<()> {
    // Keep last 100 sections by default
    context_ledger::vacuum_context(context_file, 100)?;
    Ok(())
}