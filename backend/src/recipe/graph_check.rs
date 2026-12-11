//! Test-only structural check for compiled Comfy API graphs (Generate's recipes, the
//! Prompt Tools text graphs, and the Select by name and Remove background graphs).
//!
//! ComfyUI rejects a prompt whose links point at a missing node or output, and a link
//! into the wrong kind of input (a CLIP into `model`) fails at run time. This check
//! knows the outputs and link inputs of every node class the compiler emits, so a
//! wiring mistake fails a unit test instead of a user's generate.

use serde_json::Value;
use std::collections::HashSet;

const MODEL: &str = "MODEL";
const CLIP: &str = "CLIP";
const VAE: &str = "VAE";
const CONDITIONING: &str = "CONDITIONING";
const LATENT: &str = "LATENT";
const IMAGE: &str = "IMAGE";
const UPSCALE_MODEL: &str = "UPSCALE_MODEL";
const NOISE: &str = "NOISE";
const GUIDER: &str = "GUIDER";
const SAMPLER: &str = "SAMPLER";
const SIGMAS: &str = "SIGMAS";
const MASK: &str = "MASK";
const CONTROL_NET: &str = "CONTROL_NET";
const CLIP_VISION: &str = "CLIP_VISION";
const CLIP_VISION_OUTPUT: &str = "CLIP_VISION_OUTPUT";
const STYLE_MODEL: &str = "STYLE_MODEL";
const IPADAPTER: &str = "IPADAPTER";
const MODEL_PATCH: &str = "MODEL_PATCH";
const POSE_KEYPOINT: &str = "POSE_KEYPOINT";
const STRING: &str = "STRING";
const INT: &str = "INT";
/// `WeVisOneDetect`'s boxes output (`io.BoundingBox`).
const BOUNDING_BOX: &str = "BOUNDING_BOX";
/// A plain list (`io.Array`), such as `CreateBoundingBoxes`' prompt elements.
const ARRAY: &str = "ARRAY";
/// A text model's saved conversation (`io.ModelState`, ComfyUI v0.48.0): its KV cache, so
/// a later `TextGenerateV2` can continue the same chat.
const MODEL_STATE: &str = "MODEL_STATE";
/// A link input that takes any type (`*` in ComfyUI), such as PreviewAny's `source`.
const ANY: &str = "*";

/// The output nodes the check walks back from: every other node must feed one.
const OUTPUT_CLASSES: [&str; 2] = ["SaveImage", "PreviewAny"];

/// A node class: its outputs in slot order, and every link input it takes (name, type):
/// the required ones in `links`, the ones it may go without in `optional_links`.
pub(crate) struct NodeSpec {
    pub(crate) outputs: &'static [&'static str],
    pub(crate) links: &'static [(&'static str, &'static str)],
    pub(crate) optional_links: &'static [(&'static str, &'static str)],
}

/// Outputs and link inputs of each node class the recipe compiler, Prompt Tools and the
/// Select by name graphs emit (ComfyUI core, Ultimate SD Upscale, the ControlNet preprocessors and
/// IP-Adapter). `None` = a class this check doesn't know yet: add it here when a compiler
/// starts emitting it.
pub(crate) fn node_spec(class_type: &str) -> Option<NodeSpec> {
    let spec = |outputs, links| {
        Some(NodeSpec {
            outputs,
            links,
            optional_links: &[],
        })
    };
    match class_type {
        // Loaders.
        "CheckpointLoaderSimple" => spec(&[MODEL, CLIP, VAE], &[]),
        "UNETLoader" => spec(&[MODEL], &[]),
        "CLIPLoader" | "DualCLIPLoader" | "TripleCLIPLoader" => spec(&[CLIP], &[]),
        "VAELoader" => spec(&[VAE], &[]),
        "UpscaleModelLoader" => spec(&[UPSCALE_MODEL], &[]),
        "ControlNetLoader" => spec(&[CONTROL_NET], &[]),
        "SetUnionControlNetType" => spec(&[CONTROL_NET], &[("control_net", CONTROL_NET)]),
        "CLIPVisionLoader" => spec(&[CLIP_VISION], &[]),
        "StyleModelLoader" => spec(&[STYLE_MODEL], &[]),
        "IPAdapterModelLoader" => spec(&[IPADAPTER], &[]),
        "ModelPatchLoader" => spec(&[MODEL_PATCH], &[]),
        "LoraLoader" => spec(&[MODEL, CLIP], &[("model", MODEL), ("clip", CLIP)]),
        // Model patches.
        "ModelSamplingAuraFlow"
        | "ModelSamplingDiscrete"
        | "ModelSamplingFlux"
        | "ModelSamplingSD3"
        | "CFGOverride"
        | "CFGNorm"
        | "DifferentialDiffusion"
        | "SkipLayerGuidanceDiTSimple"
        | "QwenImage21Cache"
        | "LoraLoaderModelOnly" => spec(&[MODEL], &[("model", MODEL)]),
        // `image_negative` and `attn_mask` are optional; the compiler wires neither.
        "IPAdapterAdvanced" => spec(
            &[MODEL],
            &[
                ("model", MODEL),
                ("ipadapter", IPADAPTER),
                ("image", IMAGE),
                ("clip_vision", CLIP_VISION),
            ],
        ),
        // Z-Image's Fun ControlNet (core, experimental). `image` is optional in ComfyUI (an
        // inpaint can go without); a ControlNet always wires it. `inpaint_image` and `mask`
        // are its inpaint mode, which nothing wires.
        "ZImageFunControlnet" => Some(NodeSpec {
            outputs: &[MODEL],
            links: &[
                ("model", MODEL),
                ("model_patch", MODEL_PATCH),
                ("vae", VAE),
                ("image", IMAGE),
            ],
            optional_links: &[("inpaint_image", IMAGE), ("mask", MASK)],
        }),
        // USO's style reference (core, experimental): the picture through its projector.
        "USOStyleReference" => spec(
            &[MODEL],
            &[
                ("model", MODEL),
                ("model_patch", MODEL_PATCH),
                ("clip_vision_output", CLIP_VISION_OUTPUT),
            ],
        ),
        "CLIPSetLastLayer" | "T5TokenizerOptions" => spec(&[CLIP], &[("clip", CLIP)]),
        // Conditioning.
        // `text` is a widget, or a link from a node that writes the prompt (FLUX 3's layout).
        "CLIPTextEncode" => Some(NodeSpec {
            outputs: &[CONDITIONING],
            links: &[("clip", CLIP)],
            optional_links: &[("text", STRING)],
        }),
        // preview, bboxes, elements. The boxes are its `editor_state` widget; `background`
        // and `bboxes` are optional links nothing wires.
        "CreateBoundingBoxes" => spec(&[IMAGE, BOUNDING_BOX, ARRAY], &[]),
        "Flux3LayoutPrompt" => spec(&[STRING], &[("element", ARRAY)]),
        "ConditioningZeroOut" | "FluxGuidance" | "FluxKontextMultiReferenceLatentMethod" => {
            spec(&[CONDITIONING], &[("conditioning", CONDITIONING)])
        }
        // The prompt read with up to three pictures (Krea 2's style reference and a Qwen Image
        // edit wire one). `vae` is optional in ComfyUI (without it the pictures add no
        // reference latent); both always wire it.
        "TextEncodeQwenImageEditPlus" => Some(NodeSpec {
            outputs: &[CONDITIONING],
            links: &[("clip", CLIP), ("vae", VAE), ("image1", IMAGE)],
            optional_links: &[("image2", IMAGE), ("image3", IMAGE)],
        }),
        // Qwen-Image 2.1's prompt and negative in one node: positive, negative, and an empty
        // latent at the first picture's size. `vae` and the `images.image_1`… pictures are
        // optional (an edit's); a text-to-image graph wires neither.
        "TextEncodeQwenImage21" => Some(NodeSpec {
            outputs: &[CONDITIONING, CONDITIONING, LATENT],
            links: &[("clip", CLIP)],
            optional_links: &[("vae", VAE), ("images.image_1", IMAGE)],
        }),
        // `latent` is optional in ComfyUI (without it the node passes the conditioning
        // through); an edit always wires it.
        "ReferenceLatent" => spec(
            &[CONDITIONING],
            &[("conditioning", CONDITIONING), ("latent", LATENT)],
        ),
        // positive, negative, empty_latent. `negative` and `vae` are optional in ComfyUI (no
        // VAE ignores the pictures); an edit always wires the VAE, and the negative on a
        // `KSampler` graph (FLUX 3) but not under a `BasicGuider` (Ideogram 4.6). Its image
        // group takes `images.image0`…; an edit wires the first.
        "ReferenceMultiLatent" => Some(NodeSpec {
            outputs: &[CONDITIONING, CONDITIONING, LATENT],
            links: &[
                ("positive", CONDITIONING),
                ("vae", VAE),
                ("images.image0", IMAGE),
            ],
            optional_links: &[("negative", CONDITIONING), ("images.image1", IMAGE)],
        }),
        "CLIPVisionEncode" => spec(
            &[CLIP_VISION_OUTPUT],
            &[("clip_vision", CLIP_VISION), ("image", IMAGE)],
        ),
        "StyleModelApply" => spec(
            &[CONDITIONING],
            &[
                ("conditioning", CONDITIONING),
                ("style_model", STYLE_MODEL),
                ("clip_vision_output", CLIP_VISION_OUTPUT),
            ],
        ),
        // `vae` is optional in ComfyUI; the compiler always wires it.
        "ControlNetApplyAdvanced" => spec(
            &[CONDITIONING, CONDITIONING],
            &[
                ("positive", CONDITIONING),
                ("negative", CONDITIONING),
                ("control_net", CONTROL_NET),
                ("image", IMAGE),
                ("vae", VAE),
            ],
        ),
        "InpaintModelConditioning" => spec(
            &[CONDITIONING, CONDITIONING, LATENT],
            &[
                ("positive", CONDITIONING),
                ("negative", CONDITIONING),
                ("vae", VAE),
                ("pixels", IMAGE),
                ("mask", MASK),
            ],
        ),
        // Latents.
        "EmptySD3LatentImage" => spec(&[LATENT], &[]),
        // An edit links the size to its picture's (`GetImageSize`), and SUPIR to the size of
        // the image it restores.
        "EmptyLatentImage" | "EmptyFlux2LatentImage" => Some(NodeSpec {
            outputs: &[LATENT],
            links: &[],
            optional_links: &[("width", INT), ("height", INT)],
        }),
        "SetLatentNoiseMask" => spec(&[LATENT], &[("samples", LATENT), ("mask", MASK)]),
        // Sampling.
        "KSampler" => spec(
            &[LATENT],
            &[
                ("model", MODEL),
                ("positive", CONDITIONING),
                ("negative", CONDITIONING),
                ("latent_image", LATENT),
            ],
        ),
        "RandomNoise" => spec(&[NOISE], &[]),
        "KSamplerSelect" => spec(&[SAMPLER], &[]),
        // An edit links the size to its picture's, as on the empty latent.
        "Flux2Scheduler" | "Ideogram4Scheduler" => Some(NodeSpec {
            outputs: &[SIGMAS],
            links: &[],
            optional_links: &[("width", INT), ("height", INT)],
        }),
        "SplitSigmasDenoise" => spec(&[SIGMAS, SIGMAS], &[("sigmas", SIGMAS)]),
        "BasicGuider" => spec(
            &[GUIDER],
            &[("model", MODEL), ("conditioning", CONDITIONING)],
        ),
        "CFGGuider" => spec(
            &[GUIDER],
            &[
                ("model", MODEL),
                ("positive", CONDITIONING),
                ("negative", CONDITIONING),
            ],
        ),
        "DualModelGuider" => spec(
            &[GUIDER],
            &[
                ("model", MODEL),
                ("model_negative", MODEL),
                ("positive", CONDITIONING),
                ("negative", CONDITIONING),
            ],
        ),
        "SamplerCustomAdvanced" => spec(
            &[LATENT, LATENT],
            &[
                ("noise", NOISE),
                ("guider", GUIDER),
                ("sampler", SAMPLER),
                ("sigmas", SIGMAS),
                ("latent_image", LATENT),
            ],
        ),
        // Images. Since v0.48.0 `ImageBlur`'s `image` takes an image or a mask and its output
        // is the same type as what came in. Inpaint still turns its mask into an image
        // first, which every pinned ComfyUI accepts, so the spec stays image in, image out.
        "LoadImage" => spec(&[IMAGE, MASK], &[]),
        "ImageScale"
        | "ImageScaleBy"
        | "ImageScaleToTotalPixels"
        | "FluxKontextImageScale"
        | "ImageCrop"
        | "ImageBlur"
        | "Canny" => spec(&[IMAGE], &[("image", IMAGE)]),
        // Its `input` takes an image or a mask and gives back the same type; the compiler
        // only resizes images. `resize_type` is a dynamic combo of plain values.
        "ResizeImageMaskNode" => spec(&[IMAGE], &[("input", IMAGE)]),
        // An Ideogram 4.6 edit's decoded image, with the unchanged pixels put back from the
        // picture it edited. `mask` (areas that always keep the edit) is optional; nothing
        // wires it.
        "Ideogram46Snapback" => Some(NodeSpec {
            outputs: &[IMAGE],
            links: &[("image", IMAGE), ("reference", IMAGE)],
            optional_links: &[("mask", MASK)],
        }),
        // `ColorTransfer`'s `source_stats` is a dynamic combo of plain values.
        "ColorTransfer" => spec(&[IMAGE], &[("image_target", IMAGE), ("image_ref", IMAGE)]),
        // width, height, batch_size.
        "GetImageSize" => spec(&[INT, INT, INT], &[("image", IMAGE)]),
        // `mask` is optional in ComfyUI; the compiler always wires it.
        "ImageCompositeMasked" => spec(
            &[IMAGE],
            &[("destination", IMAGE), ("source", IMAGE), ("mask", MASK)],
        ),
        // ControlNet preprocessors (`comfyui_controlnet_aux`).
        "DepthAnythingV2Preprocessor" | "LineArtPreprocessor" => {
            spec(&[IMAGE], &[("image", IMAGE)])
        }
        "OpenposePreprocessor" => spec(&[IMAGE, POSE_KEYPOINT], &[("image", IMAGE)]),
        "ImagePadForOutpaint" => spec(&[IMAGE, MASK], &[("image", IMAGE)]),
        // Its `padding_type` and `padding_style` dynamic combos are widgets
        // (`padding_type.left` and so on), never links.
        "PadImageNode" => spec(&[IMAGE], &[("image", IMAGE)]),
        // Masks.
        "LoadImageMask" => spec(&[MASK], &[]),
        "MaskComposite" => spec(&[MASK], &[("destination", MASK), ("source", MASK)]),
        "GrowMask" | "CropMask" => spec(&[MASK], &[("mask", MASK)]),
        "MaskToImage" => spec(&[IMAGE], &[("mask", MASK)]),
        "InvertMask" => spec(&[MASK], &[("mask", MASK)]),
        // Stores `1 - alpha` as the picture's alpha channel.
        "JoinImageWithAlpha" => spec(&[IMAGE], &[("image", IMAGE), ("alpha", MASK)]),
        // Select by name: masks, boxes, points (JSON) and the raw answer. `bboxes` is only for
        // its `visual_prompt` task; nothing wires it.
        "WeVisOneDetect" => Some(NodeSpec {
            outputs: &[MASK, BOUNDING_BOX, STRING, STRING],
            links: &[("clip", CLIP), ("image", IMAGE)],
            optional_links: &[("bboxes", BOUNDING_BOX)],
        }),
        "ImageToMask" => spec(&[MASK], &[("image", IMAGE)]),
        "VAEEncode" => spec(&[LATENT], &[("pixels", IMAGE), ("vae", VAE)]),
        "VAEDecode" => spec(&[IMAGE], &[("samples", LATENT), ("vae", VAE)]),
        "ImageUpscaleWithModel" => spec(
            &[IMAGE],
            &[("upscale_model", UPSCALE_MODEL), ("image", IMAGE)],
        ),
        "UltimateSDUpscale" => spec(
            &[IMAGE],
            &[
                ("image", IMAGE),
                ("model", MODEL),
                ("positive", CONDITIONING),
                ("negative", CONDITIONING),
                ("vae", VAE),
                ("upscale_model", UPSCALE_MODEL),
            ],
        ),
        "UltimateSDUpscaleGuider" => spec(
            &[IMAGE],
            &[
                ("image", IMAGE),
                ("guider", GUIDER),
                ("sampler", SAMPLER),
                ("sigmas", SIGMAS),
                ("vae", VAE),
                ("upscale_model", UPSCALE_MODEL),
            ],
        ),
        // SUPIR (core): patches an SDXL model with the SUPIR weights and the image it restores.
        "SUPIRApply" => spec(
            &[MODEL],
            &[
                ("model", MODEL),
                ("model_patch", MODEL_PATCH),
                ("vae", VAE),
                ("image", IMAGE),
            ],
        ),
        // SeedVR2 (core).
        "SeedVR2Preprocess" => spec(&[IMAGE], &[("resized_images", IMAGE)]),
        // positive, negative.
        "SeedVR2Conditioning" => spec(
            &[CONDITIONING, CONDITIONING],
            &[("model", MODEL), ("vae_conditioning", LATENT)],
        ),
        "SeedVR2PostProcessing" => spec(
            &[IMAGE],
            &[("images", IMAGE), ("original_resized_images", IMAGE)],
        ),
        "SaveImage" => spec(&[], &[("images", IMAGE)]),
        // Text (Prompt Tools, Chat). Slot 0 is the answer with the reasoning taken out, slot 1
        // the reasoning, slot 2 the conversation's model state (v0.48.0) for a later turn to
        // continue; nothing reads slot 2, and an unread state is freed after the run. Its
        // image group takes `images.image1`…`images.image50`; Image to Prompt wires up to
        // `IMAGE_TO_PROMPT_MAX_IMAGES` (6) of them, listed here. The `videos.video<n>` and
        // `audios.audio<n>` groups are optional links too; nothing wires them.
        "TextGenerateV2" => Some(NodeSpec {
            outputs: &[STRING, STRING, MODEL_STATE],
            links: &[("clip", CLIP)],
            optional_links: &[
                ("images.image1", IMAGE),
                ("images.image2", IMAGE),
                ("images.image3", IMAGE),
                ("images.image4", IMAGE),
                ("images.image5", IMAGE),
                ("images.image6", IMAGE),
                ("system_prompt", STRING),
                ("model_state", MODEL_STATE),
            ],
        }),
        // The core "Text (Multiline)" node that holds a Prompt Tools system prompt.
        "PrimitiveStringMultiline" => spec(&[STRING], &[]),
        "PreviewAny" => spec(&[], &[("source", ANY)]),
        _ => None,
    }
}

/// A link input: `[node_id, output_slot]`.
fn as_link(value: &Value) -> Option<(&str, usize)> {
    match value.as_array()?.as_slice() {
        [id, slot] => Some((id.as_str()?, usize::try_from(slot.as_u64()?).ok()?)),
        _ => None,
    }
}

/// Every problem with `graph`, empty when it is a valid prompt for ComfyUI:
/// each node has a known `class_type` and an `inputs` object; each link points at an
/// existing node and output, of the type the input takes; no required link is missing;
/// and every node feeds an output node, `SaveImage` or `PreviewAny` (ComfyUI skips
/// anything else, so a node that feeds nothing means the compiler wired around it).
pub(crate) fn graph_problems(graph: &Value) -> Vec<String> {
    let mut problems = Vec::new();
    let Some(nodes) = graph.as_object().filter(|n| !n.is_empty()) else {
        return vec!["graph is not a non-empty object".into()];
    };

    for (id, node) in nodes {
        let Some(class_type) = node.get("class_type").and_then(Value::as_str) else {
            problems.push(format!("node {id} has no class_type"));
            continue;
        };
        let Some(inputs) = node.get("inputs").and_then(Value::as_object) else {
            problems.push(format!("node {id} ({class_type}) has no inputs object"));
            continue;
        };
        let Some(spec) = node_spec(class_type) else {
            problems.push(format!("node {id}: unknown class_type {class_type}"));
            continue;
        };
        for (name, value) in inputs {
            if !value.is_array() {
                continue;
            }
            let Some((from, slot)) = as_link(value) else {
                problems.push(format!("{id}.{name} is a list but not a [node, slot] link"));
                continue;
            };
            let Some(want) = spec
                .links
                .iter()
                .chain(spec.optional_links)
                .find(|(n, _)| n == name)
                .map(|(_, t)| *t)
            else {
                problems.push(format!(
                    "{id}.{name}: {class_type} takes no link input '{name}'"
                ));
                continue;
            };
            let Some(source) = nodes.get(from) else {
                problems.push(format!("{id}.{name} links to missing node {from}"));
                continue;
            };
            let source_class = source
                .get("class_type")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let Some(source_spec) = node_spec(source_class) else {
                continue; // reported on the source node itself
            };
            match source_spec.outputs.get(slot) {
                None => problems.push(format!(
                    "{id}.{name} links to output {slot} of {from} ({source_class}), which has {}",
                    source_spec.outputs.len()
                )),
                Some(got) if want != ANY && *got != want => problems.push(format!(
                    "{id}.{name} wants {want} but {from} ({source_class}) output {slot} is {got}"
                )),
                Some(_) => {}
            }
        }
        for (name, _) in spec.links {
            if inputs.get(*name).and_then(as_link).is_none() {
                problems.push(format!(
                    "{id} ({class_type}) is missing link input '{name}'"
                ));
            }
        }
    }

    // Walk back from every output node; whatever is never reached is dead weight.
    let mut stack: Vec<&str> = nodes
        .iter()
        .filter(|(_, n)| {
            n.get("class_type")
                .and_then(Value::as_str)
                .is_some_and(|c| OUTPUT_CLASSES.contains(&c))
        })
        .map(|(id, _)| id.as_str())
        .collect();
    if stack.is_empty() {
        problems.push("graph has no output node (SaveImage or PreviewAny)".into());
    }
    let mut reached: HashSet<&str> = HashSet::new();
    while let Some(id) = stack.pop() {
        if !reached.insert(id) {
            continue;
        }
        let inputs = nodes
            .get(id)
            .and_then(|n| n.get("inputs"))
            .and_then(Value::as_object);
        for value in inputs.into_iter().flat_map(|i| i.values()) {
            if let Some((from, _)) = as_link(value) {
                if nodes.contains_key(from) {
                    stack.push(from);
                }
            }
        }
    }
    for id in nodes.keys() {
        if !reached.contains(id.as_str()) {
            problems.push(format!("node {id} never reaches an output node"));
        }
    }
    problems
}

/// Panic with every problem in `graph` (see [`graph_problems`]), labelled `what`.
pub(crate) fn assert_valid_graph(what: &str, graph: &Value) {
    let problems = graph_problems(graph);
    assert!(
        problems.is_empty(),
        "{what}: invalid graph:\n  {}\n{}",
        problems.join("\n  "),
        serde_json::to_string_pretty(graph).unwrap_or_default()
    );
}

/// The node a link input points at: `(node_id, slot)`.
pub(crate) fn link_of<'a>(
    graph: &'a Value,
    node_id: &str,
    input: &str,
) -> Option<(&'a str, usize)> {
    as_link(graph.get(node_id)?.get("inputs")?.get(input)?)
}

/// Ids of every node of `class_type`, in numeric order.
pub(crate) fn nodes_of_class<'a>(graph: &'a Value, class_type: &str) -> Vec<&'a str> {
    let mut ids: Vec<&str> = graph
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(_, n)| n.get("class_type").and_then(Value::as_str) == Some(class_type))
        .map(|(id, _)| id.as_str())
        .collect();
    ids.sort_by_key(|id| id.parse::<u64>().unwrap_or(u64::MAX));
    ids
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn minimal() -> Value {
        json!({
            "1": { "class_type": "CheckpointLoaderSimple", "inputs": { "ckpt_name": "x" } },
            "2": { "class_type": "CLIPTextEncode", "inputs": { "text": "a", "clip": ["1", 1] } },
            "3": { "class_type": "EmptyLatentImage", "inputs": { "width": 8, "height": 8, "batch_size": 1 } },
            "4": { "class_type": "KSampler", "inputs": {
                "model": ["1", 0], "positive": ["2", 0], "negative": ["2", 0], "latent_image": ["3", 0]
            } },
            "5": { "class_type": "VAEDecode", "inputs": { "samples": ["4", 0], "vae": ["1", 2] } },
            "6": { "class_type": "SaveImage", "inputs": { "filename_prefix": "x", "images": ["5", 0] } }
        })
    }

    fn set(graph: &mut Value, node: &str, input: &str, value: Value) {
        graph[node]["inputs"][input] = value;
    }

    #[test]
    fn accepts_a_wired_graph() {
        assert_eq!(graph_problems(&minimal()), Vec::<String>::new());
    }

    #[test]
    fn reports_each_kind_of_bad_link() {
        let cases: [(&str, &str, Value, &str); 7] = [
            ("4", "model", json!(["99", 0]), "missing node 99"),
            ("5", "vae", json!(["1", 3]), "output 3 of 1"),
            (
                "4",
                "model",
                json!(["1", 1]),
                "wants MODEL but 1 (CheckpointLoaderSimple) output 1 is CLIP",
            ),
            (
                "6",
                "filename_prefix",
                json!(["1", 0]),
                "takes no link input 'filename_prefix'",
            ),
            // A prompt may come from a node that writes it, but must be text.
            (
                "2",
                "text",
                json!(["1", 0]),
                "2.text wants STRING but 1 (CheckpointLoaderSimple) output 0 is MODEL",
            ),
            ("4", "seed", json!([1, 2, 3]), "not a [node, slot] link"),
            (
                "5",
                "samples",
                json!("not a link"),
                "missing link input 'samples'",
            ),
        ];
        for (node, input, value, want) in cases {
            let mut g = minimal();
            set(&mut g, node, input, value);
            let problems = graph_problems(&g);
            assert!(
                problems.iter().any(|p| p.contains(want)),
                "{node}.{input}: want '{want}' in {problems:?}"
            );
        }
    }

    /// A Prompt Tools text graph: a Qwen3.5 file, an image, a system prompt text node,
    /// TextGenerateV2, PreviewAny.
    fn text_graph() -> Value {
        json!({
            "1": { "class_type": "CLIPLoader", "inputs": { "clip_name": "q.safetensors", "type": "stable_diffusion" } },
            "2": { "class_type": "LoadImage", "inputs": { "image": "in.png" } },
            "3": { "class_type": "TextGenerateV2", "inputs": {
                "clip": ["1", 0], "prompt": "describe", "images.image1": ["2", 0], "max_length": 8,
                "sampling_mode": "off", "thinking": false, "system_prompt": ["5", 0]
            } },
            "4": { "class_type": "PreviewAny", "inputs": { "source": ["3", 0] } },
            "5": { "class_type": "PrimitiveStringMultiline", "inputs": { "value": "rules" } }
        })
    }

    #[test]
    fn accepts_a_text_graph_with_or_without_its_optional_image_and_system_prompt() {
        assert_eq!(graph_problems(&text_graph()), Vec::<String>::new());
        let mut g = text_graph();
        g["3"]["inputs"]
            .as_object_mut()
            .unwrap()
            .remove("images.image1");
        g.as_object_mut().unwrap().remove("2");
        assert_eq!(graph_problems(&g), Vec::<String>::new());
        g["3"]["inputs"]
            .as_object_mut()
            .unwrap()
            .remove("system_prompt");
        g.as_object_mut().unwrap().remove("5");
        assert_eq!(graph_problems(&g), Vec::<String>::new());

        // The image must still be an IMAGE, the system prompt a STRING, and the CLIP is
        // required.
        let mut g = text_graph();
        set(&mut g, "3", "images.image1", json!(["1", 0]));
        assert!(
            graph_problems(&g)
                .iter()
                .any(|p| p
                    .contains("3.images.image1 wants IMAGE but 1 (CLIPLoader) output 0 is CLIP"))
        );
        let mut g = text_graph();
        set(&mut g, "3", "system_prompt", json!(["2", 0]));
        assert!(graph_problems(&g).iter().any(
            |p| p.contains("3.system_prompt wants STRING but 2 (LoadImage) output 0 is IMAGE")
        ));
        let mut g = text_graph();
        g["3"]["inputs"].as_object_mut().unwrap().remove("clip");
        assert!(graph_problems(&g)
            .iter()
            .any(|p| p.contains("missing link input 'clip'")));

        // The deprecated node's `image` input is not one TextGenerateV2 takes.
        let mut g = text_graph();
        set(&mut g, "3", "image", json!(["2", 0]));
        assert!(graph_problems(&g)
            .iter()
            .any(|p| p.contains("TextGenerateV2 takes no link input 'image'")));
    }

    #[test]
    fn text_generate_v2_has_the_model_state_output_and_input_of_comfy_v0_48() {
        // A second turn continues the first one's conversation through slot 2.
        let two_turns = || {
            let mut g = text_graph();
            g["6"] = json!({ "class_type": "TextGenerateV2", "inputs": {
                "clip": ["1", 0], "prompt": "and then?", "max_length": 8,
                "sampling_mode": "off", "model_state": ["3", 2]
            } });
            g["7"] = json!({ "class_type": "PreviewAny", "inputs": { "source": ["6", 0] } });
            g
        };
        assert_eq!(graph_problems(&two_turns()), Vec::<String>::new());

        // The state is not text, and there is no fourth output.
        let mut g = two_turns();
        set(&mut g, "6", "system_prompt", json!(["3", 2]));
        assert!(graph_problems(&g).iter().any(|p| p.contains(
            "6.system_prompt wants STRING but 3 (TextGenerateV2) output 2 is MODEL_STATE"
        )));
        let mut g = text_graph();
        set(&mut g, "4", "source", json!(["3", 3]));
        assert!(graph_problems(&g)
            .iter()
            .any(|p| p.contains("output 3 of 3 (TextGenerateV2), which has 3")));
    }

    #[test]
    fn reports_unknown_classes_dead_nodes_and_no_output() {
        let mut g = minimal();
        g["7"] = json!({ "class_type": "MysteryNode", "inputs": {} });
        g["8"] = json!({ "class_type": "VAELoader", "inputs": { "vae_name": "v" } });
        let problems = graph_problems(&g);
        assert!(problems
            .iter()
            .any(|p| p.contains("unknown class_type MysteryNode")));
        assert!(problems
            .iter()
            .any(|p| p.contains("node 8 never reaches an output node")));

        let mut g = minimal();
        g.as_object_mut().unwrap().remove("6");
        let problems = graph_problems(&g);
        assert!(
            problems.iter().any(|p| p.contains("no output node")),
            "{problems:?}"
        );
        assert_eq!(
            graph_problems(&json!({})),
            vec!["graph is not a non-empty object"]
        );
    }
}
