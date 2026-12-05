import { describe, expect, it } from "vitest"
import { classifyError, errorText, explainError } from "./explain-error"

/** A real ComfyUI traceback from a 1024px Flux job on an 8 GB card (paths shortened). */
const OOM_TRACEBACK = `Traceback (most recent call last):
  File "C:\\ComfyUI\\execution.py", line 327, in execute
    output_data, output_ui, has_subgraph = get_output_data(obj, input_data_all)
  File "C:\\ComfyUI\\comfy\\ldm\\modules\\attention.py", line 459, in attention_pytorch
    out = torch.nn.functional.scaled_dot_product_attention(q, k, v)
torch.OutOfMemoryError: CUDA out of memory. Tried to allocate 2.00 GiB. GPU 0 has a total capacity of 8.00 GiB of which 0 bytes is free.`

/** What the backend now sends for that failure (`comfy_error::execution_error_summary`). */
const OOM_SUMMARY =
  "ComfyUI failed in KSampler: torch.OutOfMemoryError: Allocation on device"

/** How the same failure was stored before: the whole socket event as escaped JSON. */
const OOM_OLD_JSON = `Comfy execution error: ${JSON.stringify({
  prompt_id: "6f1c",
  node_id: "13",
  node_type: "KSampler",
  exception_message:
    "Allocation on device \nThis error means you ran out of memory on your GPU.",
  exception_type: "torch.OutOfMemoryError",
  traceback: ['  File "execution.py", line 327, in execute\n'],
})}`

/** The host's message for a download that failed its pinned SHA-256 (`checksum_mismatch`). */
const CHECKSUM_MISMATCH_TEXT = `ae.safetensors doesn't match the file this app expects, so the download was deleted. The file has most likely changed at its source since this version of the app was made. Try again; if it fails the same way, update the app or report the problem. (checksum mismatch: expected SHA-256 ${"a".repeat(64)}, got ${"0f".repeat(32)})`

/** How older builds worded the same failure (still in download history). */
const CHECKSUM_MISMATCH_OLD = `flux1-dev.safetensors didn't match the file this app expects, so it was deleted (checksum mismatch: expected SHA-256 ${"a".repeat(64)}, got ${"b".repeat(64)}). Try again; if it keeps failing, the file has changed at its source.`

/** ComfyUI's `/prompt` reply for a workflow using a node that is not installed. */
const MISSING_NODE_JSON = `Comfy /prompt failed (400 Bad Request): ${JSON.stringify(
  {
    error: {
      type: "missing_node_type",
      message:
        "Node 'Ultimate SD Upscale' not found. The custom node may not be installed.",
      details: "Node ID '#21'",
      extra_info: { node_id: "21", class_type: "UltimateSDUpscale" },
    },
    node_errors: {},
  }
)}`

const MISSING_NODE_SUMMARY =
  "ComfyUI rejected the job: Node 'Ultimate SD Upscale' not found. The custom node may not be installed. (UltimateSDUpscale) (missing_node_type)"

/** The host's own check before it submits a graph (`generate::missing_nodes_error`). */
const NODES_NOT_LOADED =
  "ComfyUI has not loaded these nodes: UltimateSDUpscale (Ultimate SD Upscale), Foo. The custom node they come from is missing or failed to load when ComfyUI started; the ComfyUI log says why. Install it again, then try once more."

const MISSING_MODEL_SUMMARY =
  "ComfyUI rejected the job: UNETLoader unet_name 'flux1-dev.safetensors': model file not found (value_not_in_list)"

/** The old stored form of a missing checkpoint: ComfyUI's validation JSON, escaped. */
const MISSING_MODEL_OLD_JSON = `Comfy /prompt failed (400 Bad Request): ${JSON.stringify(
  {
    error: {
      type: "prompt_outputs_failed_validation",
      message: "Prompt outputs failed validation",
    },
    node_errors: {
      "4": {
        errors: [
          {
            type: "value_not_in_list",
            message: "Value not in list",
            details:
              "ckpt_name: 'sdxl/juggernaut.safetensors' not in ['a.safetensors']",
            extra_info: {
              input_name: "ckpt_name",
              received_value: "sdxl/juggernaut.safetensors",
            },
          },
        ],
        class_type: "CheckpointLoaderSimple",
      },
    },
  }
)}`

/**
 * A start that ComfyUI v0.40+ stopped because its assets database was locked: the host's
 * message with the log tail (ComfyUI's `stop_startup` lines; paths shortened).
 */
const ASSETS_LOCKED = `ComfyUI exited before becoming healthy on port 50123.

Log (C:/comfy/oga-comfyui.log):
Total VRAM 12282 MB, total RAM 32637 MB
ERROR ASSETS_STARTUP_FAILED: locked
The asset database 'C:\\comfy\\ComfyUI\\user\\comfyui.db' is locked by another program (database is locked).
Close any program that has it open, such as another ComfyUI or a database viewer, and start again.
Or give this ComfyUI its own database: --database-url sqlite:///path/to/another.db
Or start ComfyUI without the assets system: --disable-assets`

/** The same stop when the database file is damaged. */
const ASSETS_CORRUPT = `ComfyUI stopped unexpectedly (exit code 1).

Log (C:/comfy/oga-comfyui.log):
ASSETS_STARTUP_FAILED: corrupt
The asset database 'C:\\comfy\\ComfyUI\\user\\comfyui.db' is corrupt (file is not a database).
Move that file aside, or delete it, and start again: ComfyUI creates a new database and rebuilds the asset catalog by rescanning your files.
Or start ComfyUI without the assets system: --disable-assets`

/** Download errors as `download::http_status_error` writes them. */
const HF_401 =
  "download failed: HTTP 401 - gated Hugging Face model. Accept the license on the model page, then add your Hugging Face token in Settings and retry. URL: https://huggingface.co/black-forest-labs/FLUX.1-dev/resolve/main/flux1-dev.safetensors"
const CIVITAI_403 =
  "download failed: HTTP 403 - CivitAI API key required or invalid. Create an API key at civitai.com/user/account (API Keys section), add it in Settings, and retry. URL: https://civitai.com/api/download/models/1"
const HTTP_404 =
  "download failed: HTTP 404 Not Found (https://huggingface.co/org/repo/resolve/main/model.safetensors)"

describe("classifyError", () => {
  it("sorts out-of-memory in every form it arrives in", () => {
    expect(classifyError(OOM_TRACEBACK)).toBe("out-of-memory")
    expect(classifyError(OOM_SUMMARY)).toBe("out-of-memory")
    expect(classifyError(OOM_OLD_JSON)).toBe("out-of-memory")
    expect(
      classifyError(
        "ComfyUI failed in VAEDecode: RuntimeError: [enforce fail at alloc_cpu.cpp:114] data. DefaultCPUAllocator: not enough memory: you tried to allocate 9437184000 bytes."
      )
    ).toBe("out-of-memory")
  })

  it("sorts a missing custom node", () => {
    expect(classifyError(MISSING_NODE_JSON)).toBe("missing-node")
    expect(classifyError(MISSING_NODE_SUMMARY)).toBe("missing-node")
    // Older ComfyUI builds word it this way.
    expect(
      classifyError(
        "Cannot execute because node UltimateSDUpscale does not exist."
      )
    ).toBe("missing-node")
    expect(classifyError(NODES_NOT_LOADED)).toBe("missing-node")
  })

  it("sorts a missing model file", () => {
    expect(classifyError(MISSING_MODEL_SUMMARY)).toBe("missing-model")
    expect(classifyError(MISSING_MODEL_OLD_JSON)).toBe("missing-model")
    expect(classifyError("Blueprint models not installed (1/3)")).toBe(
      "missing-model"
    )
    expect(
      classifyError(
        "FileNotFoundError: [Errno 2] No such file or directory: 'models/loras/detail.safetensors'"
      )
    ).toBe("missing-model")
  })

  it("does not call a bad sampler setting a missing model", () => {
    expect(
      classifyError(
        "ComfyUI rejected the job: KSampler sampler_name 'foo': value not allowed (value_not_in_list)"
      )
    ).toBe("unknown")
  })

  it("sorts HTTP 401 / 403 / 404 and connection failures as network", () => {
    expect(classifyError(HF_401)).toBe("network")
    expect(classifyError(CIVITAI_403)).toBe("network")
    expect(classifyError(HTTP_404)).toBe("network")
    expect(classifyError("CivitAI API error HTTP 404 for model 123")).toBe(
      "network"
    )
    expect(
      classifyError(
        "error sending request for url (https://huggingface.co/api/models/x): client error (Connect): dns error: No such host is known. (os error 11001)"
      )
    ).toBe("network")
  })

  it("never blames the internet for our own ComfyUI on this PC", () => {
    expect(
      classifyError("Comfy /view failed for a_00001_.png: HTTP 404 Not Found")
    ).toBe("unknown")
    expect(classifyError("ComfyUI rejected the job (HTTP 500): <html>")).toBe(
      "unknown"
    )
    expect(
      classifyError(
        "error sending request for url (http://127.0.0.1:8190/prompt): connection refused"
      )
    ).toBe("unknown")
    // A Prompt Tools wait that ran out of time (`generate::wait_for_text`).
    expect(classifyError("timed out waiting for Comfy prompt 6f1c")).toBe(
      "unknown"
    )
  })

  it("sorts a failed checksum before anything its file name or hashes could look like", () => {
    expect(classifyError(CHECKSUM_MISMATCH_TEXT)).toBe("checksum-mismatch")
    expect(classifyError(CHECKSUM_MISMATCH_OLD)).toBe("checksum-mismatch")
  })

  it("sorts ComfyUI's assets database startup failure, whatever the database says", () => {
    expect(classifyError(ASSETS_LOCKED)).toBe("assets-database")
    expect(classifyError(ASSETS_CORRUPT)).toBe("assets-database")
    // "file is not a database" or a missing package must not read as a missing model.
    expect(
      classifyError(
        "ASSETS_STARTUP_FAILED: missing_packages\nThe assets system needs packages that could not be imported: blake3."
      )
    ).toBe("assets-database")
  })

  it("still calls a custom node download failure a network error", () => {
    // The link names the node's repo (ComfyUI-...), but the download is from the internet.
    expect(
      classifyError(
        "download failed: HTTP 404 Not Found (https://codeload.github.com/ssitu/ComfyUI_UltimateSDUpscale/zip/abc)"
      )
    ).toBe("network")
    expect(
      classifyError(
        "error sending request for url (https://codeload.github.com/1038lab/ComfyUI-QwenVL/zip/abc): dns error: No such host is known. (os error 11001)"
      )
    ).toBe("network")
  })
})

describe("explainError", () => {
  it("explains out-of-memory with a next step and keeps the raw text as detail", () => {
    const e = explainError(OOM_SUMMARY, "Generation failed")
    expect(e).toEqual({
      kind: "out-of-memory",
      title: "Your GPU ran out of memory",
      message:
        "The job needed more video memory than your graphics card had free.",
      action: expect.stringContaining("smaller image size"),
      detail: OOM_SUMMARY,
    })
    expect(
      explainError(
        "DefaultCPUAllocator: not enough memory: you tried to allocate 1 bytes"
      ).title
    ).toBe("Your computer ran out of memory")
  })

  it("names the missing node and the missing model file", () => {
    expect(explainError(MISSING_NODE_SUMMARY).message).toBe(
      "This job uses a ComfyUI extension (Ultimate SD Upscale) that is not installed."
    )
    expect(explainError(MISSING_NODE_JSON).message).toContain(
      "(Ultimate SD Upscale)"
    )
    expect(
      explainError(
        "Cannot execute because node UltimateSDUpscale does not exist."
      ).message
    ).toContain("(UltimateSDUpscale)")
    expect(explainError(NODES_NOT_LOADED).message).toBe(
      "This job uses a ComfyUI extension (UltimateSDUpscale) that is not installed."
    )
    expect(
      explainError("ComfyUI has not loaded these nodes: Foo. The custom node…")
        .message
    ).toContain("(Foo)")
    const model = explainError(MISSING_MODEL_SUMMARY)
    expect(model.title).toBe("A model file is missing")
    expect(model.message).toBe(
      "ComfyUI could not find the model file flux1-dev.safetensors."
    )
    expect(model.action).toContain("install its models")
    // A sub-folder path is cut to the file name.
    expect(explainError(MISSING_MODEL_OLD_JSON).message).toBe(
      "ComfyUI could not find the model file juggernaut.safetensors."
    )
    expect(explainError("Blueprint models not installed (1/3)").message).toBe(
      "A model this job needs is not installed."
    )
  })

  it("tells 401 / 403 / 404 apart and points at the right token", () => {
    const hf = explainError(HF_401)
    expect(hf.title).toBe("Download needs permission")
    expect(hf.message).toContain("HTTP 401")
    expect(hf.action).toContain("Hugging Face token in Settings")

    const civitai = explainError(CIVITAI_403)
    expect(civitai.title).toBe("Download needs permission")
    expect(civitai.message).toContain("HTTP 403")
    expect(civitai.action).toContain("CivitAI API key")

    expect(
      explainError(
        "download failed: HTTP 403 Forbidden (https://example.com/a.bin)"
      ).action
    ).toContain("allowed to download")

    const missing = explainError(HTTP_404)
    expect(missing.title).toBe("File not found online")
    expect(missing.message).toContain("HTTP 404")

    expect(
      explainError("download failed: HTTP 429 Too Many Requests (x)").title
    ).toBe("Too many downloads")
    expect(
      explainError("download failed: HTTP 503 Service Unavailable (x)").title
    ).toBe("The download site is having trouble")
    expect(explainError("server rejected resume: HTTP 416").title).toBe(
      "Download failed"
    )
    expect(
      explainError(
        "error sending request for url (https://civitai.com/api): operation timed out"
      ).title
    ).toBe("Network problem")
  })

  it("keeps unknown errors readable: no traceback, no JSON, no wall of text", () => {
    const traceback = explainError(
      `Traceback (most recent call last):\n  File "x.py", line 1, in <module>\nValueError: bad latent size`,
      "Generation failed"
    )
    expect(traceback).toMatchObject({
      kind: "unknown",
      title: "Generation failed",
      message: "ValueError: bad latent size",
      action: expect.stringContaining("Copy diagnostics"),
    })

    expect(
      explainError(
        `Comfy job failed: ${JSON.stringify([
          ["execution_start", { prompt_id: "p" }],
          [
            "execution_error",
            { exception_message: "Expected 4 channels\nmore", node_type: "X" },
          ],
        ])}`
      ).message
    ).toBe("Comfy job failed: Expected 4 channels")

    const long = explainError("word ".repeat(200))
    expect(long.message.length).toBeLessThanOrEqual(241)
    expect(long.message.endsWith("…")).toBe(true)

    expect(explainError("").message).toBe("No details were given.")
    expect(explainError("Folder not found: D:/models").message).toBe(
      "Folder not found: D:/models"
    )
  })

  it("says plainly that a file which failed its checksum changed at its source", () => {
    const e = explainError(CHECKSUM_MISMATCH_TEXT, "Download failed")
    expect(e).toEqual({
      kind: "checksum-mismatch",
      title: "The file online has changed",
      message:
        "ae.safetensors is not the file this app expects, so it was deleted. It has most likely been changed at its source since this version of the app was made.",
      action: expect.stringContaining("Try again"),
      detail: CHECKSUM_MISMATCH_TEXT,
    })
    // No hashes in what the user reads; they stay in the diagnostics.
    expect(`${e.title} ${e.message} ${e.action}`).not.toMatch(/[0-9a-f]{64}/)

    expect(explainError(CHECKSUM_MISMATCH_OLD).message).toMatch(
      /^flux1-dev\.safetensors is not the file/
    )
    // Wrapped by a step label, or with no file name: still the same plain message.
    expect(
      explainError(`Download step failed: ${CHECKSUM_MISMATCH_TEXT}`).message
    ).toMatch(/^ae\.safetensors is not/)
    expect(explainError("Checksum mismatch").message).toMatch(
      /^A downloaded file is not the file this app expects/
    )
  })

  it("says plainly why ComfyUI's file catalogue stopped it starting", () => {
    const locked = explainError(ASSETS_LOCKED, "ComfyUI didn't start")
    expect(locked).toEqual({
      kind: "assets-database",
      title: "ComfyUI couldn't open its file catalogue",
      message:
        "ComfyUI stopped because its catalogue of your model and image files would not open. Another program has the file open, often a ComfyUI that is still closing.",
      action: expect.stringContaining("reinstall ComfyUI in Settings"),
      detail: ASSETS_LOCKED,
    })
    // No command-line flags or database URLs in what the user reads.
    expect(`${locked.message} ${locked.action}`).not.toMatch(/--|sqlite/)

    expect(explainError(ASSETS_CORRUPT).message).toMatch(
      /damaged or from a newer ComfyUI\.$/
    )
    expect(explainError("ASSETS_STARTUP_FAILED: other").message).toMatch(
      /The file is user\/comfyui\.db in the ComfyUI folder\.$/
    )
  })

  it("caps the detail kept for diagnostics", () => {
    expect(explainError("x".repeat(10_000)).detail.length).toBeLessThan(4100)
  })

  it("says plainly when an Official Blueprint refused a prompt or blocked a result", () => {
    // The host's own words (`safety::prompt_filter`, `safety::image_check`).
    const prompt =
      "This prompt can't be used: it pairs words about children with sexual words, which Official Blueprints don't allow."
    const image =
      "This result was blocked: explicit images made from a photo aren't allowed with this model."

    const refused = explainError(prompt, "Generation failed")
    expect(refused.kind).toBe("refused")
    expect(refused.title).toBe("Prompt refused")
    expect(refused.message).toBe(prompt)
    expect(refused.action).toBe("Change the prompt, then try again.")

    const blocked = explainError(image, "Generation failed")
    expect(blocked.kind).toBe("refused")
    expect(blocked.title).toBe("Result blocked")
    expect(blocked.message).toBe(image)
    expect(blocked.action).toMatch(/^Nothing was saved\./)
    // Not a bug to report.
    expect(blocked.action).not.toMatch(/report/i)
  })
})

describe("errorText", () => {
  it("reads errors, strings, objects and nothing", () => {
    expect(errorText(new Error("boom"))).toBe("boom")
    expect(errorText("plain")).toBe("plain")
    expect(errorText({ code: 1 })).toBe('{"code":1}')
    expect(errorText(null)).toBe("")
    expect(errorText(42)).toBe("42")
  })
})
