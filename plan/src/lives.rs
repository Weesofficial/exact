//! The HTTP sources declared `live` (LLP 1016.004).

use crate::{Plan, SourcesId};

impl Plan {
    /// Whether any source is `live`.
    pub fn has_live_sources(&self) -> bool {
        #[cfg(exact_live_reads)]
        {
            !self.lives.is_empty()
        }
        #[cfg(not(exact_live_reads))]
        {
            false
        }
    }

    /// Whether source `source` is `live`.
    pub fn is_live(&self, source: SourcesId) -> bool {
        #[cfg(exact_live_reads)]
        {
            self.lives.iter().any(|row| row.source == source)
        }
        #[cfg(not(exact_live_reads))]
        {
            let _ = source;
            false
        }
    }

    #[cfg(exact_live_reads)]
    pub(crate) fn validate_lives(&self) -> Result<(), crate::PlanError> {
        let mut fetches = self.fetches.iter();
        for (i, row) in self.lives.iter().enumerate() {
            // Both tables are in source order, so one pass also refuses a repeated row.
            if !fetches.any(|f| f.source == row.source) {
                return Err(crate::PlanError::BadReference {
                    table: "lives",
                    row: i as u32,
                    field: "source",
                });
            }
        }
        Ok(())
    }
}
