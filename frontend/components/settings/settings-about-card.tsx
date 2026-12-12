"use client"

import { ClipboardCopyIcon, ScrollTextIcon } from "lucide-react"
import { useEffect, useState } from "react"
import { Button } from "@/components/ui/button"
import {
  APP_LEGAL,
  APP_LEGAL_PRIVACY_URL,
  APP_LEGAL_TERMS_URL,
  APP_VERSION_FALLBACK,
  MODEL_LICENSE_NOTICES,
} from "@/lib/legal"
import { LicenseLine } from "@/components/catalog/license-info"
import {
  getImageCheckLicense,
  isTauri,
  openExternalUrl,
  type ModelLicense,
} from "@/lib/host"
import { copyDiagnostics, openLogs, notifyHostError } from "@/lib/host-error"
import { SettingsUpdates } from "./settings-updates"

function LegalLink({ label, href }: { label: string; href: string }) {
  return (
    <button
      type="button"
      className="text-xs text-primary underline-offset-2 hover:underline"
      onClick={() => {
        void openExternalUrl(href).catch((e) =>
          notifyHostError(e, "Could not open browser")
        )
      }}
    >
      {label}
    </button>
  )
}

/**
 * The image safety check's classifier and its license: it installs with Official
 * Blueprints and is never picked anywhere, so this is where its license shows. Nothing
 * when the host can't say (outside the desktop app).
 */
function ImageCheckLicense() {
  const [license, setLicense] = useState<ModelLicense | null>(null)
  useEffect(() => {
    let cancelled = false
    getImageCheckLicense().then(
      (next) => {
        if (!cancelled) setLicense(next)
      },
      // Only an extra line: About works the same without it.
      () => {}
    )
    return () => {
      cancelled = true
    }
  }, [])
  if (!license) return null
  return (
    <div className="mt-2 text-xs text-muted-foreground">
      <p>
        The image safety check uses Falconsai&apos;s nsfw_image_detection model:
      </p>
      <LicenseLine license={license} className="text-xs" />
    </div>
  )
}

/** The running app's version from Tauri, or the build's own outside the desktop app. */
async function readAppVersion(): Promise<string> {
  if (!isTauri()) return APP_VERSION_FALLBACK
  const { getVersion } = await import("@tauri-apps/api/app")
  return getVersion()
}

/** Owns About: live Tauri version (fallback if IPC fails), legal/external links, and the logs folder and diagnostics for bug reports. */
export function SettingsAboutCard() {
  const [version, setVersion] = useState<string | null>(null)

  useEffect(() => {
    let cancelled = false
    readAppVersion().then(
      (next) => {
        if (!cancelled) setVersion(next)
      },
      () => {
        if (!cancelled) setVersion(APP_VERSION_FALLBACK)
      }
    )
    return () => {
      cancelled = true
    }
  }, [])

  return (
    <div className="rounded-xl border p-4">
      <p className="font-medium">About</p>
      <p className="mt-1 text-xs text-muted-foreground">
        {APP_LEGAL.name}
        {version ? ` · v${version}` : ""}
      </p>
      {isTauri() ? <SettingsUpdates /> : null}
      <p className="mt-2 text-xs text-muted-foreground">
        © {APP_LEGAL.operator}. Licensed under {APP_LEGAL.licenseName}.
      </p>
      <div className="mt-3 flex flex-wrap items-center gap-x-3 gap-y-2">
        <LegalLink label="Privacy Policy" href={APP_LEGAL_PRIVACY_URL} />
        <LegalLink label="Terms of Use" href={APP_LEGAL_TERMS_URL} />
        <LegalLink label="License" href={APP_LEGAL.licenseUrl} />
        <LegalLink label="GitHub" href={APP_LEGAL.githubUrl} />
      </div>
      <div className="mt-3 border-t pt-3">
        <p className="text-xs font-medium">Model licenses</p>
        <p className="mt-1 text-xs text-muted-foreground">
          Each Official Blueprint, LoRA, upscaler, ControlNet and Prompt Tools
          model shows its license where you pick or download it.
        </p>
        <ImageCheckLicense />
        <p className="mt-2 text-xs text-muted-foreground">
          Some licenses ask for a notice here:
        </p>
        <ul className="mt-2 flex flex-col gap-2" aria-label="Model notices">
          {MODEL_LICENSE_NOTICES.map((notice) => (
            <li key={notice.model} className="text-xs text-muted-foreground">
              <p>{notice.text}</p>
              <LegalLink
                label={`${notice.model} licensing`}
                href={notice.url}
              />
            </li>
          ))}
        </ul>
      </div>
      {isTauri() ? (
        <div className="mt-3 flex flex-wrap gap-2">
          <Button
            type="button"
            size="sm"
            variant="outline"
            onClick={() => {
              // openLogs shows its own failure.
              openLogs().catch(() => {})
            }}
          >
            <ScrollTextIcon />
            Open logs folder
          </Button>
          <Button
            type="button"
            size="sm"
            variant="outline"
            onClick={() => {
              // copyDiagnostics shows its own failure.
              copyDiagnostics().catch(() => {})
            }}
          >
            <ClipboardCopyIcon />
            Copy diagnostics
          </Button>
        </div>
      ) : null}
    </div>
  )
}
