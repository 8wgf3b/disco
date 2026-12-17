//! Discord's documented content limits, as named constants.
//!
//! Single source of truth (PHASE8A-HTTP.md §17 guard 1): validation code must
//! reference these, never inline magic numbers. Verified 2026-12-14 against
//! the Discord developer docs (Message resource, Embed Limits):
//! https://docs.discord.com/developers/resources/message.md#embed-object-embed-limits
//!
//! All limits are inclusive, and Discord trims leading/trailing whitespace
//! before measuring — validation should count trimmed strings.

/// Max characters in message `content`.
pub const CONTENT_CHARS: usize = 2000;

/// Max number of embeds per message.
pub const EMBEDS_PER_MESSAGE: usize = 10;

/// Max combined characters across ALL embeds in one message:
/// the sum of title + description + field names/values + footer text
/// (and author name, which our wire format does not expose) must not
/// exceed this.
pub const EMBED_TOTAL_CHARS: usize = 6000;

/// Max characters in an embed `title`.
pub const EMBED_TITLE_CHARS: usize = 256;

/// Max characters in an embed `description`.
pub const EMBED_DESCRIPTION_CHARS: usize = 4096;

/// Max fields per embed.
pub const EMBED_FIELDS_PER_EMBED: usize = 25;

/// Max characters in an embed field's `name`.
pub const EMBED_FIELD_NAME_CHARS: usize = 256;

/// Max characters in an embed field's `value`.
pub const EMBED_FIELD_VALUE_CHARS: usize = 1024;

/// Max characters in an embed footer's text.
pub const EMBED_FOOTER_CHARS: usize = 2048;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embed_limits_sum_below_total() {
        // Sanity: a single embed maxing title AND description must still fit
        // within the message-wide total. (Note: title + description + footer
        // does NOT fit — the 6000 total can bind before the per-field limits
        // do. That is Discord's real behavior, see the module doc.)
        let title_plus_description = EMBED_TITLE_CHARS + EMBED_DESCRIPTION_CHARS;
        assert!(title_plus_description < EMBED_TOTAL_CHARS);
    }
}
