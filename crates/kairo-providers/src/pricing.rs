//! Known model prices (micro-USD per million tokens) so the session budget
//! works out of the box. Users can override per profile. Unknown models get
//! zero, and the UI warns that the budget can't be enforced.

use kairo_core::budget::Pricing;

const fn p(input: u64, cached: u64, output: u64) -> Pricing {
    Pricing {
        input_per_mtok: input,
        cached_input_per_mtok: cached,
        output_per_mtok: output,
    }
}

/// Look up built-in prices by model id (exact id or prefix).
pub fn lookup(model: &str) -> Option<Pricing> {
    // Anthropic first-party prices (Claude API, cached 2026-11).
    const TABLE: &[(&str, Pricing)] = &[
        ("claude-fable-5-2", p(8_000_000, 200_000, 40_000_000)),
        ("claude-opus-5-5", p(4_000_000, 200_000, 20_000_000)),
        ("claude-opus-5", p(5_000_000, 500_000, 25_000_000)),
        ("claude-sonnet-5-5", p(2_000_000, 100_000, 10_000_000)),
        ("claude-sonnet-5", p(2_000_000, 200_000, 10_000_000)),
        ("claude-haiku-5-5", p(100_000, 10_000, 500_000)),
    ];
    TABLE.iter().find(|(id, _)| model == *id).map(|(_, pr)| *pr)
}

#[cfg(test)]
mod tests {
    #[test]
    fn exact_ids_only() {
        assert!(super::lookup("claude-opus-5-5").is_some());
        // "claude-opus-5" must not swallow "claude-opus-5-5" and vice versa.
        assert_eq!(
            super::lookup("claude-opus-5").unwrap().input_per_mtok,
            5_000_000
        );
        assert!(super::lookup("gpt-x").is_none());
    }
}
