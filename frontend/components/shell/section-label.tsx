"use client"

import type React from "react"
import { cn } from "@/lib/utils"

/** Props for {@link SectionLabel}: the element to render, plus its usual props. */
export type SectionLabelProps = React.HTMLAttributes<HTMLElement> & {
  /** `p` by default; a heading when it titles a section, `span` inside a line. */
  as?: "p" | "span" | "h2" | "h3"
  /** Geist Mono, for list groups and the image info panel (DESIGN.md, Label). */
  mono?: boolean
}

/**
 * The small uppercase label that stamps a form or list section on a full page (DESIGN.md's
 * Label Stamp Rule): 11px, medium, `tracking-label`, Zinc Mute. One component so the size,
 * weight and letter-spacing can't drift apart again. Rail and panel titles stay sentence
 * case and don't use it.
 */
export function SectionLabel({
  as: Tag = "p",
  mono = false,
  className,
  ...props
}: SectionLabelProps): React.ReactElement {
  return (
    <Tag
      data-slot="section-label"
      className={cn(
        "text-2xs font-medium tracking-label text-muted-foreground uppercase",
        mono && "font-mono",
        className
      )}
      {...props}
    />
  )
}
