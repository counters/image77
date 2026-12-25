//! ComfyUI `prompt` graph fallback.

use std::borrow::Cow;

use super::json::JsonParser;
use super::model::normalize_model;
use crate::metadata::ExifAiGenData;

const MAX_GRAPH_DEPTH: u8 = 16;

type SamplerFields<'a> = (
    Option<Cow<'a, str>>,
    Option<Cow<'a, str>>,
    Option<Cow<'a, str>>,
);
type GuiderRefs<'n, 'a> = (
    Option<&'n InputRef<'a>>,
    Option<&'n InputRef<'a>>,
    Option<&'n InputRef<'a>>,
);

pub(super) fn parse<'a>(source: &Cow<'a, str>) -> Option<ExifAiGenData<'a>> {
    match source {
        Cow::Borrowed(text) => parse_text(text),
        Cow::Owned(text) => parse_text(text).map(ExifAiGenData::into_owned),
    }
}

fn parse_text(text: &str) -> Option<ExifAiGenData<'_>> {
    let nodes = parse_graph(text)?;
    let mut prompt = Unique::default();
    let mut negative = Unique::default();
    let mut model = Unique::default();
    let mut meaningful = false;
    for node in &nodes {
        let Some((node_prompt, node_negative, node_model)) = sampler_fields(&nodes, node) else {
            continue;
        };
        let node_meaningful = node_prompt.as_deref().is_some_and(|text| !text.is_empty())
            || node_negative
                .as_deref()
                .is_some_and(|text| !text.is_empty())
            || node_model.is_some();
        if !node_meaningful {
            continue;
        }
        meaningful = true;
        prompt.add(node_prompt);
        negative.add(node_negative);
        model.add(node_model);
    }

    if !meaningful {
        prompt = Unique::default();
        negative = Unique::default();
        model = Unique::default();
        for node in &nodes {
            model.add(node.model_name.clone());
        }
    }

    let prompt = prompt.get();
    let negative_prompt = negative.get();
    let model = model.get().and_then(normalize_model);
    if prompt.is_none() && negative_prompt.is_none() && model.is_none() {
        return None;
    }
    Some(ExifAiGenData {
        prompt,
        negative_prompt,
        model,
    })
}

/// Keeps a single unambiguous value; conflicting candidates resolve to `None`.
#[derive(Default)]
struct Unique<'a> {
    value: Option<Cow<'a, str>>,
    ambiguous: bool,
}

impl<'a> Unique<'a> {
    fn add(&mut self, candidate: Option<Cow<'a, str>>) {
        let Some(candidate) = candidate else {
            return;
        };
        match &self.value {
            None => self.value = Some(candidate),
            Some(current) if current.as_ref() == candidate.as_ref() => {}
            Some(_) => self.ambiguous = true,
        }
    }

    fn get(self) -> Option<Cow<'a, str>> {
        if self.ambiguous { None } else { self.value }
    }
}

fn sampler_fields<'a>(nodes: &[Node<'a>], node: &Node<'a>) -> Option<SamplerFields<'a>> {
    let class = node.class_type.as_deref()?;
    let direct = matches!(class, "KSampler" | "KSamplerAdvanced");
    let custom = matches!(class, "SamplerCustom" | "SamplerCustomAdvanced");
    if !direct && !custom {
        return None;
    }
    let guider = if custom && node.positive.is_none() && node.negative.is_none() {
        guider_refs(nodes, node.guider.as_ref())
    } else {
        None
    };
    let (positive, negative, model) = if let Some((positive, negative, model)) = guider {
        (positive, negative, model)
    } else {
        (
            node.positive.as_ref(),
            node.negative.as_ref(),
            node.model.as_ref(),
        )
    };
    Some((
        conditioning_text(nodes, positive, 0),
        conditioning_text(nodes, negative, 0),
        model_name(nodes, model, 0),
    ))
}

fn guider_refs<'n, 'a>(
    nodes: &'n [Node<'a>],
    input: Option<&InputRef<'a>>,
) -> Option<GuiderRefs<'n, 'a>> {
    let node = linked_node(nodes, input)?;
    match node.class_type.as_deref()? {
        "BasicGuider" => Some((node.conditioning.as_ref(), None, node.model.as_ref())),
        "CFGGuider" | "DualCFGGuider" => Some((
            node.positive.as_ref(),
            node.negative.as_ref(),
            node.model.as_ref(),
        )),
        _ => None,
    }
}

fn conditioning_text<'a>(
    nodes: &[Node<'a>],
    input: Option<&InputRef<'_>>,
    depth: u8,
) -> Option<Cow<'a, str>> {
    if depth > MAX_GRAPH_DEPTH {
        return None;
    }
    let node = linked_node(nodes, input)?;
    match node.class_type.as_deref()? {
        "CLIPTextEncode" => node.text.clone(),
        class
            if class.ends_with("Guidance")
                || matches!(
                    class,
                    "ConditioningSetArea"
                        | "ConditioningSetAreaPercentage"
                        | "ConditioningSetAreaStrength"
                        | "ConditioningSetMask"
                        | "ConditioningSetTimestepRange"
                        | "ConditioningZeroOut"
                ) =>
        {
            conditioning_text(nodes, node.conditioning.as_ref(), depth + 1)
        }
        _ => None,
    }
}

fn model_name<'a>(
    nodes: &[Node<'a>],
    input: Option<&InputRef<'_>>,
    depth: u8,
) -> Option<Cow<'a, str>> {
    if depth > MAX_GRAPH_DEPTH {
        return None;
    }
    let node = linked_node(nodes, input)?;
    if let Some(name) = &node.model_name {
        return Some(name.clone());
    }
    model_name(nodes, node.model.as_ref(), depth + 1)
}

fn linked_node<'n, 'a>(
    nodes: &'n [Node<'a>],
    input: Option<&InputRef<'_>>,
) -> Option<&'n Node<'a>> {
    let InputRef::Link(id) = input? else {
        return None;
    };
    nodes.iter().find(|node| node.id.as_ref() == id.as_ref())
}

fn parse_graph(text: &str) -> Option<Vec<Node<'_>>> {
    let mut parser = JsonParser::new(text);
    parser.skip_ws();
    if !parser.take(b'{') {
        return None;
    }
    parser.skip_ws();
    if parser.take(b'}') {
        return None;
    }
    let mut nodes = Vec::new();
    loop {
        let id = parser.parse_string()?;
        parser.skip_ws();
        if !parser.take(b':') {
            return None;
        }
        nodes.push(parse_node(&mut parser, id)?);
        parser.skip_ws();
        if parser.take(b',') {
            continue;
        }
        if parser.take(b'}') {
            break;
        }
        return None;
    }
    Some(nodes)
}

fn parse_node<'a>(parser: &mut JsonParser<'a>, id: Cow<'a, str>) -> Option<Node<'a>> {
    parser.skip_ws();
    if !parser.take(b'{') {
        return None;
    }
    let mut node = Node::new(id);
    parser.skip_ws();
    if parser.take(b'}') {
        return Some(node);
    }
    loop {
        let key = parser.parse_string()?;
        parser.skip_ws();
        if !parser.take(b':') {
            return None;
        }
        match key.as_ref() {
            "class_type" => set_string(parser, &mut node.class_type)?,
            "inputs" => parse_inputs(parser, &mut node)?,
            _ => parser.skip_value()?,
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
    Some(node)
}

fn parse_inputs<'a>(parser: &mut JsonParser<'a>, node: &mut Node<'a>) -> Option<()> {
    parser.skip_ws();
    if !parser.take(b'{') {
        return None;
    }
    parser.skip_ws();
    if parser.take(b'}') {
        return Some(());
    }
    loop {
        let key = parser.parse_string()?;
        parser.skip_ws();
        if !parser.take(b':') {
            return None;
        }
        match key.as_ref() {
            "positive" => node.positive = Some(parse_input(parser)?),
            "negative" => node.negative = Some(parse_input(parser)?),
            "conditioning" => node.conditioning = Some(parse_input(parser)?),
            "guider" => node.guider = Some(parse_input(parser)?),
            "model" => node.model = Some(parse_input(parser)?),
            "text" => set_string(parser, &mut node.text)?,
            "ckpt_name" | "unet_name" | "model_name" | "model_path" => {
                if node.model_name.is_none() {
                    set_string(parser, &mut node.model_name)?;
                } else {
                    parser.skip_value()?;
                }
            }
            _ => parser.skip_value()?,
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
    Some(())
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

fn parse_input<'a>(parser: &mut JsonParser<'a>) -> Option<InputRef<'a>> {
    parser.skip_ws();
    if parser.peek() == Some(b'"') {
        parser.skip_value()?;
        return Some(InputRef::Other);
    }
    let mut probe = parser.clone();
    if let Some(node) = try_link(&mut probe) {
        *parser = probe;
        return Some(InputRef::Link(node));
    }
    parser.skip_value()?;
    Some(InputRef::Other)
}

fn try_link<'a>(parser: &mut JsonParser<'a>) -> Option<Cow<'a, str>> {
    parser.skip_ws();
    if !parser.take(b'[') {
        return None;
    }
    parser.skip_ws();
    if parser.peek() != Some(b'"') {
        return None;
    }
    let node = parser.parse_string()?;
    parser.skip_ws();
    if !parser.take(b',') {
        return None;
    }
    parser.skip_ws();
    parser.skip_value()?;
    parser.skip_ws();
    if !parser.take(b']') {
        return None;
    }
    Some(node)
}

enum InputRef<'a> {
    Link(Cow<'a, str>),
    Other,
}

struct Node<'a> {
    id: Cow<'a, str>,
    class_type: Option<Cow<'a, str>>,
    text: Option<Cow<'a, str>>,
    positive: Option<InputRef<'a>>,
    negative: Option<InputRef<'a>>,
    conditioning: Option<InputRef<'a>>,
    guider: Option<InputRef<'a>>,
    model: Option<InputRef<'a>>,
    model_name: Option<Cow<'a, str>>,
}

impl<'a> Node<'a> {
    fn new(id: Cow<'a, str>) -> Self {
        Self {
            id,
            class_type: None,
            text: None,
            positive: None,
            negative: None,
            conditioning: None,
            guider: None,
            model: None,
            model_name: None,
        }
    }
}
