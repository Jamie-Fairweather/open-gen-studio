import axe from "axe-core"
import { expect } from "vitest"

/**
 * Rules that can't work, or don't apply, when one component renders alone in jsdom:
 * jsdom has no layout or computed colours (contrast lives in `app/contrast.test.ts`), and
 * a component under test is not a whole page with landmarks and an `<h1>`.
 */
const OFF_IN_JSDOM = [
  "color-contrast",
  "region",
  "landmark-one-main",
  "page-has-heading-one",
] as const

/**
 * Runs axe-core over `node` (default: the whole document, so portalled dialogs count) and
 * returns its violations. `disable` switches off extra rules for one check; say why there.
 */
export async function axeViolations(
  node: Element = document.body,
  { disable = [] }: { disable?: string[] } = {}
): Promise<axe.Result[]> {
  const rules = Object.fromEntries(
    [...OFF_IN_JSDOM, ...disable].map((id) => [id, { enabled: false }])
  )
  const results = await axe.run(node, { rules })
  return results.violations
}

/** One readable line per failing element, so a failure says what and where. */
function describeViolations(violations: axe.Result[]): string[] {
  return violations.flatMap((v) =>
    v.nodes.map((n) => `${v.id} (${v.help}): ${n.target.join(" ")}`)
  )
}

/** Fails the test, listing each problem, when axe finds a violation in `node`. */
export async function expectNoAxeViolations(
  node?: Element,
  options?: { disable?: string[] }
): Promise<void> {
  expect(describeViolations(await axeViolations(node, options))).toEqual([])
}
