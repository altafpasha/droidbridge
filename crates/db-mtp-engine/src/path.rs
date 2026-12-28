use std::collections::HashSet;

use crate::error::{EngineError, ErrorClass};

/// Canonical application-level virtual path on an MTP device: `<storage_key>/<seg1>/<seg2>...`.
///
/// Never embeds volatile MTP object handles so identifiers remain valid across media rescans and
/// reconnects.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct VirtualPath {
    pub storage_key: String,
    pub segments: Vec<String>,
}

impl VirtualPath {
    pub fn parse(input: &str) -> Result<Self, EngineError> {
        let trimmed = input.trim();
        if trimmed.is_empty() {
            return Err(EngineError::new(
                ErrorClass::InvalidPath,
                "Path cannot be empty.",
            ));
        }
        if trimmed.contains('\0') || trimmed.contains('\\') {
            return Err(EngineError::new(
                ErrorClass::InvalidPath,
                "Path contains illegal characters ('\\\\' or NUL).",
            ));
        }
        let without_leading = trimmed.trim_start_matches('/');
        if without_leading.is_empty() {
            return Err(EngineError::new(
                ErrorClass::InvalidPath,
                "Path must include a storage identifier.",
            ));
        }
        let mut parts = without_leading.split('/');
        let raw_storage = parts
            .next()
            .ok_or_else(|| EngineError::new(ErrorClass::InvalidPath, "Missing storage key."))?;
        let storage_key = normalize_storage_key(raw_storage)?;
        let mut segments = Vec::new();
        for seg in parts {
            if seg.is_empty() {
                // Allow a trailing slash on directory paths, reject empty interior segments (a//b).
                continue;
            }
            validate_segment(seg)?;
            segments.push(seg.to_string());
        }
        // Reject interior empty segments such as "00010001//DCIM".
        let normalized_input = without_leading.trim_end_matches('/');
        if normalized_input.contains("//") {
            return Err(EngineError::new(
                ErrorClass::InvalidPath,
                "Path contains empty segment.",
            ));
        }
        Ok(Self {
            storage_key,
            segments,
        })
    }

    pub fn root(storage_key: &str) -> Result<Self, EngineError> {
        Ok(Self {
            storage_key: normalize_storage_key(storage_key)?,
            segments: Vec::new(),
        })
    }

    pub fn storage_id(&self) -> Result<u32, EngineError> {
        u32::from_str_radix(&self.storage_key, 16)
            .map_err(|_| EngineError::new(ErrorClass::InvalidPath, "Invalid storage key."))
    }

    pub fn join(&self, segment: &str) -> Result<Self, EngineError> {
        validate_segment(segment)?;
        let mut next = self.clone();
        next.segments.push(segment.to_string());
        Ok(next)
    }

    pub fn parent(&self) -> Option<Self> {
        if self.segments.is_empty() {
            return None;
        }
        let mut parent = self.clone();
        parent.segments.pop();
        Some(parent)
    }

    pub fn file_name(&self) -> Option<&str> {
        self.segments.last().map(String::as_str)
    }

    pub fn canonical(&self) -> String {
        if self.segments.is_empty() {
            self.storage_key.clone()
        } else {
            format!("{}/{}", self.storage_key, self.segments.join("/"))
        }
    }
}

pub fn normalize_storage_key(raw: &str) -> Result<String, EngineError> {
    if raw.is_empty() || raw.len() > 8 || !raw.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(EngineError::new(
            ErrorClass::InvalidPath,
            format!("Invalid storage key '{raw}': expected 1-8 hex digits."),
        ));
    }
    let id = u32::from_str_radix(raw, 16).map_err(|_| {
        EngineError::new(
            ErrorClass::InvalidPath,
            format!("Invalid storage key '{raw}'."),
        )
    })?;
    Ok(format!("{id:08x}"))
}

pub fn validate_segment(segment: &str) -> Result<(), EngineError> {
    if segment.is_empty() || segment == "." || segment == ".." {
        return Err(EngineError::new(
            ErrorClass::InvalidPath,
            format!("Invalid path segment '{segment}'."),
        ));
    }
    if segment.contains('/') || segment.contains('\\') || segment.chars().any(|c| c.is_control()) {
        return Err(EngineError::new(
            ErrorClass::InvalidPath,
            "Path segment contains forbidden characters.",
        ));
    }
    let units = segment.encode_utf16().count();
    if units > mtp_rs::MAX_NAME_UNITS {
        return Err(EngineError::new(
            ErrorClass::NameTooLong,
            format!(
                "Name is {units} UTF-16 code units long; MTP names hold at most {} units.",
                mtp_rs::MAX_NAME_UNITS
            ),
        ));
    }
    Ok(())
}

/// Generate a case-insensitive non-conflicting name for `desired` given `existing` sibling names.
pub fn resolve_conflict_name(existing: &[String], desired: &str) -> String {
    let taken: HashSet<String> = existing.iter().map(|s| s.to_lowercase()).collect();
    if !taken.contains(&desired.to_lowercase()) {
        return desired.to_string();
    }
    let (stem, ext) = split_stem_ext(desired);
    for n in 1..10_000u32 {
        let candidate = match ext {
            Some(e) => format!("{stem} ({n}).{e}"),
            None => format!("{stem} ({n})"),
        };
        if !taken.contains(&candidate.to_lowercase()) {
            return candidate;
        }
    }
    format!("{desired}.copy")
}

fn split_stem_ext(name: &str) -> (&str, Option<&str>) {
    match name.rsplit_once('.') {
        Some((stem, ext)) if !stem.is_empty() && !ext.is_empty() => (stem, Some(ext)),
        _ => (name, None),
    }
}
