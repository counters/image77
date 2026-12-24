//! AI image generation metadata.

use std::borrow::Cow;

/// Generation parameters recovered from AI image metadata.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExifAiGenData<'a> {
    /// Positive prompt. `None` means the source did not provide it.
    pub prompt: Option<Cow<'a, str>>,
    /// Negative prompt. `None` means the source did not provide it; `Some("")`
    /// means the source explicitly recorded an empty negative prompt.
    pub negative_prompt: Option<Cow<'a, str>>,
    /// Normalized model name without directories or model file extensions.
    pub model: Option<Cow<'a, str>>,
}

impl ExifAiGenData<'_> {
    /// Returns `true` when none of the generation fields are present.
    pub fn is_empty(&self) -> bool {
        self.prompt.is_none() && self.negative_prompt.is_none() && self.model.is_none()
    }

    /// Returns `true` when the data identifies generation content, not just an
    /// explicitly empty negative prompt.
    pub(crate) fn is_meaningful(&self) -> bool {
        self.prompt.as_deref().is_some_and(|text| !text.is_empty())
            || self
                .negative_prompt
                .as_deref()
                .is_some_and(|text| !text.is_empty())
            || self.model.is_some()
    }

    /// Converts all borrowed text into owned strings.
    pub fn into_owned(self) -> ExifAiGenData<'static> {
        ExifAiGenData {
            prompt: self.prompt.map(owned_cow),
            negative_prompt: self.negative_prompt.map(owned_cow),
            model: self.model.map(owned_cow),
        }
    }
}

fn owned_cow(value: Cow<'_, str>) -> Cow<'static, str> {
    Cow::Owned(value.into_owned())
}
