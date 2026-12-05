import "./globals.css"
import { fontVariables } from "./fonts"
import { NativeChrome } from "@/components/shell"
import { DataDirMoveOverlay } from "@/components/shell/data-dir-move-overlay"
import { FirstRunOverlay } from "@/components/shell/first-run-overlay"
import { StartupOverlay } from "@/components/shell/startup-overlay"
import { UpdateDialog } from "@/components/shell/update-dialog"
import { AnchoredToastProvider, ToastProvider } from "@/components/ui/toast"
import { TooltipProvider } from "@/components/ui/tooltip"
import { cn } from "@/lib/utils"

export default function RootLayout({
  children,
}: Readonly<{
  children: React.ReactNode
}>) {
  return (
    <html lang="en" className={cn("dark antialiased", fontVariables)}>
      <body className="font-sans">
        <NativeChrome />
        <TooltipProvider>
          <ToastProvider position="bottom-right">
            <AnchoredToastProvider>{children}</AnchoredToastProvider>
          </ToastProvider>
        </TooltipProvider>
        <StartupOverlay />
        <FirstRunOverlay />
        <DataDirMoveOverlay />
        <UpdateDialog />
      </body>
    </html>
  )
}
