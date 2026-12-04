/** The part of the Next router store actions use to change page. */
export type StudioRouter = { push: (path: string) => void }

let router: StudioRouter | null = null

/**
 * Hand store actions the app's router (`StudioBootstrap` does this once it mounts), or
 * `null` to let go of it. Until then, a page change asked for is dropped.
 */
export function bindStudioRouter(next: StudioRouter | null): void {
  router = next
}

/** Go to `path` (`/tools/image-to-prompt`, `/creator?edit=…`) through the bound router. */
export function pushStudioPath(path: string): void {
  router?.push(path)
}
