import { vi, type Mock } from "vitest"
import type * as Host from "@/lib/host"
import { segmentationModel } from "@/lib/host/segment"
import {
  makeBlueprintDetail,
  makeChatThread,
  makeChatThreadView,
  makeGpuInfo,
  makeJob,
  makeRuntimeInstall,
} from "@/test/fixtures"

type HostModule = typeof Host

/** Names of the functions exported by `@/lib/host`. */
export type HostFnName = {
  [K in keyof HostModule]: HostModule[K] extends (...args: never[]) => unknown
    ? K
    : never
}[keyof HostModule]

/** The real `@/lib/host` functions, keyed by name. */
export type HostFns = { [K in HostFnName]: HostModule[K] }

/** A `vi.fn` that keeps the signature of the real host function `K`. */
export type HostFnMock<K extends HostFnName> = Mock<HostFns[K]>

/**
 * Overrides for {@link createHostMock}. Keys must be real host functions, so a
 * function removed from `@/lib/host` fails type-check instead of lingering.
 */
export type HostOverrides<O> = O & {
  [K in Exclude<keyof O, HostFnName>]: never
}

const unlisten = async () => () => {}

/** Default implementations, checked against the real host signatures. */
function defaultImpls() {
  return {
    isTauri: () => false,
    gallerySrc: (p: string) => `asset://${p}`,
    galleryImageSrc: (item: { path: string }) => `asset://${item.path}`,
    galleryThumbSrc: (item: { path: string; thumbnailPath: string | null }) =>
      `asset://${item.thumbnailPath || item.path}`,
    packThumbnailSrc: (p: string) => `asset://${p}`,
    parseGalleryRecipe: () => null,
    listBlueprints: async () => [],
    listGallery: async () => ({ items: [], next: null, total: 0 }),
    listJobs: async () => [],
    listJobQueue: async () => ({ seq: 0, items: [] }),
    listDownloads: async () => ({
      active: null,
      paused: [],
      queued: [],
      history: [],
    }),
    listLoras: async () => [],
    listBrokenLoras: async () => [],
    listUpscalers: async () => [],
    listControlModels: async () => [],
    listCustomNodes: async () => [],
    listRuntimes: async () => [],
    listSettings: async () => ({}),
    getBlueprint: async (id: string) => makeBlueprintDetail({ id }),
    setSetting: async () => {},
    setProviderToken: async () => "verified" as const,
    checkHfAccess: async (urls: string[]) => urls.map(() => "unknown" as const),
    getImageCheckLicense: async () => ({
      name: "Apache-2.0",
      url: "https://www.apache.org/licenses/LICENSE-2.0",
      commercialUse: "yes" as const,
      terms: "Free for any use, including commercial.",
    }),
    clearProviderToken: async () => {},
    providerTokenStatus: async () => ({
      huggingface: false,
      civitai: false,
      huggingfaceEnvVar: null,
      civitaiEnvVar: null,
      huggingfaceError: null,
      civitaiError: null,
    }),
    detectGpu: async () => makeGpuInfo(),
    comfyuiStatus: async () => ({
      processAlive: false,
      healthy: false,
      port: null,
      runtime: null,
    }),
    runtimePinsStatus: async () => ({
      comfy: {
        id: "comfy",
        label: "ComfyUI",
        expected: "v0.1.0",
        installed: null,
        matches: false,
      },
      nodes: [],
      comfyBuildExpected: null,
      comfyBuildInstalled: null,
    }),
    comfyuiUpdateCheck: async () => ({
      updateReady: false,
      installed: null,
      expected: "v0.1.0",
      spaceProblem: null,
    }),
    installComfyui: async () =>
      makeRuntimeInstall({ installState: "installing" }),
    startComfyui: async () => makeRuntimeInstall({ status: "running" }),
    stopComfyui: async () => makeRuntimeInstall({ status: "stopped" }),
    comfyLaunchOptions: async () => ({
      saved: { lowVram: false, cudaDevice: null, disableMetadata: false },
      running: null,
      restartNeeded: false,
    }),
    setComfyLaunchOptions: async (options: Host.LaunchOptions) => ({
      saved: options,
      running: null,
      restartNeeded: false,
    }),
    usduNodeReady: async () => false,
    defaultUsduSteps: () => 8,
    defaultUsduDenoise: () => 0.15,
    ensureDownload: async () => ({
      status: "queued",
      jobId: "d1",
      message: null,
    }),
    uninstallBlueprint: async () => ({
      removed: 0,
      kept: 0,
      skipped: 0,
      failed: [],
    }),
    uninstallLoraVariant: async () => ({
      removed: 0,
      kept: 0,
      skipped: 0,
      failed: [],
    }),
    uninstallCatalogRow: async () => ({
      removed: 0,
      kept: 0,
      skipped: 0,
      failed: [],
    }),
    pauseDownload: async () => {},
    resumeDownload: async () => {},
    cancelDownload: async () => {},
    clearDownloadHistory: async () => {},
    retryJob: async (_id: string) => makeJob({ id: "job-retry" }),
    upscaleGalleryImage: async () =>
      makeJob({ id: "job-upscale", kind: "upscale" }),
    selectMaskByName: async () =>
      makeJob({ id: "job-select", kind: "select-mask" }),
    removeBackground: async () =>
      makeJob({ id: "job-cutout", kind: "remove-background" }),
    // Pure: the real lookup, so a test's catalog decides.
    segmentationModel,
    generateImages: async (_id: string, _values: unknown, count: number) =>
      Array.from({ length: count }, (_, i) => makeJob({ id: `job-${i + 1}` })),
    cancelJob: async (id: string) => makeJob({ id, status: "cancelled" }),
    // Pause only asks: the job stays running until its run has stopped.
    pauseJob: async (id: string) => makeJob({ id, status: "running" }),
    resumeJob: async (id: string) => makeJob({ id }),
    clearJobQueue: async () => ({ seq: 0, items: [] }),
    reorderJobQueue: async () => ({ seq: 0, items: [] }),
    listJobHistory: async () => ({
      items: [],
      next: null,
      total: 0,
      purgeable: 0,
    }),
    deleteJobHistoryItem: async () => {},
    clearJobHistory: async () => {},
    listModelFiles: async () => [],
    openModelsDir: async () => "/models",
    getDataDirInfo: async () => ({
      path: "C:/data",
      isCustom: false,
      locatorPath: "C:/data",
      defaultPath: "C:/data",
      storageChosen: true,
    }),
    getDriveSpace: async () => ({
      freeBytes: 500 * 1024 ** 3,
      totalBytes: 1000 * 1024 ** 3,
    }),
    pickDataDir: async (): Promise<string | null> => null,
    isDataDirMoving: async () => false,
    setDataDir: async () => ({
      path: "C:/data",
      needsRestart: false,
      migrated: false,
    }),
    openDataDir: async () => "C:/data",
    openLogsDir: async () => "C:/logs",
    collectDiagnostics: async () => "Open Gen Studio diagnostics",
    relaunchApp: async () => {},
    showSnapLayouts: async () => {},
    onDataDirProgress: unlisten,
    onDataDirCloseBlocked: unlisten,
    // A dev build: nothing checks for updates unless a test says otherwise.
    getUpdateChannel: async () => "dev" as const,
    getUpdateBlocker: async () => "none" as const,
    checkForUpdate: async (): Promise<Host.AvailableUpdate | null> => null,
    downloadUpdate: async () => {},
    installUpdate: async () => {},
    onUpdateProgress: unlisten,
    listPromptToolsModels: async () => ({
      models: [],
      recommended: "qwen3.5-4b",
      active: null,
      vramBytes: null,
    }),
    setPromptToolsModel: async () => {},
    ensurePromptToolsProvider: async () => {},
    saveTempToolImage: async () => "/tmp/img.png",
    pasteToolImage: async () => null,
    discardTempToolImage: async () => {},
    getStorageReport: async () => ({
      libraryPath: "C:/data",
      categories: [],
      totalBytes: 0,
      cleanups: [],
      extras: [],
      dataLocations: ["C:/data"],
    }),
    cleanStorage: async () => ({ removed: 0, freedBytes: 0, failed: [] }),
    removeAllAppData: async () => {},
    rescanGalleryFolder: async () => ({ added: 0, withMetadata: 0 }),
    deleteGalleryItems: async () => {},
    setGalleryFavorite: async () => {},
    listGalleryBlueprints: async () => [],
    exportGalleryItems: async () => null,
    saveGalleryItemAs: async () => null,
    startGalleryDrag: async () => {},
    revealGalleryItem: async () => "",
    copyGalleryImageToClipboard: async () => {},
    findReuseImages: async () => ({
      startImage: null,
      maskPath: null,
      controlImage: null,
      styleImage: null,
    }),
    listPrompts: async () => [],
    savePrompt: async (prompt: string, negative = "") => ({
      id: "saved-prompt",
      prompt,
      negative,
      usedAt: null,
      savedAt: 1,
    }),
    unsavePrompt: async () => {},
    forgetPrompt: async () => {},
    deleteUserLora: async () => ({
      removed: 0,
      kept: 0,
      skipped: 0,
      failed: [],
    }),
    runImageToPrompt: async () => makeJob({ id: "tip1", kind: "prompt-tools" }),
    runPromptEnhance: async () => makeJob({ id: "pe1", kind: "prompt-tools" }),
    onDownloadManager: unlisten,
    onDownloadProgress: unlisten,
    onJobsUpdated: unlisten,
    onGalleryAdded: unlisten,
    onGalleryUpdated: unlisten,
    onGalleryDeleted: unlisten,
    onJobProgress: unlisten,
    onJobQueue: unlisten,
    onJobHistory: unlisten,
    onLorasUpdated: unlisten,
    onUpscalersUpdated: unlisten,
    onCustomNodesUpdated: unlisten,
    onRuntimeProgress: unlisten,
    onRuntimesUpdated: unlisten,
    onCatalogProgress: unlisten,
    onBlueprintsUpdated: unlisten,
    onBlueprintSizes: unlisten,
    onBlueprintProbe: unlisten,
    createChatThread: async (blueprintId: string | null) =>
      makeChatThread({
        settingsJson: JSON.stringify({ blueprintId, keepUntouched: true }),
      }),
    listChatThreads: async () => [],
    getChatThread: async (id: string) =>
      makeChatThreadView(makeChatThread({ id })),
    switchChatBranch: async (threadId: string) =>
      makeChatThreadView(makeChatThread({ id: threadId })),
    deleteChatThread: async () => {},
    deleteChatBranch: async () => makeChatThreadView(),
    sendChatMessage: async (req: Host.ChatSendRequest) => ({
      threadId: req.threadId ?? "t1",
      userMessageId: "u1",
      messageId: "m1",
    }),
    retryChatMessage: async () => ({
      threadId: "t1",
      userMessageId: "u1",
      messageId: "m2",
    }),
    editChatMessage: async () => ({
      threadId: "t1",
      userMessageId: "u2",
      messageId: "m2",
    }),
    stopChatTurn: async () => {},
    getChatThinking: async () => true,
    setChatThinking: async () => {},
    getChatLastBlueprint: async () => null,
    setChatThreadBlueprint: async () => {},
    getChatEditInstall: async () => null,
    onChatThreadUpdated: unlisten,
    onChatMessageUpdated: unlisten,
  } satisfies Partial<HostFns>
}

/** Plain values `@/lib/host` exports beside its functions (type-checked against the real ones). */
const HOST_CONSTANTS = {
  GALLERY_PAGE_SIZE: 200,
  HISTORY_PAGE_SIZE: 100,
  PROMPT_LIBRARY_LIMIT: 100,
} as const satisfies Partial<HostModule>

type DefaultMocks = {
  [K in keyof ReturnType<typeof defaultImpls>]: HostFnMock<K & HostFnName>
}

/**
 * `@/lib/host` mock for `vi.mock`: every default is a `vi.fn` typed like the
 * real function. Extend per test with `createHostMock({ ... })`.
 */
export function createHostMock<O extends Partial<HostFns> = object>(
  overrides: HostOverrides<O> = {} as HostOverrides<O>
): Omit<DefaultMocks, keyof O> & O & typeof HOST_CONSTANTS {
  const mocks = Object.fromEntries(
    Object.entries(defaultImpls()).map(([name, impl]) => [name, vi.fn(impl)])
  ) as unknown as DefaultMocks
  return { ...HOST_CONSTANTS, ...mocks, ...overrides }
}
