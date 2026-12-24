//! Normalization of AI model names.

use std::borrow::Cow;

const MODEL_EXTENSIONS: [&str; 6] = [".safetensors", ".ckpt", ".pth", ".gguf", ".bin", ".pt"];

/// Strips directories and a trailing model file extension.
///
/// The returned value borrows the input whenever the source is borrowed.
pub(super) fn normalize_model<'a>(raw: Cow<'a, str>) -> Option<Cow<'a, str>> {
    match raw {
        Cow::Borrowed(text) => {
            let normalized = normalized_slice(text);
            (!normalized.is_empty()).then_some(Cow::Borrowed(normalized))
        }
        Cow::Owned(text) => {
            let normalized = normalized_slice(&text);
            (!normalized.is_empty()).then(|| Cow::Owned(normalized.to_owned()))
        }
    }
}

fn normalized_slice(raw: &str) -> &str {
    let trimmed = raw.trim();
    let name = trimmed.rsplit(['/', '\\']).next().unwrap_or(trimmed).trim();
    for extension in MODEL_EXTENSIONS {
        if name.len() > extension.len()
            && name
                .as_bytes()
                .get(name.len() - extension.len()..)
                .is_some_and(|suffix| suffix.eq_ignore_ascii_case(extension.as_bytes()))
        {
            return name[..name.len() - extension.len()].trim_end();
        }
    }
    name
}
