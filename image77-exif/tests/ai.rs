mod common;

use std::borrow::Cow;

use common::*;
use image77_exif::{ExifAiGenData, ExifData};

fn parse_ai(bytes: &[u8]) -> ExifAiGenData<'_> {
    match image77_exif::parse(bytes) {
        Some(ExifData::AiGen(ai)) => ai,
        other => panic!("expected AI metadata, got {other:?}"),
    }
}

fn png_text(keyword: &str, text: &str) -> Vec<u8> {
    png_with_chunks(&[(b"tEXt", text_chunk(keyword, text))])
}

#[test]
fn parses_a1111_parameters_text() {
    let parameters = "violet lighthouse over a glass orchard\n\
Negative prompt: wobbly ladders, dusty lanterns\n\
Steps: 20, Sampler: Euler a, CFG scale: 7, Seed: 42, Size: 512x512, Model: fixture_model_a, Denoising strength: 0.42, Mask blur: 20";
    let png = png_text("parameters", parameters);
    let ai = parse_ai(&png);
    assert_eq!(
        ai.prompt.as_deref(),
        Some("violet lighthouse over a glass orchard")
    );
    assert_eq!(
        ai.negative_prompt.as_deref(),
        Some("wobbly ladders, dusty lanterns")
    );
    assert_eq!(ai.model.as_deref(), Some("fixture_model_a"));
    assert!(matches!(ai.prompt, Some(Cow::Borrowed(_))));
    assert!(matches!(ai.negative_prompt, Some(Cow::Borrowed(_))));
    assert!(matches!(ai.model, Some(Cow::Borrowed(_))));
    assert!(pointer_is_within(&png, ai.prompt.as_deref().unwrap()));
    assert!(pointer_is_within(
        &png,
        ai.negative_prompt.as_deref().unwrap()
    ));
    assert!(pointer_is_within(&png, ai.model.as_deref().unwrap()));
}

#[test]
fn distinguishes_absent_and_explicitly_empty_negative_prompt() {
    let explicit_empty = png_text(
        "parameters",
        "tiny brass submarine in a jar\nNegative prompt: \nSteps: 20, Model: models/blank_fixture.safetensors",
    );
    let ai = parse_ai(&explicit_empty);
    assert_eq!(ai.prompt.as_deref(), Some("tiny brass submarine in a jar"));
    assert_eq!(ai.negative_prompt.as_deref(), Some(""));
    assert_eq!(ai.model.as_deref(), Some("blank_fixture"));

    let absent = png_text(
        "parameters",
        "tiny brass submarine in a jar\nSteps: 20, Sampler: Euler",
    );
    let ai = parse_ai(&absent);
    assert_eq!(ai.prompt.as_deref(), Some("tiny brass submarine in a jar"));
    assert_eq!(ai.negative_prompt, None);
    assert_eq!(ai.model, None);

    let legacy_without_params_line = png_text("parameters", "paper kites over frozen tea");
    let ai = parse_ai(&legacy_without_params_line);
    assert_eq!(ai.prompt.as_deref(), Some("paper kites over frozen tea"));
    assert_eq!(ai.negative_prompt, None);
    assert_eq!(ai.model, None);
}

#[test]
fn parses_quoted_model_with_commas() {
    let png = png_text(
        "parameters",
        "mossy clocktower in fog\nNegative prompt: crooked windows, wet ink\nSteps: 10, Sampler: Euler, Model: \"dir/sub, name.ckpt\"",
    );
    let ai = parse_ai(&png);
    assert_eq!(ai.model.as_deref(), Some("sub, name"));
}

#[test]
fn parses_parameters_json_and_decodes_escapes() {
    let json = r#"{
        "smproj": {"ignored": [1, true, null]},
        "NegativePrompt": "",
        "PositivePrompt": "spiral notebook\n\"dancing\" \u043a\u043e\u0442 \ud83d\ude00",
        "ModelName": "dir\\fixture_model_b.safetensors",
        "Steps": 30
    }"#;
    let png = png_text("parameters-json", json);
    let ai = parse_ai(&png);
    assert_eq!(
        ai.prompt.as_deref(),
        Some("spiral notebook\n\"dancing\" кот 😀")
    );
    assert_eq!(ai.negative_prompt.as_deref(), Some(""));
    assert_eq!(ai.model.as_deref(), Some("fixture_model_b"));
    assert!(matches!(ai.prompt, Some(Cow::Owned(_))));
    assert!(matches!(ai.negative_prompt, Some(Cow::Borrowed(_))));
}

#[test]
fn parameters_json_borrows_strings_without_escapes() {
    let json = r#"{"PositivePrompt":"cobalt hummingbird at dawn","Model":"folder/sample_model_c.safetensors"}"#;
    let png = png_text("parameters-json", json);
    let ai = parse_ai(&png);
    assert_eq!(ai.prompt.as_deref(), Some("cobalt hummingbird at dawn"));
    assert_eq!(ai.negative_prompt, None);
    assert_eq!(ai.model.as_deref(), Some("sample_model_c"));
    assert!(matches!(ai.prompt, Some(Cow::Borrowed(_))));
    assert!(matches!(ai.model, Some(Cow::Borrowed(_))));
    assert!(pointer_is_within(&png, ai.prompt.as_deref().unwrap()));
    assert!(pointer_is_within(&png, ai.model.as_deref().unwrap()));
}

#[test]
fn chooses_highest_priority_ai_source_as_a_whole() {
    let graph = r#"{"1":{"class_type":"CheckpointLoaderSimple","inputs":{"ckpt_name":"graph_model.safetensors"}},"2":{"class_type":"CLIPTextEncode","inputs":{"text":"saffron clouds over marble stairs"}},"3":{"class_type":"CLIPTextEncode","inputs":{"text":"flickering shadows"}},"4":{"class_type":"KSampler","inputs":{"positive":["2",0],"negative":["3",0],"model":["1",0]}}}"#;
    let text = "lime green origami dragon\nNegative prompt: torn paper edges\nSteps: 20, Model: text_model.pt";
    let json = r#"{"PositivePrompt":"silver accordion in rain","NegativePrompt":"","ModelName":"json_model.safetensors"}"#;

    let all = png_with_chunks(&[
        (b"tEXt", text_chunk("prompt", graph)),
        (b"tEXt", text_chunk("parameters", text)),
        (b"tEXt", text_chunk("parameters-json", json)),
    ]);
    let ai = parse_ai(&all);
    assert_eq!(ai.prompt.as_deref(), Some("silver accordion in rain"));
    assert_eq!(ai.negative_prompt.as_deref(), Some(""));
    assert_eq!(ai.model.as_deref(), Some("json_model"));

    // The winning source is used in full, even when it has fewer fields.
    let json_model_only = png_with_chunks(&[
        (b"tEXt", text_chunk("parameters", text)),
        (
            b"tEXt",
            text_chunk("parameters-json", r#"{"ModelName":"only_model"}"#),
        ),
    ]);
    let ai = parse_ai(&json_model_only);
    assert_eq!(ai.prompt, None);
    assert_eq!(ai.negative_prompt, None);
    assert_eq!(ai.model.as_deref(), Some("only_model"));

    let text_and_graph = png_with_chunks(&[
        (b"tEXt", text_chunk("prompt", graph)),
        (b"tEXt", text_chunk("parameters", text)),
    ]);
    let ai = parse_ai(&text_and_graph);
    assert_eq!(ai.prompt.as_deref(), Some("lime green origami dragon"));
    assert_eq!(ai.negative_prompt.as_deref(), Some("torn paper edges"));
    assert_eq!(ai.model.as_deref(), Some("text_model"));

    // A malformed higher-priority source is skipped.
    let broken_json = png_with_chunks(&[
        (b"tEXt", text_chunk("parameters-json", "{not valid")),
        (b"tEXt", text_chunk("parameters", text)),
    ]);
    let ai = parse_ai(&broken_json);
    assert_eq!(ai.prompt.as_deref(), Some("lime green origami dragon"));
    assert_eq!(ai.model.as_deref(), Some("text_model"));
}

#[test]
fn parses_comfy_graph_fallback() {
    let graph = r#"{
        "1": {"class_type": "CheckpointLoaderSimple", "inputs": {"ckpt_name": "models\\fixture\\artifact.safetensors"}, "_meta": {"title": "load"}},
        "2": {"class_type": "CLIPTextEncode", "inputs": {"text": "brass owl reading a map", "clip": ["1", 1]}},
        "3": {"class_type": "CLIPTextEncode", "inputs": {"text": "smudged colors, extra wings", "clip": ["1", 1]}},
        "4": {"class_type": "KSampler", "inputs": {"positive": ["2", 0], "negative": ["3", 0], "model": ["1", 0], "seed": 42, "extra": [1, 2, {"a": true}]}}
    }"#;
    let png = png_text("prompt", graph);
    let ai = parse_ai(&png);
    assert_eq!(ai.prompt.as_deref(), Some("brass owl reading a map"));
    assert_eq!(
        ai.negative_prompt.as_deref(),
        Some("smudged colors, extra wings")
    );
    assert_eq!(ai.model.as_deref(), Some("artifact"));
    assert!(matches!(ai.prompt, Some(Cow::Borrowed(_))));
    assert!(pointer_is_within(&png, ai.prompt.as_deref().unwrap()));
}

#[test]
fn parses_custom_sampler_with_guider_and_guidance() {
    let graph = r#"{
        "1": {"class_type": "UNETLoader", "inputs": {"unet_name": "sample_engine.gguf"}},
        "2": {"class_type": "CLIPTextEncode", "inputs": {"text": "pebble mosaic dragonfly"}},
        "3": {"class_type": "CLIPTextEncode", "inputs": {"text": ""}},
        "4": {"class_type": "ConditioningSetArea", "inputs": {"conditioning": ["2", 0], "width": 64, "height": 64, "x": 0, "y": 0}},
        "5": {"class_type": "CFGGuider", "inputs": {"model": ["1", 0], "positive": ["4", 0], "negative": ["3", 0]}},
        "6": {"class_type": "SamplerCustomAdvanced", "inputs": {"guider": ["5", 0], "latent_image": ["9", 0]}}
    }"#;
    let png = png_text("prompt", graph);
    let ai = parse_ai(&png);
    assert_eq!(ai.prompt.as_deref(), Some("pebble mosaic dragonfly"));
    assert_eq!(ai.negative_prompt.as_deref(), Some(""));
    assert_eq!(ai.model.as_deref(), Some("sample_engine"));
}

#[test]
fn basic_guider_has_no_negative_prompt() {
    let graph = r#"{
        "1": {"class_type": "UNETLoader", "inputs": {"unet_name": "basic_model.safetensors"}},
        "2": {"class_type": "CLIPTextEncode", "inputs": {"text": "intricate glass garden"}},
        "3": {"class_type": "BasicGuider", "inputs": {"model": ["1", 0], "conditioning": ["2", 0]}},
        "4": {"class_type": "SamplerCustomAdvanced", "inputs": {"guider": ["3", 0]}}
    }"#;
    let png = png_text("prompt", graph);
    let ai = parse_ai(&png);
    assert_eq!(ai.prompt.as_deref(), Some("intricate glass garden"));
    assert_eq!(ai.negative_prompt, None);
    assert_eq!(ai.model.as_deref(), Some("basic_model"));
}

#[test]
fn comfy_graph_conflicting_samplers_resolve_to_none() {
    let graph = r#"{
        "1": {"class_type": "CheckpointLoaderSimple", "inputs": {"ckpt_name": "shared.safetensors"}},
        "2": {"class_type": "CLIPTextEncode", "inputs": {"text": "amber leaf on snow"}},
        "3": {"class_type": "CLIPTextEncode", "inputs": {"text": "indigo fish in clouds"}},
        "4": {"class_type": "CLIPTextEncode", "inputs": {"text": "faded chalk lines"}},
        "5": {"class_type": "KSampler", "inputs": {"positive": ["2", 0], "negative": ["4", 0], "model": ["1", 0]}},
        "6": {"class_type": "KSampler", "inputs": {"positive": ["3", 0], "negative": ["4", 0], "model": ["1", 0]}}
    }"#;
    let png = png_text("prompt", graph);
    let ai = parse_ai(&png);
    assert_eq!(ai.prompt, None);
    assert_eq!(ai.negative_prompt.as_deref(), Some("faded chalk lines"));
    assert_eq!(ai.model.as_deref(), Some("shared"));

    let multiple_loaders = png_text(
        "prompt",
        r#"{"1":{"class_type":"UNETLoader","inputs":{"unet_name":"a.gguf"}},"2":{"class_type":"UNETLoader","inputs":{"unet_name":"b.gguf"}}}"#,
    );
    assert!(image77_exif::parse(&multiple_loaders).is_none());
}

#[test]
fn ignores_unusable_comfy_graphs() {
    for graph in [
        r#"{"1":{"class_type":"CLIPTextEncode","inputs":{"text":"lonely paper boat"}}}"#,
        r#"{"1":{"class_type":"KSampler","inputs":{"positive":["99",0],"negative":["98",0],"model":["97",0]}}}"#,
        r#"{"1":{"class_type":"KSampler","inputs":{"positive":"not a link"}}}"#,
        r#"{"1":{"class_type":"KSampler","inputs":{"positive":["2",0],"negative":["3",0],"model":["4",0]}},"2":{"class_type":"CLIPTextEncode","inputs":{"text":""}},"3":{"class_type":"CLIPTextEncode","inputs":{"text":""}},"4":{"class_type":"Unknown","inputs":{}}}"#,
        "not json",
    ] {
        let png = png_text("prompt", graph);
        assert!(image77_exif::parse(&png).is_none());
    }
}

#[test]
fn parses_compressed_and_international_text_chunks() {
    let parameters = "rhubarb constellation in a teacup\nNegative prompt: smeared ink, broken compass\nSteps: 20, Model: compressed_fixture.safetensors";

    let ztxt = png_with_chunks(&[(b"zTXt", zxt_chunk("parameters", parameters))]);
    let ai = parse_ai(&ztxt);
    assert_eq!(
        ai.prompt.as_deref(),
        Some("rhubarb constellation in a teacup")
    );
    assert_eq!(
        ai.negative_prompt.as_deref(),
        Some("smeared ink, broken compass")
    );
    assert_eq!(ai.model.as_deref(), Some("compressed_fixture"));
    assert!(matches!(ai.prompt, Some(Cow::Owned(_))));

    let itxt_raw = png_with_chunks(&[(b"iTXt", itxt_chunk("parameters", parameters, false))]);
    let ai = parse_ai(&itxt_raw);
    assert_eq!(
        ai.prompt.as_deref(),
        Some("rhubarb constellation in a teacup")
    );
    assert!(matches!(ai.prompt, Some(Cow::Borrowed(_))));
    assert!(pointer_is_within(&itxt_raw, ai.prompt.as_deref().unwrap()));

    let itxt_zip = png_with_chunks(&[(b"iTXt", itxt_chunk("parameters", parameters, true))]);
    let ai = parse_ai(&itxt_zip);
    assert_eq!(
        ai.prompt.as_deref(),
        Some("rhubarb constellation in a teacup")
    );
    assert_eq!(ai.model.as_deref(), Some("compressed_fixture"));
    assert!(matches!(ai.prompt, Some(Cow::Owned(_))));

    let unicode = "фиолетовый жираф на льдине\nNegative prompt: размытые края\nSteps: 1, Model: фикстура_модели";
    let itxt_unicode = png_with_chunks(&[(b"iTXt", itxt_chunk("parameters", unicode, false))]);
    let ai = parse_ai(&itxt_unicode);
    assert_eq!(ai.prompt.as_deref(), Some("фиолетовый жираф на льдине"));
    assert_eq!(ai.negative_prompt.as_deref(), Some("размытые края"));
    assert_eq!(ai.model.as_deref(), Some("фикстура_модели"));
    assert!(matches!(ai.prompt, Some(Cow::Borrowed(_))));
}

#[test]
fn decodes_latin1_text_fallback() {
    let mut data = b"parameters\0".to_vec();
    data.extend_from_slice(b"cr\xe8me br\xfbl\xe9e\nNegative prompt: d\xe9j\xe0 vu");
    let png = png_with_chunks(&[(b"tEXt", data)]);
    let ai = parse_ai(&png);
    assert_eq!(ai.prompt.as_deref(), Some("crème brûlée"));
    assert_eq!(ai.negative_prompt.as_deref(), Some("déjà vu"));
    assert_eq!(ai.model, None);
}

#[test]
fn ignores_corrupt_compressed_chunks_and_oversized_streams() {
    let mut corrupt = b"parameters\0".to_vec();
    corrupt.push(0);
    corrupt.extend_from_slice(&[0x78, 0x9c, 0x00, 0xff, 0xff]);
    let png = png_with_chunks(&[(b"zTXt", corrupt)]);
    assert!(image77_exif::parse(&png).is_none());

    let mut oversized = b"parameters\0\0".to_vec();
    let big = vec![b'a'; 8 * 1024 * 1024 + 1];
    oversized.extend_from_slice(&miniz_oxide::deflate::compress_to_vec_zlib(&big, 6));
    let png = png_with_chunks(&[(b"zTXt", oversized)]);
    assert!(image77_exif::parse(&png).is_none());
}

#[test]
fn ai_metadata_takes_priority_over_photo_exif() {
    let tiff = sample_tiff(Endian::Little);
    let png = png_with_chunks(&[
        (b"eXIf", tiff),
        (
            b"tEXt",
            text_chunk(
                "parameters",
                "teal lantern on a bookshelf\nSteps: 5, Model: priority_fixture.safetensors",
            ),
        ),
    ]);
    let ai = parse_ai(&png);
    assert_eq!(ai.prompt.as_deref(), Some("teal lantern on a bookshelf"));
    assert_eq!(ai.model.as_deref(), Some("priority_fixture"));
}

#[test]
fn unrelated_png_text_is_ignored() {
    let png = png_with_chunks(&[
        (b"tEXt", text_chunk("Comment", "unrelated test text")),
        (
            b"tEXt",
            text_chunk("prompt", "scribbles that are not a graph"),
        ),
    ]);
    assert!(image77_exif::parse(&png).is_none());
}

#[test]
fn owned_ai_metadata_outlives_input_buffer() {
    let png = png_text(
        "parameters",
        "orange paper crane in mist\nNegative prompt: soft focus, dust\nSteps: 1, Model: dir/owned_fixture.safetensors",
    );
    let owned = image77_exif::parse(&png).unwrap().into_owned();
    drop(png);
    let ExifData::AiGen(ai) = owned else {
        panic!("expected AI metadata");
    };
    assert_eq!(ai.prompt.as_deref(), Some("orange paper crane in mist"));
    assert_eq!(ai.negative_prompt.as_deref(), Some("soft focus, dust"));
    assert_eq!(ai.model.as_deref(), Some("owned_fixture"));
    assert!(matches!(ai.prompt, Some(Cow::Owned(_))));
    assert!(!ai.is_empty());
}
