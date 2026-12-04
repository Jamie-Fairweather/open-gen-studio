import { Geist_Mono, Outfit } from "next/font/google"
import { cn } from "@/lib/utils"

const outfit = Outfit({ subsets: ["latin"], variable: "--font-sans" })
const outfitHeading = Outfit({ subsets: ["latin"], variable: "--font-heading" })
const geistMono = Geist_Mono({ subsets: ["latin"], variable: "--font-mono" })

/**
 * Font CSS variables for `<html>`. Shared by the root layout and `global-error` (which
 * replaces the layout and must load its own fonts) so each font is hosted once.
 */
export const fontVariables = cn(
  outfit.variable,
  outfitHeading.variable,
  geistMono.variable
)
