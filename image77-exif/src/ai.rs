//! AI generation metadata extraction from PNG text chunks.

mod comfy_graph;
mod json;
mod model;
mod parameters;
mod parameters_json;

use std::borrow::Cow;

use crate::metadata::ExifAiGenData;

/// A recognized AI metadata text source and its precedence.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SourceKind {
    ParametersJson,
    Parameters,
    ComfyGraph,
}

impl SourceKind {
    pub(crate) fn from_keyword(keyword: &[u8]) -> Option<Self> {
        if keyword.eq_ignore_ascii_case(b"parameters-json") {
            Some(Self::ParametersJson)
        } else if keyword.eq_ignore_ascii_case(b"parameters") {
            Some(Self::Parameters)
        } else if keyword.eq_ignore_ascii_case(b"prompt") {
            Some(Self::ComfyGraph)
        } else {
            None
        }
    }

    pub(crate) const fn rank(self) -> u8 {
        match self {
            Self::ParametersJson => 3,
            Self::Parameters => 2,
            Self::ComfyGraph => 1,
        }
    }
}

pub(crate) fn parse<'a>(kind: SourceKind, source: Cow<'a, str>) -> Option<ExifAiGenData<'a>> {
    let data = match kind {
        SourceKind::ParametersJson => parameters_json::parse(&source),
        SourceKind::Parameters => parameters::parse(&source),
        SourceKind::ComfyGraph => comfy_graph::parse(&source),
    }?;
    data.is_meaningful().then_some(data)
}
