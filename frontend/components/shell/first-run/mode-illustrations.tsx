import { cn } from "@/lib/utils"

/** A picture placeholder: a framed sky with a sun and a hill, in theme colours. */
function PictureMark({
  x,
  y,
  w,
  h,
}: {
  x: number
  y: number
  w: number
  h: number
}) {
  return (
    <g>
      <rect
        x={x}
        y={y}
        width={w}
        height={h}
        rx={3}
        className="fill-muted stroke-border"
        strokeWidth={0.75}
      />
      <circle
        cx={x + w * 0.72}
        cy={y + h * 0.3}
        r={Math.min(w, h) * 0.1}
        className="fill-primary"
      />
      <path
        d={`M${x} ${y + h * 0.82} L${x + w * 0.32} ${y + h * 0.5} L${x + w * 0.55} ${y + h * 0.72} L${x + w * 0.75} ${y + h * 0.58} L${x + w} ${y + h * 0.8} L${x + w} ${y + h - 3} Q${x + w} ${y + h} ${x + w - 3} ${y + h} L${x + 3} ${y + h} Q${x} ${y + h} ${x} ${y + h - 3} Z`}
        className="fill-muted-foreground/35"
      />
    </g>
  )
}

/** A line of placeholder text. */
function TextLine({
  x,
  y,
  w,
  className,
}: {
  x: number
  y: number
  w: number
  className?: string
}) {
  return (
    <rect
      x={x}
      y={y}
      width={w}
      height={2.5}
      rx={1.25}
      className={cn("fill-muted-foreground/45", className)}
    />
  )
}

/** The window frame both drawings sit in: a stage with a titlebar strip. */
function WindowFrame({ children }: { children: React.ReactNode }) {
  return (
    <>
      <rect
        x={0.5}
        y={0.5}
        width={159}
        height={99}
        rx={6}
        className="fill-background stroke-border"
        strokeWidth={1}
      />
      <path
        d="M0.5 10 V6.5 Q0.5 0.5 6.5 0.5 H153.5 Q159.5 0.5 159.5 6.5 V10 Z"
        className="fill-popover"
      />
      <line
        x1={0.5}
        y1={10}
        x2={159.5}
        y2={10}
        className="stroke-border"
        strokeWidth={0.75}
      />
      {children}
    </>
  )
}

/**
 * Chat mode, drawn: a chat list, a message bubble, a reply with a picture and the text
 * box. Decorative: the card's name and description say what it is.
 */
export function ChatModeIllustration({ className }: { className?: string }) {
  return (
    <svg
      viewBox="0 0 160 100"
      aria-hidden
      focusable="false"
      className={cn("h-auto w-full", className)}
    >
      <WindowFrame>
        <rect x={1} y={10.5} width={34} height={89} className="fill-popover" />
        <rect
          x={5}
          y={15}
          width={26}
          height={6}
          rx={2}
          className="fill-accent"
        />
        <TextLine x={7} y={17} w={16} />
        <TextLine x={7} y={27} w={20} />
        <TextLine x={7} y={35} w={14} />
        <TextLine x={7} y={43} w={18} />

        <rect
          x={98}
          y={16}
          width={54}
          height={11}
          rx={5.5}
          className="fill-muted"
        />
        <TextLine x={104} y={20.25} w={40} className="fill-foreground/60" />

        <TextLine x={44} y={33} w={36} />
        <PictureMark x={44} y={39} w={46} h={34} />

        <rect
          x={42}
          y={81}
          width={110}
          height={12}
          rx={6}
          className="fill-card stroke-border"
          strokeWidth={0.75}
        />
        <TextLine x={48} y={85.75} w={44} />
        <circle cx={145.5} cy={87} r={3.5} className="fill-primary" />
      </WindowFrame>
    </svg>
  )
}

/**
 * Studio mode, drawn: the settings rail, a picture on the stage, the prompt card with
 * Generate, and the Gallery rail. Decorative, like `ChatModeIllustration`.
 */
export function StudioModeIllustration({ className }: { className?: string }) {
  const sliders = [18, 30, 42, 54]
  const thumbs = [
    [128, 16],
    [142, 16],
    [128, 30],
    [142, 30],
    [128, 44],
    [142, 44],
  ] as const
  return (
    <svg
      viewBox="0 0 160 100"
      aria-hidden
      focusable="false"
      className={cn("h-auto w-full", className)}
    >
      <WindowFrame>
        <rect x={1} y={10.5} width={32} height={89} className="fill-popover" />
        {sliders.map((y, i) => (
          <g key={y}>
            <TextLine x={5} y={y - 4} w={12} />
            <rect
              x={5}
              y={y}
              width={24}
              height={2}
              rx={1}
              className="fill-muted"
            />
            <circle
              cx={9 + ((i * 7) % 18)}
              cy={y + 1}
              r={2.25}
              className="fill-primary"
            />
          </g>
        ))}

        <PictureMark x={52} y={15} w={56} h={44} />

        <rect
          x={42}
          y={66}
          width={76}
          height={27}
          rx={8}
          className="fill-card stroke-border"
          strokeWidth={0.75}
        />
        <TextLine x={48} y={72} w={50} />
        <TextLine x={48} y={78} w={34} />
        <rect
          x={96}
          y={83}
          width={18}
          height={6.5}
          rx={3.25}
          className="fill-primary"
        />

        <rect
          x={124}
          y={10.5}
          width={35}
          height={89}
          className="fill-popover"
        />
        {thumbs.map(([x, y]) => (
          <rect
            key={`${x}-${y}`}
            x={x}
            y={y}
            width={12}
            height={12}
            rx={2}
            className="fill-muted"
          />
        ))}
      </WindowFrame>
    </svg>
  )
}
