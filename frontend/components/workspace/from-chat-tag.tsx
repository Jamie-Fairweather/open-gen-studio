import { MessageSquareIcon } from "lucide-react"
import { cn } from "@/lib/utils"

/**
 * The small "From chat" tag on a picture Chat mode made: on its gallery tile and in the
 * Image info panel. An opaque popover chip, so it reads over any picture.
 */
export function FromChatTag({ className }: { className?: string }) {
  return (
    <span
      data-slot="from-chat-tag"
      className={cn(
        "inline-flex items-center gap-1 rounded border border-border/60 bg-popover px-1.5 py-0.5 font-mono text-3xs font-semibold tracking-label text-popover-foreground uppercase shadow-sm",
        className
      )}
    >
      <MessageSquareIcon aria-hidden className="size-3" />
      From chat
    </span>
  )
}
