import {
  isRecipeArch,
  RECIPE_ARCHES,
  RECIPE_ARCH_PROFILES,
  type RecipeArch,
} from "@/lib/arch"
import {
  CONTROLNET_METHOD_MODELS_DIRS,
  CONTROLNET_MODELS_DIR,
  CONTROLNET_STRENGTH_DEFAULT,
  CONTROLNET_STRENGTH_MAX,
  CONTROLNET_STRENGTH_MIN,
  CONTROL_TYPES,
  PREPROCESSED_CONTROL_TYPES,
  type ControlModelInfo,
  type ControlNetRequest,
  type ControlType,
} from "@/lib/generated/bindings"
import type { ModelFileEntry, StudioTab } from "@/lib/host"

export {
  CONTROLNET_MODELS_DIR,
  CONTROLNET_STRENGTH_DEFAULT,
  CONTROLNET_STRENGTH_MAX,
  CONTROLNET_STRENGTH_MIN,
  CONTROL_TYPES,
  type ControlType,
}

/** Steps of the ControlNet strength slider. */
export const CONTROLNET_STRENGTH_STEP = 0.05

/** The control type a new control image starts as: edges work from any picture. */
export const CONTROL_TYPE_DEFAULT: ControlType = "canny"

/**
 * The image the next Generate is steered by (ControlNet): a gallery image, or
 * an image the user dropped or picked, saved by the host as an upload.
 */
export type ControlImage = {
  /** The image's file: a gallery image, or the upload `save_temp_tool_image` saved. */
  path: string
  /**
   * The gallery row, when it is a gallery image (never deleted when it is let
   * go of); missing or null for an upload, which is.
   */
  sourceId?: string | null
}

/**
 * Whether a preprocessor can make `type`'s map from an ordinary photo (depth,
 * pose and line art). Edges are always traced and tile reads the picture, so
 * those never need one. From the Rust list.
 */
export function canPreprocess(type: ControlType): boolean {
  return (PREPROCESSED_CONTROL_TYPES as readonly ControlType[]).includes(type)
}

/**
 * The catalog ControlNets made for `family` (the arch whose ControlNets a
 * Blueprint runs), in catalog order. Empty for no family.
 */
export function controlNetCatalogFor(
  models: readonly ControlModelInfo[],
  family: RecipeArch | null
): ControlModelInfo[] {
  if (!family) return []
  return models.filter((m) => m.kind === "controlnet" && m.family === family)
}

/**
 * The catalog ControlNet that reads `type` best for `family`: an installed one
 * first, then one to download; null when the catalog has none for it.
 */
export function suggestedControlNet(
  models: readonly ControlModelInfo[],
  family: RecipeArch | null,
  type: ControlType
): ControlModelInfo | null {
  const fits = controlNetCatalogFor(models, family).filter((m) =>
    m.controlTypes.includes(type)
  )
  return fits.find((m) => m.ready) ?? fits[0] ?? null
}

/** The catalog ControlNet whose file is `name`, if the catalog has one. */
function catalogControlNetOf(
  catalog: readonly ControlModelInfo[],
  name: string
): ControlModelInfo | undefined {
  return catalog.find((m) => m.kind === "controlnet" && m.filename === name)
}

/** A ControlNet file the model picker offers. */
export type ControlNetChoice = {
  /** File name in the arch's ControlNet models folder. */
  name: string
  /** A file the catalog doesn't know (the user's own): picked by hand only. */
  yours: boolean
}

/**
 * The installed ControlNet files a Blueprint of `family` can pick, in
 * `installed` order: the catalog's ones made for it and the user's own files.
 * Catalog files made for another family are left out. Until the catalog is
 * listed (null) nothing is left out or marked as the user's.
 */
export function controlNetChoices(
  installed: readonly string[],
  catalog: readonly ControlModelInfo[] | null,
  family: RecipeArch | null
): ControlNetChoice[] {
  if (!catalog) return installed.map((name) => ({ name, yours: false }))
  return installed.flatMap((name): ControlNetChoice[] => {
    const row = catalogControlNetOf(catalog, name)
    if (!row) return [{ name, yours: true }]
    return row.family === family ? [{ name, yours: false }] : []
  })
}

/**
 * The ControlNet a Blueprint of `family` uses when none is picked: the first
 * installed catalog ControlNet made for that family that reads `type`. Empty
 * when there is none (or the files or catalog aren't listed yet). The user's
 * own files are never picked for them: the catalog can't say what they're for.
 */
export function defaultControlNetModel(
  installed: readonly string[] | null,
  catalog: readonly ControlModelInfo[] | null,
  family: RecipeArch | null,
  type: ControlType
): string {
  if (!installed) return ""
  const fit = controlNetCatalogFor(catalog ?? [], family).find(
    (m) =>
      m.filename !== null &&
      m.controlTypes.includes(type) &&
      installed.includes(m.filename)
  )
  return fit?.filename ?? ""
}

/** What decides the ControlNet model a Generate uses (`controlModelFor`). */
export type ControlModelPickInput = {
  /** The file the user picked by hand; empty when they didn't. */
  picked: string
  /** The family of the Blueprint the hand pick was made on. */
  pickedFamily: RecipeArch | null
  /**
   * The files in the active arch's ControlNet folder; null while that folder
   * isn't listed.
   */
  installed: readonly string[] | null
  /** The catalog's ControlNet and style models; null until listed. */
  catalog: readonly ControlModelInfo[] | null
  /** The active Blueprint's ControlNet family (`controlNetFamily`). */
  family: RecipeArch | null
  controlType: ControlType
}

/**
 * The ControlNet model file a Generate on the active Blueprint uses: the hand
 * pick while it fits (still installed, and made for this family: the catalog
 * says so for its files, and the user's own file counts for the family it was
 * picked on), else the family's default for the control type
 * (`defaultControlNetModel`). Empty when nothing fits, so Generate asks for a
 * model rather than run a file made for another family.
 */
export function controlModelFor(input: ControlModelPickInput): string {
  const { picked, installed, catalog, family } = input
  if (!family) return ""
  const name = picked.trim()
  if (name && (installed === null || installed.includes(name))) {
    const row = catalog ? catalogControlNetOf(catalog, name) : undefined
    const madeFor = row ? row.family : input.pickedFamily
    if (madeFor === family) return name
  }
  return defaultControlNetModel(installed, catalog, family, input.controlType)
}

/** How the Studio names each control type, and what image it wants. */
export const CONTROL_TYPE_INFO: Record<
  ControlType,
  { label: string; hint: string }
> = {
  canny: {
    label: "Edges",
    hint: "Any picture. The app traces its outlines and the new image follows them.",
  },
  depth: {
    label: "Depth map",
    hint: "A depth map: near is light, far is dark. Or a photo, with Make it from a photo on.",
  },
  pose: {
    label: "Pose",
    hint: "An OpenPose skeleton: coloured sticks on black. Or a photo of people, with Make it from a photo on.",
  },
  lineart: {
    label: "Line art",
    hint: "Line art or a scribble: white lines on black. Or a photo, with Make it from a photo on.",
  },
  tile: {
    label: "Tile",
    hint: "The picture itself, for tile and blur ControlNets: keeps its layout and colours.",
  },
}

/** Model file types ComfyUI loads (`folder_paths.supported_pt_extensions`). */
const MODEL_EXTENSIONS = [
  ".safetensors",
  ".sft",
  ".ckpt",
  ".pt",
  ".pt2",
  ".pth",
  ".bin",
]

/**
 * The arch whose ControlNet models an `arch` Blueprint runs (`sdxl` for Pony),
 * or null when it takes no ControlNet (or the arch is unknown). From the Rust
 * profile table, the same fact the compiler checks.
 */
export function controlNetFamily(
  arch: string | null | undefined
): RecipeArch | null {
  if (!arch || !isRecipeArch(arch)) return null
  return RECIPE_ARCH_PROFILES[arch].controlnet?.family ?? null
}

/**
 * The models folder an `arch` Blueprint's ControlNet models come from: the
 * shared `controlnet` folder, or `model_patches` for Z-Image's Fun ControlNets.
 * Null when it takes no ControlNet (or the arch is unknown). From the Rust
 * profile table, the folder the host checks the model is in.
 */
export function controlNetModelsDir(
  arch: string | null | undefined
): string | null {
  if (!arch || !isRecipeArch(arch)) return null
  const method = RECIPE_ARCH_PROFILES[arch].controlnet?.method
  return method ? CONTROLNET_METHOD_MODELS_DIRS[method] : null
}

/**
 * The archs whose ControlNets exist, as people read them ("SDXL, SD 1.5 or
 * Flux.1"), for saying which Blueprints take one. Pony and Illustrious run SDXL
 * ones, so they are not named apart.
 */
export function controlNetArchList(): string {
  const labels = RECIPE_ARCHES.filter(
    (arch) => RECIPE_ARCH_PROFILES[arch].controlnet?.family === arch
  ).map((arch) => RECIPE_ARCH_PROFILES[arch].label)
  if (labels.length <= 1) return labels.join("")
  return `${labels.slice(0, -1).join(", ")} or ${labels.at(-1)}`
}

/**
 * The ControlNet models a generate can pick: files straight inside the models
 * folder `dir` (the shared `controlnet` one unless said; ComfyUI names a file
 * in a subfolder with the system's own separator, so only top-level files are
 * offered), sorted by name.
 */
export function controlNetModelNames(
  files: readonly ModelFileEntry[],
  dir: string = CONTROLNET_MODELS_DIR
): string[] {
  const prefix = `${dir}/`
  return files
    .map((f) => f.relativePath)
    .filter((rel) => rel.startsWith(prefix))
    .map((rel) => rel.slice(prefix.length))
    .filter(
      (name) =>
        name !== "" &&
        !name.includes("/") &&
        MODEL_EXTENSIONS.some((ext) => name.toLowerCase().endsWith(ext))
    )
    .sort((a, b) => a.localeCompare(b))
}

/**
 * A strength the host takes: from `CONTROLNET_STRENGTH_MIN` to
 * `CONTROLNET_STRENGTH_MAX`, in slider steps. Junk (not a number) is the default.
 */
export function clampControlStrength(value: number): number {
  if (!Number.isFinite(value)) return CONTROLNET_STRENGTH_DEFAULT
  const stepped =
    Math.round(value / CONTROLNET_STRENGTH_STEP) * CONTROLNET_STRENGTH_STEP
  const clamped = Math.min(
    CONTROLNET_STRENGTH_MAX,
    Math.max(CONTROLNET_STRENGTH_MIN, stepped)
  )
  // No float dust (0.35000000000000003) in what is sent and stored.
  return Math.round(clamped * 100) / 100
}

/** A strength as people read it: `0.8`, `1.25`. */
export function formatControlStrength(value: number): string {
  return String(clampControlStrength(value))
}

/** The Studio's ControlNet state, as a Generate reads it. */
export type ControlNetInput = {
  controlImage?: ControlImage | null
  controlType?: ControlType
  /**
   * File name in the arch's ControlNet models folder (`controlNetModelsDir`);
   * empty when none is picked.
   */
  controlModel?: string
  controlStrength?: number
  /**
   * The control image is a photo: make its depth map, pose or line art first.
   * Ignored for a type with nothing to make (see `canPreprocess`).
   */
  controlPreprocess?: boolean
  studioTab: StudioTab
  activeArch: string | null
}

/**
 * Whether a Generate would steer with a control image the Blueprint's arch can
 * take, on the Image tab. Says nothing about the model (see
 * `needsControlNetModel`).
 */
function wantsControlNet(input: ControlNetInput): boolean {
  return (
    Boolean(input.controlImage) &&
    input.studioTab === "image" &&
    controlNetFamily(input.activeArch) !== null
  )
}

/**
 * The `values.controlnet` a Generate sends, or null when it has none: no
 * control image or model, a tab other than Image, or a Blueprint whose arch
 * takes no ControlNet.
 */
export function controlNetRequest(
  input: ControlNetInput
): ControlNetRequest | null {
  const model = input.controlModel?.trim() ?? ""
  if (!wantsControlNet(input) || !input.controlImage || !model) return null
  const controlType = input.controlType ?? CONTROL_TYPE_DEFAULT
  const preprocess =
    Boolean(input.controlPreprocess) && canPreprocess(controlType)
  return {
    path: input.controlImage.path,
    controlType,
    model,
    strength: clampControlStrength(
      input.controlStrength ?? CONTROLNET_STRENGTH_DEFAULT
    ),
    ...(preprocess ? { preprocess } : {}),
  }
}

/**
 * A control image is set for a Blueprint that takes one, but no ControlNet
 * model is picked: Generate must stop and say so rather than drop the image.
 */
export function needsControlNetModel(input: ControlNetInput): boolean {
  return wantsControlNet(input) && !input.controlModel?.trim()
}

/**
 * What a gallery image's stored values say about its control image: its type
 * and strength, or null when it was made without one (or the record is junk).
 */
export function controlNetOf(
  values: Record<string, unknown>
): { controlType: ControlType; strength: number } | null {
  const raw = values.controlnet
  if (!raw || typeof raw !== "object" || Array.isArray(raw)) return null
  const { path, controlType, strength } = raw as {
    path?: unknown
    controlType?: unknown
    strength?: unknown
  }
  if (typeof path !== "string" || !path) return null
  if (!(CONTROL_TYPES as readonly unknown[]).includes(controlType)) return null
  return {
    controlType: controlType as ControlType,
    strength:
      typeof strength === "number" && Number.isFinite(strength)
        ? clampControlStrength(strength)
        : CONTROLNET_STRENGTH_DEFAULT,
  }
}
