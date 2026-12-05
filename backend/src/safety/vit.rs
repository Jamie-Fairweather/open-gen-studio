//! A Vision Transformer (ViT) image classifier, run on the CPU in plain Rust: the image check
//! ([`super::image_check`]) runs Falconsai's `nsfw_image_detection` through it.
//!
//! It is the Hugging Face `ViTForImageClassification` forward pass, read straight from the
//! model's `model.safetensors`:
//!
//! 1. The picture is resized to `image_size` square (bilinear), scaled to 0..1 and
//!    normalised with mean 0.5 and std 0.5, as the model's `preprocessor_config.json` says.
//! 2. It is cut into `patch` × `patch` squares, each projected to `hidden` numbers (the
//!    patch convolution, done as one matrix product). A class token goes in front and the
//!    position embeddings are added.
//! 3. `layers` pre-norm encoder layers: layer norm, multi-head self-attention, residual add,
//!    layer norm, a GELU MLP, residual add.
//! 4. A final layer norm, then the classifier reads the class token.
//!
//! Matrix products go through `matrixmultiply`; everything else is a short loop.

use image::imageops::FilterType;
use serde_json::Value;
use std::collections::HashMap;
use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

/// The shape of a ViT classifier.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct VitConfig {
    /// Side of the square picture the model reads, in pixels.
    pub(crate) image_size: usize,
    /// Side of one patch, in pixels.
    pub(crate) patch: usize,
    /// Width of each token.
    pub(crate) hidden: usize,
    /// Attention heads per layer (`hidden` must divide by it).
    pub(crate) heads: usize,
    /// Encoder layers.
    pub(crate) layers: usize,
    /// Width of each layer's MLP.
    pub(crate) mlp: usize,
    /// Classes the classifier scores.
    pub(crate) labels: usize,
    /// Layer norm epsilon.
    pub(crate) eps: f32,
}

impl VitConfig {
    /// Patches along one side.
    fn grid(&self) -> usize {
        self.image_size / self.patch
    }

    /// Tokens: one per patch, plus the class token.
    fn tokens(&self) -> usize {
        self.grid() * self.grid() + 1
    }

    /// Numbers in one patch (3 colour channels).
    fn patch_len(&self) -> usize {
        3 * self.patch * self.patch
    }
}

/// One encoder layer's weights. Linear weights are `[out, in]`, as PyTorch stores them.
struct Layer {
    ln1_w: Vec<f32>,
    ln1_b: Vec<f32>,
    q_w: Vec<f32>,
    q_b: Vec<f32>,
    k_w: Vec<f32>,
    k_b: Vec<f32>,
    v_w: Vec<f32>,
    v_b: Vec<f32>,
    o_w: Vec<f32>,
    o_b: Vec<f32>,
    ln2_w: Vec<f32>,
    ln2_b: Vec<f32>,
    up_w: Vec<f32>,
    up_b: Vec<f32>,
    down_w: Vec<f32>,
    down_b: Vec<f32>,
}

/// A loaded ViT classifier.
pub(crate) struct Vit {
    cfg: VitConfig,
    patch_w: Vec<f32>,
    patch_b: Vec<f32>,
    cls: Vec<f32>,
    pos: Vec<f32>,
    layers: Vec<Layer>,
    ln_w: Vec<f32>,
    ln_b: Vec<f32>,
    head_w: Vec<f32>,
    head_b: Vec<f32>,
}

impl Vit {
    /// Load a Hugging Face `ViTForImageClassification` of shape `cfg` from its
    /// `model.safetensors` (float32 weights).
    ///
    /// # Errors
    /// The file can't be read, isn't safetensors, or lacks a weight of the expected shape.
    pub(crate) fn load(path: &Path, cfg: VitConfig) -> Result<Self, String> {
        let mut file = Safetensors::open(path)?;
        let (h, m) = (cfg.hidden, cfg.mlp);
        let mut layers = Vec::with_capacity(cfg.layers);
        for i in 0..cfg.layers {
            let p = format!("vit.encoder.layer.{i}");
            let mut get = |name: &str, shape: &[usize]| file.f32s(&format!("{p}.{name}"), shape);
            layers.push(Layer {
                ln1_w: get("layernorm_before.weight", &[h])?,
                ln1_b: get("layernorm_before.bias", &[h])?,
                q_w: get("attention.attention.query.weight", &[h, h])?,
                q_b: get("attention.attention.query.bias", &[h])?,
                k_w: get("attention.attention.key.weight", &[h, h])?,
                k_b: get("attention.attention.key.bias", &[h])?,
                v_w: get("attention.attention.value.weight", &[h, h])?,
                v_b: get("attention.attention.value.bias", &[h])?,
                o_w: get("attention.output.dense.weight", &[h, h])?,
                o_b: get("attention.output.dense.bias", &[h])?,
                ln2_w: get("layernorm_after.weight", &[h])?,
                ln2_b: get("layernorm_after.bias", &[h])?,
                up_w: get("intermediate.dense.weight", &[m, h])?,
                up_b: get("intermediate.dense.bias", &[m])?,
                down_w: get("output.dense.weight", &[h, m])?,
                down_b: get("output.dense.bias", &[h])?,
            });
        }
        Ok(Self {
            cfg,
            patch_w: file.f32s(
                "vit.embeddings.patch_embeddings.projection.weight",
                &[h, 3, cfg.patch, cfg.patch],
            )?,
            patch_b: file.f32s("vit.embeddings.patch_embeddings.projection.bias", &[h])?,
            cls: file.f32s("vit.embeddings.cls_token", &[1, 1, h])?,
            pos: file.f32s("vit.embeddings.position_embeddings", &[1, cfg.tokens(), h])?,
            layers,
            ln_w: file.f32s("vit.layernorm.weight", &[h])?,
            ln_b: file.f32s("vit.layernorm.bias", &[h])?,
            head_w: file.f32s("classifier.weight", &[cfg.labels, h])?,
            head_b: file.f32s("classifier.bias", &[cfg.labels])?,
        })
    }

    /// Class probabilities for an encoded picture (PNG, JPEG or WebP).
    ///
    /// # Errors
    /// The bytes are not a picture the app can read.
    pub(crate) fn classify(&self, image_bytes: &[u8]) -> Result<Vec<f32>, String> {
        let pixels = preprocess(image_bytes, self.cfg.image_size)?;
        Ok(softmax_vec(&self.logits(&pixels)))
    }

    /// The classifier's raw scores for `pixels`: channel-first, `3 × size × size`, already
    /// normalised (see [`preprocess`]).
    pub(crate) fn logits(&self, pixels: &[f32]) -> Vec<f32> {
        let cfg = self.cfg;
        let (h, t, heads) = (cfg.hidden, cfg.tokens(), cfg.heads);
        let head_dim = h / heads;

        // Embeddings: class token, then each patch projected, plus positions.
        let patches = patchify(pixels, cfg);
        let mut x = vec![0.0f32; t * h];
        x[..h].copy_from_slice(&self.cls);
        linear(
            &patches,
            t - 1,
            cfg.patch_len(),
            &self.patch_w,
            &self.patch_b,
            h,
            &mut x[h..],
        );
        for (v, p) in x.iter_mut().zip(&self.pos) {
            *v += p;
        }

        let mut normed = vec![0.0f32; t * h];
        let (mut q, mut k, mut v) = (vec![0.0; t * h], vec![0.0; t * h], vec![0.0; t * h]);
        let mut context = vec![0.0f32; t * h];
        let mut scores = vec![0.0f32; t * t];
        let mut attended = vec![0.0f32; t * h];
        let mut up = vec![0.0f32; t * cfg.mlp];
        let mut down = vec![0.0f32; t * h];
        let scale = 1.0 / (head_dim as f32).sqrt();

        for layer in &self.layers {
            layer_norm(&x, h, &layer.ln1_w, &layer.ln1_b, cfg.eps, &mut normed);
            linear(&normed, t, h, &layer.q_w, &layer.q_b, h, &mut q);
            linear(&normed, t, h, &layer.k_w, &layer.k_b, h, &mut k);
            linear(&normed, t, h, &layer.v_w, &layer.v_b, h, &mut v);
            for head in 0..heads {
                let at = head * head_dim;
                // scores = scale · Q_h · K_hᵀ, read in place from the [t, h] rows.
                gemm(
                    (t, head_dim, t),
                    scale,
                    (&q[at..], h, 1),
                    (&k[at..], 1, h),
                    (&mut scores, t, 1),
                );
                for row in scores.chunks_exact_mut(t) {
                    softmax_in_place(row);
                }
                // context_h = scores · V_h, written into this head's columns.
                gemm(
                    (t, t, head_dim),
                    1.0,
                    (&scores, t, 1),
                    (&v[at..], h, 1),
                    (&mut context[at..], h, 1),
                );
            }
            linear(&context, t, h, &layer.o_w, &layer.o_b, h, &mut attended);
            for (a, b) in x.iter_mut().zip(&attended) {
                *a += b;
            }

            layer_norm(&x, h, &layer.ln2_w, &layer.ln2_b, cfg.eps, &mut normed);
            linear(&normed, t, h, &layer.up_w, &layer.up_b, cfg.mlp, &mut up);
            for u in &mut up {
                *u = gelu(*u);
            }
            linear(&up, t, cfg.mlp, &layer.down_w, &layer.down_b, h, &mut down);
            for (a, b) in x.iter_mut().zip(&down) {
                *a += b;
            }
        }

        // Only the class token is classified, so only its row needs the final norm.
        let mut cls = vec![0.0f32; h];
        layer_norm(&x[..h], h, &self.ln_w, &self.ln_b, cfg.eps, &mut cls);
        let mut logits = vec![0.0f32; cfg.labels];
        linear(
            &cls,
            1,
            h,
            &self.head_w,
            &self.head_b,
            cfg.labels,
            &mut logits,
        );
        logits
    }
}

/// Decode `bytes`, resize to `size` square (bilinear, like the model's PIL preprocessing)
/// and normalise to channel-first `(x / 255 − 0.5) / 0.5`.
///
/// # Errors
/// The bytes are not a picture the app can read.
pub(crate) fn preprocess(bytes: &[u8], size: usize) -> Result<Vec<f32>, String> {
    let picture = image::load_from_memory(bytes)
        .map_err(|e| format!("the image could not be read: {e}"))?
        .to_rgb8();
    let side = size as u32;
    let resized = image::imageops::resize(&picture, side, side, FilterType::Triangle);
    let mut out = vec![0.0f32; 3 * size * size];
    for (i, pixel) in resized.pixels().enumerate() {
        for c in 0..3 {
            out[c * size * size + i] = (f32::from(pixel[c]) / 255.0 - 0.5) / 0.5;
        }
    }
    Ok(out)
}

/// Cut channel-first `pixels` into rows of one patch each, in reading order, every row laid
/// out `[channel][y][x]` like the patch convolution's weights.
fn patchify(pixels: &[f32], cfg: VitConfig) -> Vec<f32> {
    let (size, p, grid) = (cfg.image_size, cfg.patch, cfg.grid());
    let mut out = Vec::with_capacity(grid * grid * cfg.patch_len());
    for py in 0..grid {
        for px in 0..grid {
            for c in 0..3 {
                for y in 0..p {
                    let start = c * size * size + (py * p + y) * size + px * p;
                    out.extend_from_slice(&pixels[start..start + p]);
                }
            }
        }
    }
    out
}

/// `out[rows, outs] = x[rows, ins] · wᵀ + b`, with `w` stored `[outs, ins]`.
fn linear(x: &[f32], rows: usize, ins: usize, w: &[f32], b: &[f32], outs: usize, out: &mut [f32]) {
    gemm(
        (rows, ins, outs),
        1.0,
        (x, ins, 1),
        (w, 1, ins),
        (out, outs, 1),
    );
    for row in out[..rows * outs].chunks_exact_mut(outs) {
        for (v, bias) in row.iter_mut().zip(b) {
            *v += bias;
        }
    }
}

/// `c = alpha · a · b` for an `m × k` `a` and a `k × n` `b`, each given as a slice with its
/// row and column strides. Panics when a stride would reach past its slice.
fn gemm(
    (m, k, n): (usize, usize, usize),
    alpha: f32,
    (a, rsa, csa): (&[f32], usize, usize),
    (b, rsb, csb): (&[f32], usize, usize),
    (c, rsc, csc): (&mut [f32], usize, usize),
) {
    if m == 0 || n == 0 {
        return;
    }
    let last = |rows: usize, cols: usize, rs: usize, cs: usize| (rows - 1) * rs + (cols - 1) * cs;
    if k > 0 {
        assert!(last(m, k, rsa, csa) < a.len(), "gemm: a is too short");
        assert!(last(k, n, rsb, csb) < b.len(), "gemm: b is too short");
    }
    assert!(last(m, n, rsc, csc) < c.len(), "gemm: c is too short");
    // SAFETY: the asserts above keep every element sgemm reads (a, b) or writes (c) inside
    // its slice, `c` is borrowed mutably so nothing else aliases it, and the strides of `c`
    // are non-zero by construction (callers pass a row length and 1).
    unsafe {
        matrixmultiply::sgemm(
            m,
            k,
            n,
            alpha,
            a.as_ptr(),
            rsa as isize,
            csa as isize,
            b.as_ptr(),
            rsb as isize,
            csb as isize,
            0.0,
            c.as_mut_ptr(),
            rsc as isize,
            csc as isize,
        );
    }
}

/// Normalise each `width`-long row of `x` to mean 0 and variance 1, then scale by `w` and
/// shift by `b`.
fn layer_norm(x: &[f32], width: usize, w: &[f32], b: &[f32], eps: f32, out: &mut [f32]) {
    for (row, out) in x.chunks_exact(width).zip(out.chunks_exact_mut(width)) {
        let mean = row.iter().sum::<f32>() / width as f32;
        let var = row.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>() / width as f32;
        let inv = 1.0 / (var + eps).sqrt();
        for (i, o) in out.iter_mut().enumerate() {
            *o = (row[i] - mean) * inv * w[i] + b[i];
        }
    }
}

/// Softmax of `row`, in place.
fn softmax_in_place(row: &mut [f32]) {
    let max = row.iter().copied().fold(f32::NEG_INFINITY, f32::max);
    let mut sum = 0.0;
    for v in row.iter_mut() {
        *v = (*v - max).exp();
        sum += *v;
    }
    for v in row.iter_mut() {
        *v /= sum;
    }
}

/// Softmax of `logits` as a new list.
fn softmax_vec(logits: &[f32]) -> Vec<f32> {
    let mut out = logits.to_vec();
    softmax_in_place(&mut out);
    out
}

/// GELU, the exact (erf) form PyTorch's `nn.GELU()` and the model's `"gelu"` use.
fn gelu(x: f32) -> f32 {
    0.5 * x * (1.0 + erf(x / std::f32::consts::SQRT_2))
}

/// The error function, to within about 1.5e-7 (Abramowitz and Stegun 7.1.26).
fn erf(x: f32) -> f32 {
    let x = f64::from(x);
    let t = 1.0 / (1.0 + 0.327_591_1 * x.abs());
    let poly = t
        * (0.254_829_592
            + t * (-0.284_496_736
                + t * (1.421_413_741 + t * (-1.453_152_027 + t * 1.061_405_429))));
    let y = 1.0 - poly * (-x * x).exp();
    (if x < 0.0 { -y } else { y }) as f32
}

/// A `.safetensors` file open for reading single tensors.
struct Safetensors {
    file: File,
    /// Where the tensor data starts in the file.
    data_start: u64,
    /// Each tensor's dtype, shape and byte range within the data.
    tensors: HashMap<String, (String, Vec<usize>, u64, u64)>,
}

/// Largest header read: real headers are a few kB to a few MB.
const MAX_HEADER: u64 = 64 * 1024 * 1024;

impl Safetensors {
    /// Open `path` and read its header.
    fn open(path: &Path) -> Result<Self, String> {
        let mut file =
            File::open(path).map_err(|e| format!("could not open {}: {e}", path.display()))?;
        let mut len = [0u8; 8];
        file.read_exact(&mut len)
            .map_err(|e| format!("{} is not a safetensors file: {e}", path.display()))?;
        let len = u64::from_le_bytes(len);
        if len == 0 || len > MAX_HEADER {
            return Err(format!("{} is not a safetensors file", path.display()));
        }
        let mut header = vec![0u8; len as usize];
        file.read_exact(&mut header)
            .map_err(|e| format!("{} is cut short: {e}", path.display()))?;
        let header: HashMap<String, Value> = serde_json::from_slice(&header)
            .map_err(|e| format!("{} has an unreadable header: {e}", path.display()))?;
        let mut tensors = HashMap::new();
        for (name, info) in header {
            if name == "__metadata__" {
                continue;
            }
            let dtype = info["dtype"].as_str().unwrap_or_default().to_string();
            let shape = info["shape"]
                .as_array()
                .map(|dims| {
                    dims.iter()
                        .map(|d| d.as_u64().unwrap_or(0) as usize)
                        .collect()
                })
                .unwrap_or_default();
            let (Some(start), Some(end)) = (
                info["data_offsets"][0].as_u64(),
                info["data_offsets"][1].as_u64(),
            ) else {
                return Err(format!("tensor {name} has no data offsets"));
            };
            tensors.insert(name, (dtype, shape, start, end));
        }
        Ok(Self {
            file,
            data_start: 8 + len,
            tensors,
        })
    }

    /// The float32 tensor `name`, which must have shape `shape`.
    fn f32s(&mut self, name: &str, shape: &[usize]) -> Result<Vec<f32>, String> {
        let (dtype, found, start, end) = self
            .tensors
            .get(name)
            .ok_or_else(|| format!("the model has no weight {name}"))?;
        if dtype != "F32" {
            return Err(format!("weight {name} is {dtype}, not F32"));
        }
        if found != shape {
            return Err(format!("weight {name} has shape {found:?}, not {shape:?}"));
        }
        let count: usize = shape.iter().product();
        if end.checked_sub(*start) != Some(count as u64 * 4) {
            return Err(format!("weight {name} has the wrong length"));
        }
        let mut bytes = vec![0u8; count * 4];
        self.file
            .seek(SeekFrom::Start(self.data_start + start))
            .and_then(|_| self.file.read_exact(&mut bytes))
            .map_err(|e| format!("could not read weight {name}: {e}"))?;
        Ok(bytes
            .as_chunks::<4>()
            .0
            .iter()
            .map(|&b| f32::from_le_bytes(b))
            .collect())
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use std::io::Write;
    use std::path::PathBuf;

    /// A tiny ViT: 8×8 pictures, 4×4 patches (4 patches + the class token), width 8.
    pub(crate) const TINY: VitConfig = VitConfig {
        image_size: 8,
        patch: 4,
        hidden: 8,
        heads: 2,
        layers: 2,
        mlp: 12,
        labels: 2,
        eps: 1e-12,
    };

    /// Deterministic small numbers, different for each `seed`.
    fn numbers(seed: u64, count: usize) -> Vec<f32> {
        let mut state = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
        (0..count)
            .map(|_| {
                state = state
                    .wrapping_mul(6_364_136_223_846_793_005)
                    .wrapping_add(1_442_695_040_888_963_407);
                ((state >> 40) as f32 / (1u64 << 24) as f32 - 0.5) * 0.6
            })
            .collect()
    }

    /// Every weight of a [`TINY`]-shaped model, with made-up values.
    fn tiny_weights(cfg: VitConfig) -> Vec<(String, Vec<usize>, Vec<f32>)> {
        let (h, m) = (cfg.hidden, cfg.mlp);
        let mut out = Vec::new();
        let mut seed = 0;
        let mut add = |name: String, shape: Vec<usize>| {
            seed += 1;
            let count = shape.iter().product();
            out.push((name, shape, numbers(seed, count)));
        };
        add(
            "vit.embeddings.patch_embeddings.projection.weight".into(),
            vec![h, 3, cfg.patch, cfg.patch],
        );
        add(
            "vit.embeddings.patch_embeddings.projection.bias".into(),
            vec![h],
        );
        add("vit.embeddings.cls_token".into(), vec![1, 1, h]);
        add(
            "vit.embeddings.position_embeddings".into(),
            vec![1, cfg.tokens(), h],
        );
        for i in 0..cfg.layers {
            let p = format!("vit.encoder.layer.{i}");
            for (name, shape) in [
                ("layernorm_before.weight", vec![h]),
                ("layernorm_before.bias", vec![h]),
                ("attention.attention.query.weight", vec![h, h]),
                ("attention.attention.query.bias", vec![h]),
                ("attention.attention.key.weight", vec![h, h]),
                ("attention.attention.key.bias", vec![h]),
                ("attention.attention.value.weight", vec![h, h]),
                ("attention.attention.value.bias", vec![h]),
                ("attention.output.dense.weight", vec![h, h]),
                ("attention.output.dense.bias", vec![h]),
                ("layernorm_after.weight", vec![h]),
                ("layernorm_after.bias", vec![h]),
                ("intermediate.dense.weight", vec![m, h]),
                ("intermediate.dense.bias", vec![m]),
                ("output.dense.weight", vec![h, m]),
                ("output.dense.bias", vec![h]),
            ] {
                add(format!("{p}.{name}"), shape);
            }
        }
        add("vit.layernorm.weight".into(), vec![h]);
        add("vit.layernorm.bias".into(), vec![h]);
        add("classifier.weight".into(), vec![cfg.labels, h]);
        add("classifier.bias".into(), vec![cfg.labels]);
        out
    }

    /// Write `tensors` as a `.safetensors` file at `path`.
    fn write_safetensors(path: &Path, tensors: &[(String, Vec<usize>, Vec<f32>)]) {
        let mut header = serde_json::Map::new();
        header.insert("__metadata__".into(), serde_json::json!({ "format": "pt" }));
        let mut data = Vec::new();
        for (name, shape, values) in tensors {
            let start = data.len();
            for v in values {
                data.extend_from_slice(&v.to_le_bytes());
            }
            header.insert(
                name.clone(),
                serde_json::json!({ "dtype": "F32", "shape": shape, "data_offsets": [start, data.len()] }),
            );
        }
        let header = serde_json::to_vec(&header).unwrap();
        let mut file = File::create(path).unwrap();
        file.write_all(&(header.len() as u64).to_le_bytes())
            .unwrap();
        file.write_all(&header).unwrap();
        file.write_all(&data).unwrap();
    }

    fn temp_file(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ogs-vit-{}", uuid::Uuid::new_v4().simple()));
        std::fs::create_dir_all(&dir).unwrap();
        dir.join(name)
    }

    /// A [`TINY`] model with made-up weights, saved to disk and loaded back.
    pub(crate) fn tiny_model_file() -> PathBuf {
        let path = temp_file("model.safetensors");
        write_safetensors(&path, &tiny_weights(TINY));
        path
    }

    /// The same forward pass written the slow, obvious way: plain loops, one token at a
    /// time, the patch convolution as a convolution. [`Vit::logits`] must agree with it.
    fn reference_logits(
        weights: &[(String, Vec<usize>, Vec<f32>)],
        cfg: VitConfig,
        pixels: &[f32],
    ) -> Vec<f32> {
        let w =
            |name: &str| -> &Vec<f32> { &weights.iter().find(|(n, _, _)| n == name).unwrap().2 };
        let (h, size, p, grid) = (cfg.hidden, cfg.image_size, cfg.patch, cfg.grid());
        let dense = |x: &[f32], wt: &[f32], b: &[f32], outs: usize| -> Vec<f32> {
            (0..outs)
                .map(|o| {
                    b[o] + x
                        .iter()
                        .enumerate()
                        .map(|(i, v)| v * wt[o * x.len() + i])
                        .sum::<f32>()
                })
                .collect()
        };
        let norm = |x: &[f32], g: &[f32], b: &[f32]| -> Vec<f32> {
            let mean = x.iter().sum::<f32>() / x.len() as f32;
            let var = x.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / x.len() as f32;
            x.iter()
                .enumerate()
                .map(|(i, v)| (v - mean) / (var + cfg.eps).sqrt() * g[i] + b[i])
                .collect()
        };
        let conv_w = w("vit.embeddings.patch_embeddings.projection.weight");
        let conv_b = w("vit.embeddings.patch_embeddings.projection.bias");
        let mut tokens: Vec<Vec<f32>> = vec![w("vit.embeddings.cls_token").clone()];
        for py in 0..grid {
            for px in 0..grid {
                let mut token = conv_b.clone();
                for (o, t) in token.iter_mut().enumerate() {
                    for c in 0..3 {
                        for y in 0..p {
                            for x in 0..p {
                                let pixel =
                                    pixels[c * size * size + (py * p + y) * size + px * p + x];
                                *t += pixel * conv_w[((o * 3 + c) * p + y) * p + x];
                            }
                        }
                    }
                }
                tokens.push(token);
            }
        }
        let pos = w("vit.embeddings.position_embeddings");
        for (i, token) in tokens.iter_mut().enumerate() {
            for (j, v) in token.iter_mut().enumerate() {
                *v += pos[i * h + j];
            }
        }
        let head_dim = h / cfg.heads;
        for l in 0..cfg.layers {
            let n = |s: &str| format!("vit.encoder.layer.{l}.{s}");
            let normed: Vec<Vec<f32>> = tokens
                .iter()
                .map(|t| {
                    norm(
                        t,
                        w(&n("layernorm_before.weight")),
                        w(&n("layernorm_before.bias")),
                    )
                })
                .collect();
            let proj = |which: &str| -> Vec<Vec<f32>> {
                normed
                    .iter()
                    .map(|t| {
                        dense(
                            t,
                            w(&n(&format!("attention.attention.{which}.weight"))),
                            w(&n(&format!("attention.attention.{which}.bias"))),
                            h,
                        )
                    })
                    .collect()
            };
            let (q, k, v) = (proj("query"), proj("key"), proj("value"));
            let mut context = vec![vec![0.0f32; h]; tokens.len()];
            for head in 0..cfg.heads {
                let r = head * head_dim..(head + 1) * head_dim;
                for i in 0..tokens.len() {
                    let mut s: Vec<f32> = (0..tokens.len())
                        .map(|j| {
                            q[i][r.clone()]
                                .iter()
                                .zip(&k[j][r.clone()])
                                .map(|(a, b)| a * b)
                                .sum::<f32>()
                                / (head_dim as f32).sqrt()
                        })
                        .collect();
                    let max = s.iter().copied().fold(f32::MIN, f32::max);
                    let total: f32 = s.iter().map(|x| (x - max).exp()).sum();
                    for x in &mut s {
                        *x = (*x - max).exp() / total;
                    }
                    for d in r.clone() {
                        context[i][d] = (0..tokens.len()).map(|j| s[j] * v[j][d]).sum();
                    }
                }
            }
            for (i, token) in tokens.iter_mut().enumerate() {
                let out = dense(
                    &context[i],
                    w(&n("attention.output.dense.weight")),
                    w(&n("attention.output.dense.bias")),
                    h,
                );
                for (a, b) in token.iter_mut().zip(out) {
                    *a += b;
                }
                let normed = norm(
                    token,
                    w(&n("layernorm_after.weight")),
                    w(&n("layernorm_after.bias")),
                );
                let up: Vec<f32> = dense(
                    &normed,
                    w(&n("intermediate.dense.weight")),
                    w(&n("intermediate.dense.bias")),
                    cfg.mlp,
                )
                .into_iter()
                .map(gelu)
                .collect();
                let down = dense(
                    &up,
                    w(&n("output.dense.weight")),
                    w(&n("output.dense.bias")),
                    h,
                );
                for (a, b) in token.iter_mut().zip(down) {
                    *a += b;
                }
            }
        }
        let cls = norm(
            &tokens[0],
            w("vit.layernorm.weight"),
            w("vit.layernorm.bias"),
        );
        dense(
            &cls,
            w("classifier.weight"),
            w("classifier.bias"),
            cfg.labels,
        )
    }

    #[test]
    fn the_fast_forward_pass_matches_the_obvious_one() {
        let weights = tiny_weights(TINY);
        let path = temp_file("model.safetensors");
        write_safetensors(&path, &weights);
        let model = Vit::load(&path, TINY).unwrap();
        for seed in [7, 8, 9] {
            let pixels = numbers(seed, 3 * TINY.image_size * TINY.image_size);
            let fast = model.logits(&pixels);
            let slow = reference_logits(&weights, TINY, &pixels);
            assert_eq!(fast.len(), 2);
            for (a, b) in fast.iter().zip(&slow) {
                assert!((a - b).abs() < 1e-4, "{fast:?} vs {slow:?}");
            }
        }
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn a_picture_is_classified_into_probabilities() {
        let model = Vit::load(&tiny_model_file(), TINY).unwrap();
        let mut png = Vec::new();
        image::RgbImage::from_fn(32, 20, |x, y| image::Rgb([x as u8 * 8, y as u8 * 12, 90]))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let probs = model.classify(&png).unwrap();
        assert_eq!(probs.len(), 2);
        assert!((probs.iter().sum::<f32>() - 1.0).abs() < 1e-5);
        assert!(model.classify(b"not a picture").is_err());
    }

    #[test]
    fn a_model_with_a_missing_or_misshapen_weight_is_refused() {
        let mut weights = tiny_weights(TINY);
        let path = temp_file("model.safetensors");
        weights.retain(|(name, _, _)| name != "classifier.bias");
        write_safetensors(&path, &weights);
        let err = Vit::load(&path, TINY).err().unwrap();
        assert!(err.contains("classifier.bias"), "{err}");

        let mut weights = tiny_weights(TINY);
        weights[0].1 = vec![TINY.hidden, 3, 2, 8];
        write_safetensors(&path, &weights);
        let err = Vit::load(&path, TINY).err().unwrap();
        assert!(err.contains("shape"), "{err}");

        std::fs::write(&path, b"short").unwrap();
        assert!(Vit::load(&path, TINY).is_err());
        let _ = std::fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn preprocessing_scales_to_minus_one_to_one_channel_first() {
        let mut png = Vec::new();
        image::RgbImage::from_pixel(16, 16, image::Rgb([255, 0, 128]))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let pixels = preprocess(&png, 4).unwrap();
        assert_eq!(pixels.len(), 3 * 16);
        assert!(pixels[..16].iter().all(|v| (v - 1.0).abs() < 1e-6));
        assert!(pixels[16..32].iter().all(|v| (v + 1.0).abs() < 1e-6));
        assert!(pixels[32..].iter().all(|v| v.abs() < 0.01));
    }

    #[test]
    fn erf_and_gelu_match_known_values() {
        for (x, want) in [
            (0.0, 0.0),
            (0.5, 0.520_499_9),
            (1.0, 0.842_700_8),
            (-2.0, -0.995_322_3),
        ] {
            assert!((erf(x) - want).abs() < 1e-6, "erf({x})");
        }
        assert!((gelu(1.0) - 0.841_344_7).abs() < 1e-6);
        assert!(gelu(-10.0).abs() < 1e-6);
    }

    /// The real model on a real picture, for a manual check with the downloaded weights:
    /// `OGS_NSFW_MODEL=<model.safetensors> OGS_NSFW_IMAGE=<picture> cargo test -- --ignored`.
    #[test]
    #[ignore = "needs the 343 MB model on disk"]
    fn the_real_model_scores_a_picture() {
        let (Ok(model), Ok(image)) = (
            std::env::var("OGS_NSFW_MODEL"),
            std::env::var("OGS_NSFW_IMAGE"),
        ) else {
            return;
        };
        let model = Vit::load(Path::new(&model), super::super::image_check::FALCONSAI).unwrap();
        let started = std::time::Instant::now();
        let probs = model.classify(&std::fs::read(image).unwrap()).unwrap();
        println!(
            "normal {:.6} nsfw {:.6} in {:?}",
            probs[0],
            probs[1],
            started.elapsed()
        );
    }
}
