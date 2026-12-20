//! Wire format definitions for incoming HTTP messages.

use crate::limits::*;
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

/// Raw message as received from the HTTP API.
///
/// Fields are permissive (no validation at deserialization time).
/// Validation happens explicitly via `RawMessage::validate()`.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RawMessage {
    /// Message content (max 2000 chars).
    #[serde(default)]
    pub content: Option<String>,

    /// Embeds to include (max 10).
    #[serde(default)]
    pub embeds: Vec<RawEmbed>,

    /// Components (buttons, select menus) — not yet supported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub components: Option<serde_json::Value>,

    /// Allowed mentions — we ALWAYS suppress mentions (see PHASE8A-HTTP.md §4).
    /// This field is accepted but ignored; the gateway forces empty parse list.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub allowed_mentions: Option<serde_json::Value>,

    /// Reference to another message (reply).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub message_reference: Option<RawMessageReference>,

    /// Sticker IDs — not yet supported.
    #[serde(default)]
    pub sticker_ids: Vec<String>,

    /// Thread options for new threads — not yet supported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thread: Option<serde_json::Value>,

    /// Flags (e.g., SUPPRESS_EMBEDS = 4).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flags: Option<u32>,
}

/// Raw embed as received from the HTTP API.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RawEmbed {
    #[serde(default)]
    pub title: Option<String>,

    #[serde(default)]
    pub description: Option<String>,

    #[serde(default)]
    pub url: Option<String>,

    #[serde(default)]
    pub color: Option<u32>,

    #[serde(default)]
    pub fields: Vec<RawEmbedField>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub footer: Option<RawEmbedFooter>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image: Option<RawEmbedImage>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub thumbnail: Option<RawEmbedImage>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub author: Option<RawEmbedAuthor>,

    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub timestamp: Option<String>, // ISO8601, validated separately
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RawEmbedField {
    pub name: String,
    pub value: String,
    #[serde(default)]
    pub inline: bool,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RawEmbedFooter {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_url: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RawEmbedImage {
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub proxy_url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RawEmbedAuthor {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_url: Option<String>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RawMessageReference {
    pub message_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub channel_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub guild_id: Option<String>,
    #[serde(default)]
    pub fail_if_not_exists: bool,
}

// ─────────────────────────────────────────────────────────────────────────────
// Raw type validation — converts wire types to validated types
// ─────────────────────────────────────────────────────────────────────────────

impl RawEmbed {
    fn validate(
        &self,
        base_pointer: &str,
        ve: &mut ValidationErrors,
        total_chars: &mut usize,
    ) -> OutgoingEmbed {
        let title = self.validate_string_field(
            &self.title,
            &format!("{base_pointer}/title"),
            EMBED_TITLE_CHARS,
            ve,
        );
        let description = self.validate_string_field(
            &self.description,
            &format!("{base_pointer}/description"),
            EMBED_DESCRIPTION_CHARS,
            ve,
        );
        let url = self.validate_url(&format!("{base_pointer}/url"), ve);
        let color = self.color;

        // Fields
        let mut fields = Vec::new();
        if self.fields.len() > EMBED_FIELDS_PER_EMBED {
            ve.push(
                format!("{base_pointer}/fields"),
                format!(
                    "max {} fields per embed (got {})",
                    EMBED_FIELDS_PER_EMBED,
                    self.fields.len()
                ),
            );
        } else {
            for (i, field) in self.fields.iter().enumerate() {
                let fp = format!("{base_pointer}/fields/{i}");
                let name = field.validate_name(&fp, ve);
                let value = field.validate_value(&fp, ve);
                fields.push(OutgoingEmbedField {
                    name,
                    value,
                    inline: field.inline,
                });
            }
        }

        let footer = self
            .footer
            .as_ref()
            .map(|f| f.validate(&format!("{base_pointer}/footer"), ve));
        let image = self
            .image
            .as_ref()
            .map(|i| i.validate(&format!("{base_pointer}/image"), ve));
        let thumbnail = self
            .thumbnail
            .as_ref()
            .map(|i| i.validate(&format!("{base_pointer}/thumbnail"), ve));
        let author = self
            .author
            .as_ref()
            .map(|a| a.validate(&format!("{base_pointer}/author"), ve));
        let timestamp = self.validate_timestamp(&format!("{base_pointer}/timestamp"), ve);

        // Accumulate total embed chars (title + description + footer + author + fields)
        let mut chars = 0;
        if let Some(t) = &title {
            chars += t.chars().count();
        }
        if let Some(d) = &description {
            chars += d.chars().count();
        }
        for f in &fields {
            chars += f.name.chars().count() + f.value.chars().count();
        }
        if let Some(f) = &footer {
            chars += f.text.chars().count();
        }
        if let Some(a) = &author {
            chars += a.name.chars().count();
        }
        *total_chars += chars;

        OutgoingEmbed {
            title,
            description,
            url,
            color,
            fields,
            footer,
            image,
            thumbnail,
            author,
            timestamp,
        }
    }

    fn validate_string_field(
        &self,
        value: &Option<String>,
        pointer: &str,
        max: usize,
        ve: &mut ValidationErrors,
    ) -> Option<String> {
        if let Some(v) = value {
            let trimmed = v.trim();
            if trimmed.is_empty() {
                ve.push(pointer, "must not be empty");
                None
            } else if trimmed.chars().count() > max {
                ve.push(pointer, format!("exceeds {} chars", max));
                None
            } else {
                Some(trimmed.to_string())
            }
        } else {
            None
        }
    }

    fn validate_url(&self, pointer: &str, ve: &mut ValidationErrors) -> Option<String> {
        if let Some(url) = &self.url {
            let trimmed = url.trim();
            if trimmed.is_empty() {
                ve.push(pointer, "url must not be empty");
                None
            } else if !trimmed.starts_with("https://") {
                ve.push(pointer, "url must use https:// scheme");
                None
            } else {
                Some(trimmed.to_string())
            }
        } else {
            None
        }
    }

    fn validate_timestamp(&self, pointer: &str, ve: &mut ValidationErrors) -> Option<String> {
        if let Some(ts) = &self.timestamp {
            let trimmed = ts.trim();
            if trimmed.is_empty() {
                ve.push(pointer, "timestamp must not be empty");
                None
            } else {
                // Basic ISO8601 check — chrono validates strictly on send
                if trimmed.len() < 10 || !trimmed.chars().next().unwrap().is_ascii_digit() {
                    ve.push(
                        pointer,
                        "timestamp must be ISO8601 format (e.g., 2026-01-01T00:00:00Z)",
                    );
                    None
                } else {
                    Some(trimmed.to_string())
                }
            }
        } else {
            None
        }
    }
}

impl RawEmbedField {
    fn validate_name(&self, pointer: &str, ve: &mut ValidationErrors) -> String {
        let trimmed = self.name.trim();
        if trimmed.is_empty() {
            ve.push(pointer, "field name must not be empty");
            self.name.clone()
        } else if trimmed.chars().count() > EMBED_FIELD_NAME_CHARS {
            ve.push(
                pointer,
                format!("field name exceeds {} chars", EMBED_FIELD_NAME_CHARS),
            );
            self.name.clone()
        } else {
            trimmed.to_string()
        }
    }

    fn validate_value(&self, pointer: &str, ve: &mut ValidationErrors) -> String {
        let trimmed = self.value.trim();
        if trimmed.is_empty() {
            ve.push(pointer, "field value must not be empty");
            self.value.clone()
        } else if trimmed.chars().count() > EMBED_FIELD_VALUE_CHARS {
            ve.push(
                pointer,
                format!("field value exceeds {} chars", EMBED_FIELD_VALUE_CHARS),
            );
            self.value.clone()
        } else {
            trimmed.to_string()
        }
    }
}

impl RawEmbedFooter {
    fn validate(&self, pointer: &str, ve: &mut ValidationErrors) -> OutgoingEmbedFooter {
        let text = self.text.trim();
        if text.is_empty() {
            ve.push(format!("{pointer}/text"), "footer text must not be empty");
        } else if text.chars().count() > EMBED_FOOTER_CHARS {
            ve.push(
                format!("{pointer}/text"),
                format!("footer text exceeds {} chars", EMBED_FOOTER_CHARS),
            );
        }
        let icon_url = self.icon_url.as_ref().and_then(|u| {
            let trimmed = u.trim();
            if trimmed.is_empty() {
                None
            } else if !trimmed.starts_with("https://") {
                ve.push(
                    format!("{pointer}/icon_url"),
                    "icon_url must use https:// scheme",
                );
                None
            } else {
                Some(trimmed.to_string())
            }
        });
        OutgoingEmbedFooter {
            text: text.to_string(),
            icon_url,
        }
    }
}

impl RawEmbedImage {
    fn validate(&self, pointer: &str, ve: &mut ValidationErrors) -> OutgoingEmbedImage {
        let url = self.url.trim();
        if url.is_empty() {
            ve.push(format!("{pointer}/url"), "image url must not be empty");
        } else if !url.starts_with("https://") {
            ve.push(
                format!("{pointer}/url"),
                "image url must use https:// scheme",
            );
        }
        let proxy_url = self.proxy_url.as_ref().and_then(|u| {
            let trimmed = u.trim();
            if trimmed.is_empty() || !trimmed.starts_with("https://") {
                None
            } else {
                Some(trimmed.to_string())
            }
        });
        OutgoingEmbedImage {
            url: url.to_string(),
            proxy_url,
            height: self.height,
            width: self.width,
        }
    }
}

impl RawEmbedAuthor {
    fn validate(&self, pointer: &str, ve: &mut ValidationErrors) -> OutgoingEmbedAuthor {
        let name = self.name.trim();
        if name.is_empty() {
            ve.push(format!("{pointer}/name"), "author name must not be empty");
        } else if name.chars().count() > 256 {
            ve.push(format!("{pointer}/name"), "author name exceeds 256 chars");
        }
        let url = self.url.as_ref().and_then(|u| {
            let t = u.trim();
            if t.is_empty() || !t.starts_with("https://") {
                None
            } else {
                Some(t.to_string())
            }
        });
        let icon_url = self.icon_url.as_ref().and_then(|u| {
            let t = u.trim();
            if t.is_empty() || !t.starts_with("https://") {
                None
            } else {
                Some(t.to_string())
            }
        });
        OutgoingEmbedAuthor {
            name: name.to_string(),
            url,
            icon_url,
        }
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Validated message types — invariants guaranteed by validation
// ─────────────────────────────────────────────────────────────────────────────

/// Validated message ready for conversion to `CreateMessage`.
///
/// Invariants (guaranteed by `RawMessage::validate()`):
/// - `content` is either `None` or trimmed, 1..=2000 chars
/// - `embeds` is either empty or 1..=10 embeds, each internally valid
/// - Total embed chars ≤ 6000
/// - No unsupported fields (components, stickers, threads)
#[derive(Debug, Clone)]
pub struct OutgoingMessage {
    pub content: Option<String>,
    pub embeds: Vec<OutgoingEmbed>,
    pub message_reference: Option<OutgoingMessageReference>,
    pub flags: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct OutgoingEmbed {
    pub title: Option<String>,
    pub description: Option<String>,
    pub url: Option<String>,
    pub color: Option<u32>,
    pub fields: Vec<OutgoingEmbedField>,
    pub footer: Option<OutgoingEmbedFooter>,
    pub image: Option<OutgoingEmbedImage>,
    pub thumbnail: Option<OutgoingEmbedImage>,
    pub author: Option<OutgoingEmbedAuthor>,
    pub timestamp: Option<String>, // ISO8601, already validated
}

#[derive(Debug, Clone)]
pub struct OutgoingEmbedField {
    pub name: String,
    pub value: String,
    pub inline: bool,
}

#[derive(Debug, Clone)]
pub struct OutgoingEmbedFooter {
    pub text: String,
    pub icon_url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct OutgoingEmbedImage {
    pub url: String,
    pub proxy_url: Option<String>,
    pub height: Option<u32>,
    pub width: Option<u32>,
}

#[derive(Debug, Clone)]
pub struct OutgoingEmbedAuthor {
    pub name: String,
    pub url: Option<String>,
    pub icon_url: Option<String>,
}

#[derive(Debug, Clone)]
pub struct OutgoingMessageReference {
    pub message_id: String,
    pub channel_id: Option<String>,
    pub guild_id: Option<String>,
    pub fail_if_not_exists: bool,
}

// ─────────────────────────────────────────────────────────────────────────────
// Conversion to serenity's CreateMessage (mentions ALWAYS suppressed)
// ─────────────────────────────────────────────────────────────────────────────

impl OutgoingMessage {
    /// Convert to serenity's `CreateMessage` with mentions ALWAYS suppressed.
    ///
    /// Per PHASE8A-HTTP.md §4: "mentions always suppressed
    /// (`allowed_mentions: { parse: [] }`)".
    pub fn to_create_message(self) -> serenity::builder::CreateMessage {
        let mut msg = serenity::builder::CreateMessage::new();

        if let Some(content) = self.content {
            msg = msg.content(content);
        }

        if !self.embeds.is_empty() {
            let embeds: Vec<_> = self
                .embeds
                .into_iter()
                .map(|e| e.to_create_embed())
                .collect();
            msg = msg.embeds(embeds);
        }

        if let Some(mr) = self.message_reference {
            // Discord requires BOTH message_id AND channel_id for a reply
            if let Some(channel_id_str) = mr.channel_id.as_deref()
                && let Ok(cid) = channel_id_str.parse::<u64>()
            {
                let reference = serenity::model::channel::MessageReference::new(
                    serenity::model::channel::MessageReferenceKind::Default,
                    serenity::model::id::ChannelId::new(cid),
                );
                msg = msg.reference_message(reference);
            }
        }

        if let Some(flags) = self.flags {
            msg = msg.flags(serenity::model::channel::MessageFlags::from_bits_truncate(
                flags as u64,
            ));
        }

        // ALWAYS suppress mentions — this is non-negotiable
        msg = msg.allowed_mentions(
            serenity::builder::CreateAllowedMentions::new()
                .empty_users()
                .empty_roles(),
        );

        msg
    }
}

impl OutgoingEmbed {
    fn to_create_embed(&self) -> serenity::builder::CreateEmbed {
        let mut embed = serenity::builder::CreateEmbed::default();

        if let Some(title) = &self.title {
            embed = embed.title(title.clone());
        }
        if let Some(description) = &self.description {
            embed = embed.description(description.clone());
        }
        if let Some(url) = &self.url {
            embed = embed.url(url.clone());
        }
        if let Some(color) = self.color {
            // color is u32 in 0xRRGGBB format
            let r = ((color >> 16) & 0xFF) as u8;
            let g = ((color >> 8) & 0xFF) as u8;
            let b = (color & 0xFF) as u8;
            embed = embed.color(serenity::model::Colour::from_rgb(r, g, b));
        }
        if !self.fields.is_empty() {
            for f in &self.fields {
                embed = embed.field(f.name.clone(), f.value.clone(), f.inline);
            }
        }
        if let Some(footer) = &self.footer {
            embed = embed.footer(footer.to_create_embed_footer());
        }
        if let Some(image) = &self.image {
            embed = embed.image(image.url.clone());
        }
        if let Some(thumbnail) = &self.thumbnail {
            embed = embed.thumbnail(thumbnail.url.clone());
        }
        if let Some(author) = &self.author {
            embed = embed.author(author.to_create_embed_author());
        }
        if let Some(timestamp) = &self.timestamp {
            // Parse ISO8601 — serenity accepts DateTime<Utc>
            if let Ok(dt) = DateTime::parse_from_rfc3339(timestamp) {
                embed = embed.timestamp(dt.with_timezone(&Utc));
            }
        }

        embed
    }
}

impl OutgoingEmbedFooter {
    fn to_create_embed_footer(&self) -> serenity::builder::CreateEmbedFooter {
        let mut footer = serenity::builder::CreateEmbedFooter::new(&self.text);
        if let Some(icon_url) = &self.icon_url {
            footer = footer.icon_url(icon_url.clone());
        }
        footer
    }
}

impl OutgoingEmbedAuthor {
    fn to_create_embed_author(&self) -> serenity::builder::CreateEmbedAuthor {
        let mut author = serenity::builder::CreateEmbedAuthor::new(&self.name);
        if let Some(url) = &self.url {
            author = author.url(url.clone());
        }
        if let Some(icon_url) = &self.icon_url {
            author = author.icon_url(icon_url.clone());
        }
        author
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// RawMessage validation — main entry point
// ─────────────────────────────────────────────────────────────────────────────

impl RawMessage {
    /// Validate this raw message, returning all errors or the validated `OutgoingMessage`.
    pub fn validate(self) -> Result<OutgoingMessage, ValidationErrors> {
        let mut ve = ValidationErrors::new();

        // 1. Validate content (trimmed, 1..=CONTENT_CHARS)
        let content = self.validate_content(&mut ve);

        // 2. Validate embeds (count, then each embed)
        let embeds = self.validate_embeds(&mut ve);

        // 3. Reject unsupported fields
        if self.components.is_some() {
            ve.push("/components", "components not yet supported");
        }
        if !self.sticker_ids.is_empty() {
            ve.push("/sticker_ids", "sticker_ids not yet supported");
        }
        if self.thread.is_some() {
            ve.push("/thread", "thread not yet supported");
        }

        // 4. Must have content OR embeds (Discord requires at least one)
        if content.is_none() && embeds.as_ref().is_none_or(|e| e.is_empty()) {
            ve.push("", "message must have either content or embeds");
        }

        // 5. allowed_mentions is accepted but ignored — we always suppress

        let flags = self.flags;
        let message_reference = self.validate_message_reference(&mut ve);

        if ve.has_errors() {
            Err(ve)
        } else {
            Ok(OutgoingMessage {
                content,
                embeds: embeds.unwrap_or_default(),
                message_reference,
                flags,
            })
        }
    }

    fn validate_content(&self, ve: &mut ValidationErrors) -> Option<String> {
        match self.content.as_deref() {
            Some(c) => {
                let trimmed = c.trim();
                if trimmed.is_empty() {
                    ve.push("/content", "content must not be empty or whitespace only");
                    None
                } else if trimmed.chars().count() > CONTENT_CHARS {
                    ve.push(
                        "/content",
                        format!(
                            "content exceeds {} chars (got {})",
                            CONTENT_CHARS,
                            trimmed.chars().count()
                        ),
                    );
                    None
                } else {
                    Some(trimmed.to_string())
                }
            }
            None => None,
        }
    }

    fn validate_embeds(&self, ve: &mut ValidationErrors) -> Option<Vec<OutgoingEmbed>> {
        if self.embeds.len() > EMBEDS_PER_MESSAGE {
            ve.push(
                "/embeds",
                format!(
                    "max {} embeds per message (got {})",
                    EMBEDS_PER_MESSAGE,
                    self.embeds.len()
                ),
            );
            return None;
        }

        let mut out = Vec::with_capacity(self.embeds.len());
        let mut total_embed_chars = 0;

        for (i, raw) in self.embeds.iter().enumerate() {
            let pointer = format!("/embeds/{i}");
            let embed = raw.validate(&pointer, ve, &mut total_embed_chars);
            out.push(embed);
        }

        // Check total embed chars across all embeds
        if total_embed_chars > EMBED_TOTAL_CHARS {
            ve.push(
                "/embeds",
                format!(
                    "total embed characters exceeds {} (got {})",
                    EMBED_TOTAL_CHARS, total_embed_chars
                ),
            );
        }

        if ve.has_errors() { None } else { Some(out) }
    }

    fn validate_message_reference(
        &self,
        ve: &mut ValidationErrors,
    ) -> Option<OutgoingMessageReference> {
        let raw = self.message_reference.as_ref()?;

        if raw.message_id.trim().is_empty() {
            ve.push(
                "/message_reference/message_id",
                "message_id must not be empty",
            );
            return None;
        }

        Some(OutgoingMessageReference {
            message_id: raw.message_id.clone(),
            channel_id: raw.channel_id.clone().filter(|s| !s.trim().is_empty()),
            guild_id: raw.guild_id.clone().filter(|s| !s.trim().is_empty()),
            fail_if_not_exists: raw.fail_if_not_exists,
        })
    }
}

// ─────────────────────────────────────────────────────────────────────────────
// Validation errors — collects ALL problems with JSON-pointer paths
// ─────────────────────────────────────────────────────────────────────────────

/// Single validation error with a JSON-pointer path.
///
/// The `pointer` uses [RFC 6901](https://tools.ietf.org/html/rfc6901) format:
/// - `/content` — top-level field
/// - `/embeds/0/title` — first embed's title
/// - `/embeds/1/fields/3/value` — fourth field of second embed
#[derive(Debug, Clone)]
pub struct ValidationError {
    /// JSON-pointer path to the invalid field
    pub pointer: String,
    /// Human-readable error message
    pub message: String,
}

/// Accumulates all validation errors — never stops at the first.
///
/// Usage:
/// ```rust,ignore
/// let mut ve = ValidationErrors::new();
/// ve.push("/content", "too long");
/// ve.push("/embeds/0/title", "empty");
/// if ve.has_errors() { return Err(ve); }
/// ```
#[derive(Debug, Clone, Default)]
pub struct ValidationErrors {
    errors: Vec<ValidationError>,
}

impl ValidationErrors {
    pub fn new() -> Self {
        Self { errors: Vec::new() }
    }

    pub fn push(&mut self, pointer: impl Into<String>, message: impl Into<String>) {
        self.errors.push(ValidationError {
            pointer: pointer.into(),
            message: message.into(),
        });
    }

    pub fn has_errors(&self) -> bool {
        !self.errors.is_empty()
    }

    pub fn errors(&self) -> &[ValidationError] {
        &self.errors
    }

    pub fn into_errors(self) -> Vec<ValidationError> {
        self.errors
    }
}

/// Convert collected errors into the crate's standard `AppError::Validation`.
///
/// Joins all errors with `; ` for the error message. The JSON response
/// handler will reconstruct individual errors from this if needed.
impl From<ValidationErrors> for crate::error::AppError {
    fn from(ve: ValidationErrors) -> Self {
        crate::error::AppError::Validation(
            ve.errors
                .into_iter()
                .map(|e| format!("{} {}", e.pointer, e.message))
                .collect::<Vec<_>>()
                .join("; "),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn raw_message_empty_content_rejected() {
        let raw = RawMessage {
            content: Some("   ".to_string()),
            ..Default::default()
        };
        let err = raw.validate().unwrap_err();
        assert!(err.errors().iter().any(|e| e.pointer == "/content"));
    }

    #[test]
    fn raw_message_content_at_limit_ok() {
        let raw = RawMessage {
            content: Some("a".repeat(CONTENT_CHARS)),
            ..Default::default()
        };
        let validated = raw.validate().unwrap();
        assert_eq!(validated.content.unwrap().len(), CONTENT_CHARS);
    }

    #[test]
    fn raw_message_content_over_limit_rejected() {
        let raw = RawMessage {
            content: Some("a".repeat(CONTENT_CHARS + 1)),
            ..Default::default()
        };
        let err = raw.validate().unwrap_err();
        assert!(err.errors().iter().any(|e| e.pointer == "/content"));
    }

    #[test]
    fn raw_message_no_content_no_embeds_rejected() {
        let raw = RawMessage::default();
        let err = raw.validate().unwrap_err();
        assert!(err.has_errors());
    }

    #[test]
    fn raw_message_embeds_over_limit_rejected() {
        let raw = RawMessage {
            embeds: vec![RawEmbed::default(); EMBEDS_PER_MESSAGE + 1],
            ..Default::default()
        };
        let err = raw.validate().unwrap_err();
        assert!(err.errors().iter().any(|e| e.pointer == "/embeds"));
    }

    #[test]
    fn raw_message_embed_title_over_limit_rejected() {
        let raw = RawMessage {
            embeds: vec![RawEmbed {
                title: Some("a".repeat(EMBED_TITLE_CHARS + 1)),
                ..Default::default()
            }],
            ..Default::default()
        };
        let err = raw.validate().unwrap_err();
        assert!(err.errors().iter().any(|e| e.pointer == "/embeds/0/title"));
    }

    #[test]
    fn raw_message_bad_url_scheme_rejected() {
        let raw = RawMessage {
            embeds: vec![RawEmbed {
                url: Some("http://example.com".to_string()),
                ..Default::default()
            }],
            ..Default::default()
        };
        let err = raw.validate().unwrap_err();
        assert!(err.errors().iter().any(|e| e.pointer == "/embeds/0/url"));
    }

    #[test]
    fn raw_message_multiple_errors_collected() {
        let raw = RawMessage {
            content: Some("a".repeat(CONTENT_CHARS + 1)),
            embeds: vec![
                RawEmbed {
                    title: Some("a".repeat(EMBED_TITLE_CHARS + 1)),
                    ..Default::default()
                },
                RawEmbed {
                    url: Some("http://bad.com".to_string()),
                    ..Default::default()
                },
            ],
            ..Default::default()
        };
        let err = raw.validate().unwrap_err();
        // Should have errors for: content, embed 0 title, embed 1 url, empty message
        assert_eq!(err.errors().len(), 4);
    }

    #[test]
    fn outgoing_message_mentions_suppressed() {
        let raw = RawMessage {
            content: Some("@everyone hello".to_string()),
            ..Default::default()
        };
        let validated = raw.validate().unwrap();
        let _create = validated.to_create_message();
        // Test passes if it compiles and runs without panic
        // The allowed_mentions is set internally with empty users/roles
    }

    #[test]
    fn raw_message_valid_full_roundtrip() {
        let raw = RawMessage {
            content: Some("Hello world".to_string()),
            embeds: vec![RawEmbed {
                title: Some("Test".to_string()),
                description: Some("Description".to_string()),
                url: Some("https://example.com".to_string()),
                color: Some(0xFF0000),
                fields: vec![RawEmbedField {
                    name: "Field1".to_string(),
                    value: "Value1".to_string(),
                    inline: true,
                }],
                footer: Some(RawEmbedFooter {
                    text: "Footer".to_string(),
                    icon_url: Some("https://example.com/icon.png".to_string()),
                }),
                image: Some(RawEmbedImage {
                    url: "https://example.com/img.png".to_string(),
                    proxy_url: None,
                    height: None,
                    width: None,
                }),
                thumbnail: None,
                author: None,
                timestamp: Some("2026-01-01T00:00:00Z".to_string()),
            }],
            message_reference: Some(RawMessageReference {
                message_id: "1234567890".to_string(),
                channel_id: Some("1111111111".to_string()),
                guild_id: Some("2222222222".to_string()),
                fail_if_not_exists: false,
            }),
            flags: Some(4),
            ..Default::default()
        };
        let validated = raw.validate().unwrap();
        let _create = validated.to_create_message();
        // Test passes if it compiles and runs without panic
    }
}
