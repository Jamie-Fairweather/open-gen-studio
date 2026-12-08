/**
 * Classes for a thin, themed scroll bar on a native scrolling element such as a
 * `<textarea>`, where the coss `ScrollArea` can't wrap the content. Matches the
 * ScrollArea look: a slim, rounded thumb in the foreground colour at low opacity and
 * no track.
 */
export const THIN_SCROLLBAR = [
  "[scrollbar-width:thin] [scrollbar-color:color-mix(in_oklab,var(--foreground)_20%,transparent)_transparent]",
  "[&::-webkit-scrollbar]:w-1.5 [&::-webkit-scrollbar]:bg-transparent",
  "[&::-webkit-scrollbar-thumb]:rounded-full [&::-webkit-scrollbar-thumb]:bg-foreground/20",
  "[&::-webkit-scrollbar-track]:bg-transparent",
].join(" ")
