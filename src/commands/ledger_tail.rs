use anyhow::Result;
use crate::context_ledger;

pub fn execute(
    context_file: Option<String>,
    n: usize,
    _pretty: bool, // Kept for compatibility
) -> Result<()> {
    context_ledger::tail_context(context_file, n)?;
    Ok(())
}