"use client"

import {
  ArrowRightIcon,
  DownloadIcon,
  ImagesIcon,
  InfoIcon,
  LayersIcon,
  RotateCwIcon,
} from "lucide-react"
import { useRouter } from "next/navigation"
import type { ReactNode } from "react"
import { LicenseNote } from "@/components/catalog/license-info"
import { SectionLabel } from "@/components/shell/section-label"
import { useStudioStore } from "@/components/studio/store"
import {
  PromptToolsDownloadCard,
  useToolModelGate,
} from "@/components/tools/tool-model-gate"
import { ToolSurface } from "@/components/tools/tool-shell"
import { Alert, AlertDescription } from "@/components/ui/alert"
import { Button } from "@/components/ui/button"
import { Spinner } from "@/components/ui/spinner"
import { isInstalled } from "@/lib/blueprint-helpers"
import { formatBytes } from "@/lib/format"
import { isTauri, type Blueprint } from "@/lib/host"
import { cn } from "@/lib/utils"
import { editArchList, editBlueprints } from "@/lib/vary"

/** Whether at least one image Blueprint has every model file on disk: Chat makes pictures with it. */
function hasInstalledImageBlueprint(blueprints: readonly Blueprint[]): boolean {
  return blueprints.some((bp) => bp.category === "image" && isInstalled(bp))
}

/**
 * The Chat page's gate: Chat only opens once a Prompt Tools model (the model Chat talks
 * with, shared with Image to Prompt and Prompt Enhancer) and an image Blueprint are
 * installed. Until then it says what is missing and how to get it, so nobody lands on a
 * Chat that can't answer. Readiness comes from the Prompt Tools model list and the
 * Blueprint catalog the rest of the app already keeps.
 */
export function ChatModelGate({ children }: { children: ReactNode }) {
  const gate = useToolModelGate()
  const blueprints = useStudioStore((s) => s.blueprints)
  const blueprintsLoaded = useStudioStore((s) => s.blueprintsLoaded)
  const blueprintsError = useStudioStore((s) => s.blueprintsError)

  const blueprintReady = hasInstalledImageBlueprint(blueprints)
  if (gate.ready && blueprintsLoaded && blueprintReady) return <>{children}</>

  const checking =
    gate.phase === "checking" || (!blueprintsLoaded && !blueprintsError)
  if (checking) {
    return (
      <GateFrame>
        <div className="flex items-center gap-2 px-4 py-8 text-sm text-muted-foreground">
          <Spinner className="size-4" />
          Checking what Chat needs…
        </div>
      </GateFrame>
    )
  }

  return (
    <GateFrame>
      <div className="min-w-0">
        <SectionLabel className="mb-1">Chat</SectionLabel>
        <h2 className="font-heading text-base font-semibold tracking-tight">
          Chat isn&apos;t ready yet
        </h2>
        <p className="mt-1 text-sm leading-relaxed text-muted-foreground">
          Chat needs a few things installed before it can talk and make
          pictures. Here is what&apos;s missing.
        </p>
      </div>
      {gate.ready ? null : (
        <ChatModelMissing gate={gate} imageModeReady={blueprintReady} />
      )}
      {blueprintsLoaded && !blueprintReady ? <BlueprintMissing /> : null}
      {!blueprintsLoaded && blueprintsError ? <BlueprintsLoadFailed /> : null}
    </GateFrame>
  )
}

/** The gate's page: one centred column over the Chat area, scrolling when it runs long. */
function GateFrame({ children }: { children: ReactNode }) {
  return (
    <div className="absolute inset-0 overflow-y-auto">
      <main className="mx-auto flex w-full max-w-xl flex-col gap-4 px-4 py-10 md:px-6">
        {children}
      </main>
    </div>
  )
}

/**
 * No Prompt Tools model: one click installs the model recommended for this GPU, and Image
 * mode is offered meanwhile (it works without one, once an image Blueprint is installed).
 * While the download runs or waits, the same card Downloads shows takes the button's place.
 */
function ChatModelMissing({
  gate,
  imageModeReady,
}: {
  gate: ReturnType<typeof useToolModelGate>
  imageModeReady: boolean
}) {
  const router = useRouter()
  const model = gate.recommended
  const downloading =
    gate.job !== null &&
    (gate.phase === "installing" || gate.phase === "queued")

  return (
    <ToolSurface>
      <div className="flex flex-col gap-3 p-4 md:p-5">
        <div className="min-w-0">
          <h3 className="font-heading text-sm font-semibold tracking-tight">
            Install the chat model
          </h3>
          <p className="mt-1 text-sm leading-relaxed text-muted-foreground">
            Chat talks with {model?.name ?? "a Prompt Tools model"}, the same
            model Image to Prompt and Prompt Enhancer use.
            {model
              ? ` It's a ${formatBytes(model.downloadBytes)} download and needs about ${model.vramGb} GB of GPU memory.`
              : null}
          </p>
        </div>
        {downloading && gate.job ? (
          <PromptToolsDownloadCard
            job={gate.job}
            queued={gate.phase === "queued"}
            speedBps={gate.speedBps}
          />
        ) : !isTauri() ? (
          <p className="text-sm text-destructive" role="alert">
            Chat requires the desktop app.
          </p>
        ) : model ? (
          <>
            <LicenseNote license={model.license} />
            <div className="flex flex-wrap items-center gap-2">
              <Button
                type="button"
                size="sm"
                className="min-h-9 gap-1.5"
                onClick={() => {
                  // The install shows its own failure (installError).
                  gate.install(model.id).catch(() => {})
                }}
              >
                <DownloadIcon className="size-3.5" />
                Install {model.name}
              </Button>
            </div>
          </>
        ) : (
          // The first check failed, so there is no model to offer yet.
          <div className="flex flex-wrap items-center gap-2">
            <Button
              type="button"
              size="sm"
              variant="outline"
              className="min-h-9 gap-1.5"
              onClick={() => {
                // The check shows its own failure (installError).
                gate.refresh().catch(() => {})
              }}
            >
              <RotateCwIcon className="size-3.5" />
              Check again
            </Button>
          </div>
        )}
        {gate.installError ? (
          <p className="text-sm text-destructive" role="alert">
            {gate.installError}
          </p>
        ) : null}
        {imageModeReady ? (
          <div className="flex flex-wrap items-center justify-between gap-3 border-t border-border pt-3">
            <p className="min-w-0 text-sm text-muted-foreground">
              Image mode works right away, no chat model needed.
            </p>
            <Button
              type="button"
              size="sm"
              variant="outline"
              className="min-h-9 gap-1.5"
              onClick={() => router.push("/image")}
            >
              <ImagesIcon className="size-3.5" />
              Go to Image mode
              <ArrowRightIcon className="size-3.5" />
            </Button>
          </div>
        ) : null}
      </div>
    </ToolSurface>
  )
}

/**
 * No installed image Blueprint: Chat has nothing to make pictures with. The Blueprint
 * picker (image Blueprints on Chat) installs one.
 */
function BlueprintMissing() {
  const setPickerOpen = useStudioStore((s) => s.setPickerOpen)
  return (
    <ToolSurface>
      <div className="flex flex-col gap-3 p-4 md:p-5">
        <div className="min-w-0">
          <h3 className="font-heading text-sm font-semibold tracking-tight">
            Install an image Blueprint
          </h3>
          <p className="mt-1 text-sm leading-relaxed text-muted-foreground">
            Chat makes pictures with an image Blueprint, and none is installed
            yet. Pick one to install; its models download on Downloads.
          </p>
        </div>
        <div className="flex flex-wrap items-center gap-2">
          <Button
            type="button"
            size="sm"
            className="min-h-9 gap-1.5"
            onClick={() => setPickerOpen(true)}
          >
            <LayersIcon className="size-3.5" />
            Choose a Blueprint
          </Button>
        </div>
      </div>
    </ToolSurface>
  )
}

/** The Blueprint catalog didn't load, so the gate can't tell whether one is installed. */
function BlueprintsLoadFailed() {
  const refreshBlueprints = useStudioStore((s) => s.refreshBlueprints)
  return (
    <ToolSurface>
      <div className="flex flex-col gap-3 p-4 md:p-5">
        <p className="text-sm text-muted-foreground">
          Couldn&apos;t load your Blueprints, so Chat can&apos;t check for an
          image Blueprint.
        </p>
        <div className="flex flex-wrap items-center gap-2">
          <Button
            type="button"
            size="sm"
            variant="outline"
            className="min-h-9 gap-1.5"
            onClick={() => {
              // refreshBlueprints shows its own failure.
              refreshBlueprints().catch(() => {})
            }}
          >
            <RotateCwIcon className="size-3.5" />
            Try again
          </Button>
        </div>
      </div>
    </ToolSurface>
  )
}

/**
 * A soft note for a Chat that can generate but not edit: no installed image Blueprint can
 * edit a picture (`editBlueprints`), so asks to change an image won't work until one is.
 * Renders nothing once an edit-capable Blueprint is installed.
 */
export function ChatEditNote({ className }: { className?: string }) {
  const blueprints = useStudioStore((s) => s.blueprints)
  const blueprintsLoaded = useStudioStore((s) => s.blueprintsLoaded)
  if (!blueprintsLoaded || editBlueprints(blueprints).length > 0) return null
  return (
    <Alert variant="info" role="note" className={cn("rounded-lg", className)}>
      <InfoIcon aria-hidden />
      <AlertDescription>
        Chat can make new pictures, but none of your Blueprints can edit one.
        Install a {editArchList()} Blueprint to change pictures in Chat.
      </AlertDescription>
    </Alert>
  )
}
