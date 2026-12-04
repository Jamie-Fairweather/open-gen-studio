"use client"

import { useState } from "react"
import { OnboardingErrorAlert } from "@/components/shell/onboarding-error-alert"
import { useStudioStore } from "@/components/studio/store"
import { Button } from "@/components/ui/button"
import { Input } from "@/components/ui/input"
import { openExternalUrl, setProviderToken } from "@/lib/host"
import { OnboardingStepFrame, useStageBusy } from "./step-frame"

const HF_TOKENS_URL =
  "https://huggingface.co/settings/tokens/new?preset=read-only"

/** Hugging Face step: optionally save a read-only token (fewer throttled downloads), or skip. */
export function HfStep({
  onDone,
  onBack,
}: {
  /** The token is saved, or the user skipped: go on to Install. */
  onDone: () => Promise<void>
  onBack: () => void
}) {
  const stageBusy = useStageBusy()
  const refreshProviderTokenStatus = useStudioStore(
    (s) => s.refreshProviderTokenStatus
  )
  const [token, setToken] = useState("")
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState<string | null>(null)

  async function save() {
    const trimmed = token.trim()
    if (!trimmed) return
    setBusy(true)
    setError(null)
    try {
      await setProviderToken("huggingFace", trimmed)
      await refreshProviderTokenStatus()
      setToken("")
      await onDone()
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setBusy(false)
    }
  }

  return (
    <OnboardingStepFrame
      step="hf"
      title="Hugging Face token"
      onBack={onBack}
      backDisabled={busy}
      primary={
        <div className="flex flex-col gap-2 sm:flex-row">
          <Button
            type="button"
            variant="outline"
            disabled={busy || stageBusy}
            onClick={() => void onDone()}
          >
            Skip for now
          </Button>
          <Button
            type="button"
            disabled={!token.trim() || busy || stageBusy}
            onClick={() => void save()}
          >
            {busy ? "Saving…" : "Save and continue"}
          </Button>
        </div>
      }
    >
      <div className="flex flex-col gap-3">
        <p className="text-center text-sm text-muted-foreground">
          Optional — a Hugging Face token helps avoid download throttling. You
          can skip this and add one later in Settings.
        </p>
        <Input
          type="password"
          autoComplete="off"
          spellCheck={false}
          placeholder="hf_…"
          value={token}
          onChange={(e) => setToken(e.target.value)}
          aria-label="Hugging Face access token"
        />
        <button
          type="button"
          className="text-left text-xs text-primary underline-offset-2 hover:underline"
          onClick={() => void openExternalUrl(HF_TOKENS_URL)}
        >
          Create a read-only token on Hugging Face
        </button>
        {error ? (
          <OnboardingErrorAlert
            title="Could not save token"
            description={error}
          />
        ) : null}
      </div>
    </OnboardingStepFrame>
  )
}
