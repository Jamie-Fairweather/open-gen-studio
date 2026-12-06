"use client"

import { MessageSquareIcon, SearchIcon, StarIcon, XIcon } from "lucide-react"
import { useEffect, useState, type ReactNode } from "react"
import { Button } from "@/components/ui/button"
import {
  InputGroup,
  InputGroupAddon,
  InputGroupInput,
} from "@/components/ui/input-group"
import {
  Menu,
  MenuGroup,
  MenuGroupLabel,
  MenuPopup,
  MenuRadioGroup,
  MenuRadioItem,
  MenuTrigger,
} from "@/components/ui/menu"
import {
  Select,
  SelectItem,
  SelectPopup,
  SelectTrigger,
  SelectValue,
} from "@/components/ui/select"
import { Toggle, toggleVariants } from "@/components/ui/toggle"
import { WithTooltip } from "@/components/ui/tooltip"
import {
  GALLERY_CHAT_FILTERS,
  GALLERY_DATE_RANGES,
  NO_GALLERY_FILTER,
  isGalleryFiltered,
  withDateRange,
  type GalleryView,
} from "@/lib/gallery-filter"
import type {
  GalleryBlueprint,
  GalleryChatFilter,
  MediaCategory,
} from "@/lib/host"
import { cn } from "@/lib/utils"

/** How long typing pauses before the search runs. */
export const SEARCH_DEBOUNCE_MS = 250

type Option<V extends string> = { value: V; label: string }

const ALL_BLUEPRINTS: Option<string> = { value: "", label: "All Blueprints" }

/**
 * The "From chat" filter: a toolbar button (pressed while it narrows) whose menu shows
 * every image, only the ones Chat mode made, or every one but those.
 */
function ChatFilterMenu({
  value,
  onChange,
}: {
  value: GalleryChatFilter
  onChange: (value: GalleryChatFilter) => void
}) {
  const choice =
    GALLERY_CHAT_FILTERS.find((c) => c.value === value) ??
    GALLERY_CHAT_FILTERS[0]!
  const narrowed = choice.value !== "all"
  return (
    <Menu>
      <WithTooltip label={`From chat: ${choice.label}`}>
        <MenuTrigger
          className={toggleVariants({ size: "sm", variant: "outline" })}
          aria-label="From chat filter"
          data-pressed={narrowed ? "" : undefined}
        >
          <MessageSquareIcon
            className={narrowed ? "fill-current" : undefined}
          />
        </MenuTrigger>
      </WithTooltip>
      <MenuPopup align="end">
        <MenuGroup>
          <MenuGroupLabel>From chat</MenuGroupLabel>
          <MenuRadioGroup
            value={choice.value}
            onValueChange={(next: GalleryChatFilter) => onChange(next)}
          >
            {GALLERY_CHAT_FILTERS.map((c) => (
              <MenuRadioItem key={c.value} value={c.value} closeOnClick>
                {c.label}
              </MenuRadioItem>
            ))}
          </MenuRadioGroup>
        </MenuGroup>
      </MenuPopup>
    </Menu>
  )
}

/** Search box and filters for the gallery rail; every change goes through `onChange`. */
export type GalleryToolbarProps = {
  filter: GalleryView
  onChange: (filter: GalleryView) => void
  /** Blueprints the gallery holds images from; fetched each time the menu opens. */
  loadBlueprints?: () => Promise<GalleryBlueprint[]>
  /** Only Blueprints of this category are offered (the rail shows one tab's images). */
  category?: MediaCategory
  /** Extra control after the search box (e.g. the rail's Select button). */
  trailing?: ReactNode
  /**
   * `stacked` (the rail): search on one row, the Blueprint and date filters under it.
   * `inline` (full screen): both groups side by side, wrapping when the window is narrow.
   */
  layout?: "stacked" | "inline"
}

/**
 * Prompt search (runs as typing pauses), favourites, From chat, Blueprint and date filters
 * for the gallery rail, plus "Clear filters" while anything is narrowed.
 */
export function GalleryToolbar({
  filter,
  onChange,
  loadBlueprints,
  category,
  trailing,
  layout = "stacked",
}: GalleryToolbarProps) {
  const inline = layout === "inline"
  const query = filter.query ?? ""
  const [text, setText] = useState(query)
  // The search changed from outside (e.g. Clear filters): show it, or the pending
  // text would be searched again.
  const [shownQuery, setShownQuery] = useState(query)
  if (query !== shownQuery) {
    setShownQuery(query)
    setText(query)
  }
  const [blueprints, setBlueprints] = useState<GalleryBlueprint[] | null>(null)

  // Run the search once typing pauses. Other filters may change meanwhile; the
  // timer restarts with them, so the newest of each is sent.
  useEffect(() => {
    if (text === (filter.query ?? "")) return
    const timer = setTimeout(
      () => onChange({ ...filter, query: text }),
      SEARCH_DEBOUNCE_MS
    )
    return () => clearTimeout(timer)
  }, [text, filter, onChange])

  const refreshBlueprints = () => {
    if (!loadBlueprints) return
    loadBlueprints().then(setBlueprints, () => {
      // The menu still offers "All Blueprints"; nothing else to do.
    })
  }

  const blueprintOptions: Option<string>[] = [ALL_BLUEPRINTS]
  for (const bp of blueprints ?? []) {
    if (category && bp.category !== category) continue
    blueprintOptions.push({
      value: bp.id,
      label: `${bp.name} (${bp.count})`,
    })
  }
  const blueprintId = filter.blueprintId ?? ""
  let blueprintValue = blueprintOptions.find((o) => o.value === blueprintId)
  if (!blueprintValue) {
    // Picked before the list was (re)loaded: still show what is applied.
    blueprintValue = { value: blueprintId, label: blueprintId }
    blueprintOptions.push(blueprintValue)
  }

  const range = filter.since == null ? "any" : (filter.range ?? "any")
  const rangeValue =
    GALLERY_DATE_RANGES.find((r) => r.value === range) ??
    GALLERY_DATE_RANGES[0]!

  const filtered = isGalleryFiltered(filter)

  return (
    <div
      className={cn(
        "flex shrink-0 gap-2",
        inline
          ? "flex-wrap items-center px-4 py-3 sm:px-6"
          : "flex-col px-3 pb-3"
      )}
    >
      <div
        className={cn(
          "flex min-w-0 items-center gap-1.5",
          inline && "max-w-xl min-w-64 flex-[2_1_20rem]"
        )}
      >
        <InputGroup className="min-w-0 flex-1">
          <InputGroupAddon>
            <SearchIcon aria-hidden />
          </InputGroupAddon>
          <InputGroupInput
            type="search"
            size="sm"
            value={text}
            placeholder="Search prompts"
            aria-label="Search prompts"
            onChange={(e) => setText(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "Enter") {
                onChange({ ...filter, query: text })
              } else if (e.key === "Escape" && text) {
                e.stopPropagation()
                setText("")
              }
            }}
          />
          {text ? (
            <InputGroupAddon align="inline-end">
              <Button
                type="button"
                size="icon-xs"
                variant="ghost"
                aria-label="Clear search"
                onClick={() => setText("")}
              >
                <XIcon />
              </Button>
            </InputGroupAddon>
          ) : null}
        </InputGroup>
        <WithTooltip label="Favourites only">
          <Toggle
            size="sm"
            variant="outline"
            aria-label="Favourites only"
            pressed={Boolean(filter.favoritesOnly)}
            onPressedChange={(pressed) =>
              onChange({ ...filter, favoritesOnly: pressed })
            }
          >
            <StarIcon
              className={filter.favoritesOnly ? "fill-current" : undefined}
            />
          </Toggle>
        </WithTooltip>
        <ChatFilterMenu
          value={filter.chat ?? "all"}
          onChange={(chat) => onChange({ ...filter, chat })}
        />
        {trailing}
      </div>

      <div
        className={cn(
          "flex min-w-0 items-center gap-1.5",
          inline && "max-w-md min-w-64 flex-[1_1_16rem]"
        )}
      >
        <Select
          items={blueprintOptions}
          value={blueprintValue}
          onOpenChange={(open) => {
            if (open) refreshBlueprints()
          }}
          onValueChange={(item) => {
            if (item) onChange({ ...filter, blueprintId: item.value || null })
          }}
        >
          <SelectTrigger
            size="sm"
            className="min-w-0 flex-1"
            aria-label="Filter by Blueprint"
          >
            <SelectValue />
          </SelectTrigger>
          <SelectPopup alignItemWithTrigger={false}>
            {blueprintOptions.map((o) => (
              <SelectItem key={o.value} value={o}>
                {o.label}
              </SelectItem>
            ))}
          </SelectPopup>
        </Select>

        <Select
          items={GALLERY_DATE_RANGES}
          value={rangeValue}
          onValueChange={(item) => {
            if (item) onChange(withDateRange(filter, item.value))
          }}
        >
          <SelectTrigger
            size="sm"
            className="w-auto min-w-0 shrink-0"
            aria-label="Filter by date"
          >
            <SelectValue />
          </SelectTrigger>
          <SelectPopup alignItemWithTrigger={false}>
            {GALLERY_DATE_RANGES.map((r) => (
              <SelectItem key={r.value} value={r}>
                {r.label}
              </SelectItem>
            ))}
          </SelectPopup>
        </Select>
      </div>

      {filtered ? (
        <div
          className={cn(
            "flex items-center text-xs text-muted-foreground",
            inline ? "gap-3" : "justify-between"
          )}
        >
          <span>Showing matching images</span>
          <Button
            type="button"
            size="xs"
            variant="link"
            className="h-auto px-0"
            onClick={() => {
              setText("")
              onChange(NO_GALLERY_FILTER)
            }}
          >
            Clear filters
          </Button>
        </div>
      ) : null}
    </div>
  )
}
