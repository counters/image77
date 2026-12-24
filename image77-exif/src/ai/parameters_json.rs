//! Structured `parameters-json` generation records.

use std::borrow::Cow;

use super::json::JsonParser;
use super::model::normalize_model;
use crate::metadata::ExifAiGenData;

pub(super) fn parse<'a>(source: &Cow<'a, str>) -> Option<ExifAiGenData<'a>> {
    match source {
        Cow::Borrowed(text) => parse_fields(text),
        Cow::Owned(text) => parse_fields(text).map(ExifAiGenData::into_owned),
    }
}

fn parse_fields(text: &str) -> Option<ExifAiGenData<'_>> {
    let mut parser = JsonParser::new(text);
    parser.skip_ws();
    if !parser.take(b'{') {
        return None;
    }
    parser.skip_ws();
    if parser.take(b'}') {
        return None;
    }

    let mut prompt = None;
    let mut negative_prompt = None;
    let mut model_name = None;
    let mut model = None;

    loop {
        let key = parser.parse_string()?;
        parser.skip_ws();
        if !parser.take(b':') {
            return None;
        }
        match Field::from_key(key.as_ref()) {
            Some(Field::Positive) => set_string(&mut parser, &mut prompt)?,
            Some(Field::Negative) => set_string(&mut parser, &mut negative_prompt)?,
            Some(Field::ModelName) => set_string(&mut parser, &mut model_name)?,
            Some(Field::Model) => set_string(&mut parser, &mut model)?,
            None => parser.skip_value()?,
        }
        parser.skip_ws();
        if parser.take(b',') {
            continue;
        }
        if parser.take(b'}') {
            break;
        }
        return None;
    }

    let model = model_name
        .and_then(normalize_model)
        .or_else(|| model.and_then(normalize_model));
    Some(ExifAiGenData {
        prompt,
        negative_prompt,
        model,
    })
}

fn set_string<'a>(parser: &mut JsonParser<'a>, slot: &mut Option<Cow<'a, str>>) -> Option<()> {
    parser.skip_ws();
    if parser.peek() == Some(b'"') {
        let value = parser.parse_string()?;
        if slot.is_none() {
            *slot = Some(value);
        }
    } else {
        parser.skip_value()?;
    }
    Some(())
}

enum Field {
    Positive,
    Negative,
    ModelName,
    Model,
}

impl Field {
    fn from_key(key: &str) -> Option<Self> {
        let matches = |names: &[&str]| names.iter().any(|name| key.eq_ignore_ascii_case(name));
        if matches(&[
            "PositivePrompt",
            "positive_prompt",
            "positivePrompt",
            "Prompt",
        ]) {
            Some(Self::Positive)
        } else if matches(&[
            "NegativePrompt",
            "negative_prompt",
            "negativePrompt",
            "Negative",
        ]) {
            Some(Self::Negative)
        } else if matches(&["ModelName", "model_name", "modelName"]) {
            Some(Self::ModelName)
        } else if matches(&["Model"]) {
            Some(Self::Model)
        } else {
            None
        }
    }
}
