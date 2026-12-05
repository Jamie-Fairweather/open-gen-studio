/**
 * Sort host and ComfyUI error text into known kinds and say each one in plain words with a
 * next step. The backend already cuts ComfyUI payloads down to one line that keeps
 * ComfyUI's own wording (`OutOfMemoryError`, `missing_node_type`, `value_not_in_list`); the
 * full payload stays in the app log. Older job errors in History may still hold the raw
 * JSON, so the patterns match ComfyUI's wording wherever it appears in the text.
 */

/** Known kinds of host / ComfyUI failure. Anything not recognised is `unknown`. */
export type ErrorKind =
  | "out-of-memory"
  | "missing-model"
  | "missing-node"
  | "network"
  | "checksum-mismatch"
  | "assets-database"
  | "refused"
  | "unknown"

/**
 * One failure as the user sees it: a title, what happened, and what to try next. `detail`
 * is the technical text, kept for Copy diagnostics and never shown in the toast.
 */
export type ExplainedError = {
  kind: ErrorKind
  title: string
  message: string
  action: string
  detail: string
}

/** Next step for anything we cannot explain: send the details along with a report. */
const REPORT_ACTION =
  "If it keeps happening, use Copy diagnostics and include it when you report the problem."

/** Longest message shown for an unknown error; the rest is in the diagnostics. */
const MAX_MESSAGE = 240
/** Longest technical text kept in the diagnostics (old History rows can hold whole JSON). */
const MAX_DETAIL = 4000

const OOM =
  /out of memory|OutOfMemoryError|\bOOM\b|DefaultCPUAllocator|not enough memory|Allocation on device|failed to allocate/i
const CPU_OOM = /DefaultCPUAllocator|not enough memory: you tried to allocate/i

const MISSING_NODE =
  /missing_node_type|custom node may not be installed|Cannot execute because (?:a )?node .+? does not exist|Node '.+?' not found|ComfyUI has not loaded these nodes/i

const MODEL_INPUT =
  /\b(?:ckpt|unet|vae|clip|clip_vision|lora|model|upscale_model|control_net|style_model|gligen)_name\d*\b/
const MODEL_FILE = /\.(?:safetensors|ckpt|gguf|pth|pt|bin|sft)\b/i
const MISSING_MODEL_TEXT =
  /model file not found|models? not installed|model is not installed/i
const FILE_NOT_FOUND =
  /No such file or directory|FileNotFoundError|\[Errno 2\]|cannot find the (?:file|path) specified/i

/** A download that failed its pinned SHA-256 (the host's `checksum_mismatch` message). */
const CHECKSUM_MISMATCH = /checksum mismatch/i
/** The file the host names at the start of its checksum message (older builds said "didn't"). */
const CHECKSUM_FILE =
  /([^\s:/\\]+) (?:doesn't|didn't) match the file this app expects/

/**
 * ComfyUI (v0.40.0 and later) stopping because its assets catalogue (`user/comfyui.db`)
 * would not open: `ASSETS_STARTUP_FAILED: <kind>` in the log tail. The app starts ComfyUI
 * with `--disable-assets`, so only a ComfyUI whose version it can't read still hits this.
 */
const ASSETS_STARTUP_FAILED = /ASSETS_STARTUP_FAILED:\s*(\w+)/
/** An Official Blueprint's prompt filter refused the prompt (`safety::prompt_filter`). */
const PROMPT_REFUSED =
  /This prompt can't be used: it pairs words about children/
/** An Official Blueprint's image check blocked a result made from a picture (`safety::image_check`). */
const IMAGE_BLOCKED =
  /This result was blocked: explicit images made from a photo/

/** Our own ComfyUI's address on this PC. */
const LOCAL_ADDRESS = /127\.0\.0\.1|localhost/i
/** Our messages about our own ComfyUI ("Comfy /view failed", "timed out waiting for Comfy prompt"). */
const COMFY_WORD = /\bComfy(?:UI)?\b/i
/** A URL; a custom node's download link (`github.com/x/ComfyUI-Foo`) does not make an error local. */
const URL_PATTERN = /\b[a-z][a-z0-9+.-]*:\/\/\S+/gi
const HTTP_STATUS = /\bHTTP (\d{3})\b/
const CONNECTION =
  /error sending request|dns error|failed to lookup address|No such host is known|connection (?:refused|reset|closed|aborted)|actively refused|tcp connect error|network is unreachable|timed out|certificate|\btls\b/i

/** Message text of anything thrown or emitted: `Error.message`, or the value as text. */
export function errorText(e: unknown): string {
  if (e instanceof Error) return e.message
  if (typeof e === "string") return e
  if (e == null) return ""
  try {
    return typeof e === "object" ? JSON.stringify(e) : String(e)
  } catch {
    return String(e)
  }
}

function isMissingModel(text: string): boolean {
  if (MISSING_MODEL_TEXT.test(text)) return true
  if (/value_not_in_list/.test(text) && MODEL_INPUT.test(text)) return true
  return FILE_NOT_FOUND.test(text) && MODEL_FILE.test(text)
}

/** Errors about our own ComfyUI on this PC: a status code or timeout there is not the internet. */
function isLocalComfy(text: string): boolean {
  return (
    LOCAL_ADDRESS.test(text) || COMFY_WORD.test(text.replace(URL_PATTERN, ""))
  )
}

function httpStatus(text: string): number | null {
  if (isLocalComfy(text)) return null
  const match = HTTP_STATUS.exec(text)
  return match ? Number(match[1]) : null
}

function isNetwork(text: string): boolean {
  if (httpStatus(text) != null) return true
  return CONNECTION.test(text) && !isLocalComfy(text)
}

/** Which known kind `text` is. The order matters: an OOM inside a node beats the node name. */
export function classifyError(text: string): ErrorKind {
  // First: the message names a model file and holds hex hashes, which other kinds could
  // misread, and it never comes from ComfyUI.
  if (CHECKSUM_MISMATCH.test(text)) return "checksum-mismatch"
  // The app's own protections say exactly what happened; nothing else to sort.
  if (PROMPT_REFUSED.test(text) || IMAGE_BLOCKED.test(text)) return "refused"
  // ComfyUI's own reason for exiting at startup; the lines after it name files and folders.
  if (ASSETS_STARTUP_FAILED.test(text)) return "assets-database"
  if (OOM.test(text)) return "out-of-memory"
  if (MISSING_NODE.test(text)) return "missing-node"
  if (isMissingModel(text)) return "missing-model"
  if (isNetwork(text)) return "network"
  return "unknown"
}

/** First `max` characters, cut at a word where possible, with an ellipsis. */
function clip(text: string, max: number): string {
  if (text.length <= max) return text
  const cut = text.slice(0, max)
  const space = cut.lastIndexOf(" ")
  return `${(space > max * 0.6 ? cut.slice(0, space) : cut).trimEnd()}…`
}

/** A readable line from an error nobody sorted: no traceback, no JSON, no wall of text. */
function tidy(text: string): string {
  const trimmed = text.trim()
  if (!trimmed) return "No details were given."
  // A Python traceback ends with the line that says what went wrong.
  if (/Traceback \(most recent call last\)/.test(trimmed)) {
    const lines = trimmed.split("\n").map((l) => l.trim())
    const last = lines.filter(Boolean).at(-1)
    if (last) return clip(last, MAX_MESSAGE)
  }
  const jsonStart = trimmed.search(/[[{]/)
  if (jsonStart >= 0) {
    const fromJson = messageFromJson(trimmed.slice(jsonStart))
    if (fromJson) {
      const prefix = trimmed
        .slice(0, jsonStart)
        .trim()
        .replace(/[:\s]+$/, "")
      return clip(prefix ? `${prefix}: ${fromJson}` : fromJson, MAX_MESSAGE)
    }
  }
  const firstLine = trimmed.split("\n").find((l) => l.trim()) ?? trimmed
  return clip(firstLine.trim().replace(/\s+/g, " "), MAX_MESSAGE)
}

/** Keys that hold the human message in ComfyUI / HTTP error bodies, best first. */
const MESSAGE_KEYS = [
  "exception_message",
  "message",
  "error",
  "detail",
] as const

/** First string under one of `MESSAGE_KEYS` anywhere in `value` (depth first). */
function findMessage(value: unknown): string | null {
  if (Array.isArray(value)) {
    for (const item of value) {
      const found = findMessage(item)
      if (found) return found
    }
    return null
  }
  if (!value || typeof value !== "object") return null
  const o = value as Record<string, unknown>
  for (const key of MESSAGE_KEYS) {
    const v = o[key]
    if (typeof v === "string" && v.trim()) {
      return v.trim().split("\n")[0]!.trim()
    }
  }
  for (const v of Object.values(o)) {
    const found = findMessage(v)
    if (found) return found
  }
  return null
}

/** The human message inside a JSON error body, when there is one. */
function messageFromJson(text: string): string | null {
  try {
    const value: unknown = JSON.parse(text)
    return typeof value === "string" ? value.trim() || null : findMessage(value)
  } catch {
    return null
  }
}

/** Text in quotes in `text` that names a model file, e.g. `'flux1-dev.safetensors'`. */
function modelFileName(text: string): string | null {
  const quoted =
    /['"]([^'"\n]+?\.(?:safetensors|ckpt|gguf|pth|pt|bin|sft))['"]/i
  const match = quoted.exec(text)
  if (!match) return null
  return match[1]!.split(/[\\/]/).at(-1) ?? null
}

/** The node ComfyUI could not find, from its own message or our `(ClassType)` note. */
function missingNodeName(text: string): string | null {
  const patterns = [
    /Node '(.+?)' not found/,
    /node (\S+) does not exist/,
    /\((\w+)\) \(missing_node_type\)/,
    // The host's own check before it submits: "…has not loaded these nodes: UltimateSDUpscale (Ultimate SD Upscale), …"
    /has not loaded these nodes: (.+?)(?: \(|,|\. )/,
  ]
  for (const p of patterns) {
    const match = p.exec(text)
    if (match?.[1]) return match[1]
  }
  return null
}

function explainNetwork(text: string): Omit<ExplainedError, "kind" | "detail"> {
  const status = httpStatus(text)
  const huggingFace = /hugging ?face|huggingface\.co/i.test(text)
  const civitai = /civitai/i.test(text)
  if (status === 401 || status === 403) {
    const action = huggingFace
      ? "Open the model page on Hugging Face, accept its license, then add your Hugging Face token in Settings and try again."
      : civitai
        ? "Add a CivitAI API key in Settings (create one at civitai.com under Account → API Keys), then try again."
        : "Check that you are allowed to download this file, add any token it needs in Settings, then try again."
    return {
      title: "Download needs permission",
      message: `The site refused the download (HTTP ${status}). This file needs you to sign in or accept a license first.`,
      action,
    }
  }
  if (status === 404) {
    return {
      title: "File not found online",
      message:
        "The download link no longer works (HTTP 404). The file may have been moved, renamed or deleted.",
      action:
        "Check the link, or choose a different model or version, then try again.",
    }
  }
  if (status === 429) {
    return {
      title: "Too many downloads",
      message: "The site asked us to slow down (HTTP 429).",
      action: "Wait a few minutes, then try again.",
    }
  }
  if (status != null && status >= 500) {
    return {
      title: "The download site is having trouble",
      message: `The site had an error on its side (HTTP ${status}).`,
      action: "Try again in a little while.",
    }
  }
  if (status != null) {
    return {
      title: "Download failed",
      message: `The site turned the download down (HTTP ${status}).`,
      action: "Check the link and try again.",
    }
  }
  return {
    title: "Network problem",
    message: "The app could not reach the site it needed.",
    action:
      "Check your internet connection (and any VPN or firewall), then try again.",
  }
}

/** What went wrong with ComfyUI's catalogue file, from the kind its startup line names. */
function assetsDatabaseProblem(kind: string | undefined): string {
  switch (kind) {
    case "in_use":
    case "locked":
      return "Another program has the file open, often a ComfyUI that is still closing."
    case "corrupt":
    case "newer_revision":
      return "The file (user/comfyui.db in the ComfyUI folder) is damaged or from a newer ComfyUI."
    case "not_writable":
    case "path_blocked":
      return "ComfyUI can't write the file (user/comfyui.db in the ComfyUI folder)."
    case "missing_packages":
      return "Python packages the catalogue needs are missing."
    default:
      return "The file is user/comfyui.db in the ComfyUI folder."
  }
}

/**
 * Plain-words version of any host or ComfyUI error. `fallbackTitle` (what was being done,
 * e.g. "Generation failed") is the title when the kind is unknown.
 */
export function explainError(
  error: unknown,
  fallbackTitle = "Something went wrong"
): ExplainedError {
  const raw = errorText(error).trim()
  const detail = clip(raw, MAX_DETAIL)
  const kind = classifyError(raw)
  switch (kind) {
    case "out-of-memory":
      if (CPU_OOM.test(raw)) {
        return {
          kind,
          detail,
          title: "Your computer ran out of memory",
          message: "The job needed more memory (RAM) than was free.",
          action:
            "Close other large apps, or try a smaller image size or a lighter model.",
        }
      }
      return {
        kind,
        detail,
        title: "Your GPU ran out of memory",
        message:
          "The job needed more video memory than your graphics card had free.",
        action:
          "Try a smaller image size, fewer images per batch, or a lighter model. Closing other apps that use the GPU also helps.",
      }
    case "missing-node": {
      const node = missingNodeName(raw)
      return {
        kind,
        detail,
        title: "A ComfyUI extension is missing",
        message: node
          ? `This job uses a ComfyUI extension (${node}) that is not installed.`
          : "This job uses a ComfyUI extension that is not installed.",
        action:
          "Install the blueprint or extension that uses it again, then try again. Open logs to see why ComfyUI could not load it.",
      }
    }
    case "missing-model": {
      const file = modelFileName(raw)
      return {
        kind,
        detail,
        title: "A model file is missing",
        message: file
          ? `ComfyUI could not find the model file ${file}.`
          : "A model this job needs is not installed.",
        action:
          "Open the blueprint and install its models, then try again. If you moved or renamed model files, put them back.",
      }
    }
    case "network":
      return { kind, detail, ...explainNetwork(raw) }
    case "checksum-mismatch": {
      const file = CHECKSUM_FILE.exec(raw)?.[1]
      return {
        kind,
        detail,
        title: "The file online has changed",
        message: `${file ?? "A downloaded file"} is not the file this app expects, so it was deleted. It has most likely been changed at its source since this version of the app was made.`,
        action:
          "Try again. If it fails the same way, update the app, or use Copy diagnostics and report the problem.",
      }
    }
    case "assets-database":
      return {
        kind,
        detail,
        title: "ComfyUI couldn't open its file catalogue",
        message: `ComfyUI stopped because its catalogue of your model and image files would not open. ${assetsDatabaseProblem(ASSETS_STARTUP_FAILED.exec(raw)?.[1])}`,
        action:
          "Close any other ComfyUI that is open, then start it again. If it keeps happening, reinstall ComfyUI in Settings: this app starts it with the catalogue turned off.",
      }
    case "refused":
      return IMAGE_BLOCKED.test(raw)
        ? {
            kind,
            detail,
            title: "Result blocked",
            message: tidy(raw),
            action:
              "Nothing was saved. Try another picture or a different prompt.",
          }
        : {
            kind,
            detail,
            title: "Prompt refused",
            message: tidy(raw),
            action: "Change the prompt, then try again.",
          }
    case "unknown":
      return {
        kind,
        detail,
        title: fallbackTitle,
        message: tidy(raw),
        action: REPORT_ACTION,
      }
  }
}
