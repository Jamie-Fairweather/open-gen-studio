import { CircleAlertIcon } from "lucide-react"
import { HostErrorActions } from "@/components/shell/host-error-details"
import { Alert, AlertDescription, AlertTitle } from "@/components/ui/alert"
import { explainError } from "@/lib/explain-error"

/** First-run error alert (title + description). Shared by overlay steps. */
export function OnboardingErrorAlert({
  title,
  description,
}: {
  title: string
  description: string
}) {
  return (
    <Alert variant="error">
      <CircleAlertIcon />
      <AlertTitle>{title}</AlertTitle>
      <AlertDescription>{description}</AlertDescription>
    </Alert>
  )
}

/**
 * First-run alert for something the host reported: the error in plain words with a next
 * step, plus Open logs / Copy diagnostics, the same as a host error toast. `fallbackTitle`
 * says what was being done, for an error that is not a known kind.
 */
export function OnboardingHostErrorAlert({
  error,
  fallbackTitle,
}: {
  error: unknown
  fallbackTitle: string
}) {
  const explained = explainError(error, fallbackTitle)
  return (
    <Alert variant="error">
      <CircleAlertIcon />
      <AlertTitle>{explained.title}</AlertTitle>
      <AlertDescription>
        <p>
          {explained.message} {explained.action}
        </p>
        <HostErrorActions error={explained} />
      </AlertDescription>
    </Alert>
  )
}
