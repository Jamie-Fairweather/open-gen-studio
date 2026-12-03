import { vi } from "vitest"
import type { HostFns } from "@/test/mocks/host"
import { createHostMock, type HostOverrides } from "@/test/mocks/host"
import { makeBlueprintDetail, makeLoraPack } from "@/test/fixtures"

/** Full `@/lib/host` mock for component tests (creator + studio). */
export function createHostModuleMock<O extends Partial<HostFns> = object>(
  overrides: HostOverrides<O> = {} as HostOverrides<O>
) {
  return createHostMock({
    deleteUserBlueprint: vi.fn(async () => {}),
    deleteUserLora: vi.fn(async () => {}),
    openUserBlueprintsDir: vi.fn(async () => "/blueprints"),
    openUserLorasDir: vi.fn(async () => "/loras"),
    getBlueprint: vi.fn(async (id: string) =>
      makeBlueprintDetail({
        id,
        name: "BP",
        description: "d",
        arch: "z-image",
        sampler: "euler",
        scheduler: "normal",
        capabilities: { negative: true, loras: true },
        defaults: { steps: 8, cfg: 1, guidance: 3.5 },
        modelCount: 1,
        models: [
          {
            role: "unet",
            path: "diffusion_models",
            filename: "m.safetensors",
            url: "https://x/m.safetensors",
            ready: false,
          },
        ],
        thumbnailPath: null,
      })
    ),
    getLora: vi.fn(async (id: string) =>
      makeLoraPack({
        id,
        arches: ["z-image"],
        variants: [
          {
            arch: "z-image",
            filename: "a.safetensors",
            path: "loras/a.safetensors",
            url: "https://x/a.safetensors",
            ready: true,
          },
        ],
        variantCount: 1,
        variantsReady: 1,
      })
    ),
    saveUserBlueprint: vi.fn(async (input: { id: string }) => input.id),
    saveUserLora: vi.fn(async (pack: { id: string; name: string }) =>
      makeLoraPack({ id: pack.id, name: pack.name, arches: ["z-image"] })
    ),
    setUserBlueprintThumbnail: vi.fn(async () => "/thumb.png"),
    clearUserBlueprintThumbnail: vi.fn(async () => {}),
    setUserLoraThumbnail: vi.fn(async () => "/lora-thumb.png"),
    clearUserLoraThumbnail: vi.fn(async () => {}),
    resolveModelUrl: vi.fn(async (url: string) => ({
      provider: "direct" as const,
      sourceUrl: url,
      downloadUrl: url,
      filename: "resolved.safetensors",
      requiresAuth: false,
    })),
    expandCivitaiLoraUrl: vi.fn(async () => ({
      modelId: 1,
      name: "Expanded",
      modelType: "LORA",
      variants: [
        {
          arch: "z-image" as const,
          url: "https://civitai.com/dl/1",
          filename: null,
          baseModel: "ZImageTurbo",
          versionName: "v1",
          versionId: 1,
          publishedAt: null,
        },
      ],
      skippedBaseModels: ["SD1.5"],
    })),
    getOfficialBlueprint: vi.fn(async (id: string) =>
      makeBlueprintDetail({
        id,
        name: "Official",
        arch: "z-image",
        models: [],
        defaults: {},
        capabilities: { negative: false, loras: true },
      })
    ),
    ...overrides,
  })
}
