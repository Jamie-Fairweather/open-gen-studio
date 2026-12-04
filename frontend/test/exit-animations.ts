/**
 * jsdom has no Web Animations API, so Base UI unmounts a closing popup at once. This makes
 * every element report one running animation that ends only on `finish()`, the way a
 * browser holds a closing dialog through its fade, so a test can look at it mid-close.
 * Call `restore()` when done.
 */
export function holdExitAnimations(): {
  finish: () => Promise<void>
  restore: () => void
} {
  let release: () => void = () => {}
  const finished = new Promise<void>((resolve) => {
    release = resolve
  })
  const proto = Element.prototype as Partial<Pick<Element, "getAnimations">>
  const original = proto.getAnimations
  proto.getAnimations = () => [{ finished } as unknown as Animation]
  return {
    finish: async () => {
      release()
      await finished
    },
    restore: () => {
      if (original) proto.getAnimations = original
      else delete proto.getAnimations
    },
  }
}
