//! A **piggy bank with a lock**. Every model call costs money. A [`Budget`]
//! adds up the cost and refuses to go over the user's limit, so a confused
//! agent can't burn through your API credit overnight.
//!
//! Money is counted in **micro-USD** (millionths of a dollar) as integers,
//! so there are no floating-point rounding surprises.

use serde::{Deserialize, Serialize};

use crate::{Error, Result};

/// Tokens used by one model call, as reported by the provider.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Usage {
    /// Prompt tokens billed at the normal rate.
    pub input_tokens: u64,
    /// Prompt tokens served from the provider's cache (usually much cheaper).
    pub cached_input_tokens: u64,
    /// Tokens the model generated.
    pub output_tokens: u64,
}

impl std::ops::AddAssign for Usage {
    fn add_assign(&mut self, o: Self) {
        self.input_tokens += o.input_tokens;
        self.cached_input_tokens += o.cached_input_tokens;
        self.output_tokens += o.output_tokens;
    }
}

/// Price list for one model, in micro-USD **per million tokens**.
/// ($3.00 per million tokens = `3_000_000`.)
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pricing {
    /// Normal input.
    pub input_per_mtok: u64,
    /// Cached input.
    pub cached_input_per_mtok: u64,
    /// Output.
    pub output_per_mtok: u64,
}

impl Pricing {
    /// Cost of `u` in micro-USD (rounded up, so we never under-count).
    pub fn cost(&self, u: Usage) -> u64 {
        let total = u.input_tokens as u128 * self.input_per_mtok as u128
            + u.cached_input_tokens as u128 * self.cached_input_per_mtok as u128
            + u.output_tokens as u128 * self.output_per_mtok as u128;
        total.div_ceil(1_000_000).min(u64::MAX as u128) as u64
    }
}

/// Running total for one session with a hard cap.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Budget {
    /// Most this session may spend, in micro-USD. `None` = no limit (not recommended).
    pub limit_micro_usd: Option<u64>,
    /// Spent so far.
    pub spent_micro_usd: u64,
    /// Tokens so far.
    pub usage: Usage,
}

impl Budget {
    /// A budget capped at `limit_micro_usd`.
    pub fn with_limit(limit_micro_usd: u64) -> Self {
        Self {
            limit_micro_usd: Some(limit_micro_usd),
            spent_micro_usd: 0,
            usage: Usage::default(),
        }
    }

    /// Record a call. Returns [`Error::BudgetExceeded`] once the cap is passed.
    /// The usage is still recorded, because the money is already spent.
    pub fn charge(&mut self, usage: Usage, pricing: &Pricing) -> Result<()> {
        self.usage += usage;
        self.spent_micro_usd = self.spent_micro_usd.saturating_add(pricing.cost(usage));
        match self.limit_micro_usd {
            Some(limit) if self.spent_micro_usd > limit => Err(Error::BudgetExceeded {
                spent_micro_usd: self.spent_micro_usd,
                limit_micro_usd: limit,
            }),
            _ => Ok(()),
        }
    }

    /// Is there room left for another call?
    pub fn has_room(&self) -> bool {
        self.limit_micro_usd
            .is_none_or(|l| self.spent_micro_usd < l)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const P: Pricing = Pricing {
        input_per_mtok: 3_000_000,
        cached_input_per_mtok: 300_000,
        output_per_mtok: 15_000_000,
    };

    #[test]
    fn cost_math() {
        // 1M input = $3, 1M cached = $0.30, 100k output = $1.50 → $4.80
        let u = Usage {
            input_tokens: 1_000_000,
            cached_input_tokens: 1_000_000,
            output_tokens: 100_000,
        };
        assert_eq!(P.cost(u), 4_800_000);
        // A single token rounds up to 3 micro-USD, not down to 0.
        assert_eq!(
            P.cost(Usage {
                input_tokens: 1,
                ..Default::default()
            }),
            3
        );
    }

    #[test]
    fn stops_after_the_cap() {
        let mut b = Budget::with_limit(5_000_000); // $5
        let call = Usage {
            input_tokens: 1_000_000,
            ..Default::default()
        }; // $3
        assert!(b.charge(call, &P).is_ok());
        assert!(b.has_room());
        assert!(matches!(
            b.charge(call, &P),
            Err(Error::BudgetExceeded { .. })
        ));
        assert!(!b.has_room());
        assert_eq!(b.usage.input_tokens, 2_000_000);
    }
}
