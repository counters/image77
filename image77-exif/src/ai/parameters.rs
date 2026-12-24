//! Stable Diffusion parameters text (`parameters` PNG chunk).

use std::borrow::Cow;

use super::model::normalize_model;
use crate::metadata::ExifAiGenData;

const NEGATIVE_MARKER: &str = "Negative prompt:";

pub(super) fn parse<'a>(source: &Cow<'a, str>) -> Option<ExifAiGenData<'a>> {
    match source {
        Cow::Borrowed(text) => parse_text(text),
        Cow::Owned(text) => parse_text(text).map(ExifAiGenData::into_owned),
    }
}

fn parse_text(text: &str) -> Option<ExifAiGenData<'_>> {
    let text = text.trim_end();
    let settings_start = parameter_line_start(text);
    let params = settings_start.map(|start| &text[start..]);
    let body = match settings_start {
        Some(start) => {
            let mut end = start;
            let bytes = text.as_bytes();
            if end > 0 && bytes[end - 1] == b'\n' {
                end -= 1;
                if end > 0 && bytes[end - 1] == b'\r' {
                    end -= 1;
                }
            }
            &text[..end]
        }
        None => text,
    };

    let (prompt, negative_prompt) = match last_negative_marker(body) {
        Some(index) => {
            let mut positive_end = index;
            if positive_end > 0 {
                positive_end -= 1;
                if positive_end > 0 && body.as_bytes()[positive_end - 1] == b'\r' {
                    positive_end -= 1;
                }
            }
            let positive = &body[..positive_end];
            let mut negative = &body[index + NEGATIVE_MARKER.len()..];
            negative = negative.strip_prefix(' ').unwrap_or(negative);
            negative = negative.strip_suffix('\r').unwrap_or(negative);
            (positive, Some(negative))
        }
        None => (body.strip_suffix('\r').unwrap_or(body), None::<&str>),
    };

    let model = params
        .and_then(model_field)
        .and_then(|value| normalize_model(value));
    Some(ExifAiGenData {
        prompt: Some(Cow::Borrowed(prompt)),
        negative_prompt: negative_prompt.map(Cow::Borrowed),
        model,
    })
}

fn parameter_line_start(text: &str) -> Option<usize> {
    let start = text.rfind('\n').map_or(0, |index| index + 1);
    let line = text[start..].trim_start_matches([' ', '\t']);
    line.starts_with("Steps:").then_some(start)
}

fn last_negative_marker(body: &str) -> Option<usize> {
    body.rmatch_indices(NEGATIVE_MARKER)
        .find(|(index, _)| *index == 0 || body.as_bytes()[index - 1] == b'\n')
        .map(|(index, _)| index)
}

fn model_field(params: &str) -> Option<Cow<'_, str>> {
    let bytes = params.as_bytes();
    let mut start = 0;
    let mut quoted = false;
    let mut escaped = false;
    let mut model = None;
    for (index, &byte) in bytes.iter().enumerate() {
        if escaped {
            escaped = false;
            continue;
        }
        if quoted && byte == b'\\' {
            escaped = true;
            continue;
        }
        if byte == b'"' {
            quoted = !quoted;
            continue;
        }
        if byte == b',' && !quoted {
            if model.is_none() {
                model = field_from_segment(&params[start..index]);
            }
            start = index + 1;
        }
    }
    if model.is_none() {
        model = field_from_segment(&params[start..]);
    }
    model.filter(|value| !value.is_empty())
}

fn field_from_segment(segment: &str) -> Option<Cow<'_, str>> {
    let (key, value) = segment.split_once(':')?;
    if !key.trim().eq_ignore_ascii_case("Model") {
        return None;
    }
    unquote(value.trim())
}

fn unquote(value: &str) -> Option<Cow<'_, str>> {
    let Some(inner) = value
        .strip_prefix('"')
        .and_then(|text| text.strip_suffix('"'))
    else {
        return Some(Cow::Borrowed(value));
    };
    if !inner.contains('\\') {
        return Some(Cow::Borrowed(inner));
    }
    let mut output = String::with_capacity(inner.len());
    let mut chars = inner.chars();
    while let Some(character) = chars.next() {
        if character != '\\' {
            output.push(character);
            continue;
        }
        match chars.next()? {
            '"' => output.push('"'),
            '\\' => output.push('\\'),
            'n' => output.push('\n'),
            'r' => output.push('\r'),
            't' => output.push('\t'),
            other => output.push(other),
        }
    }
    Some(Cow::Owned(output))
}
