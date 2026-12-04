import path from "node:path"
import { defineConfig } from "vitest/config"

const alias = {
  "@": path.resolve(import.meta.dirname, "frontend"),
}

const coverage = {
  provider: "v8" as const,
  reporter: ["text", "html"] as const,
  include: ["frontend/**/*.{ts,tsx}"],
  exclude: [
    "frontend/lib/generated/**",
    "frontend/components/ui/**",
    "frontend/**/*.d.ts",
    "frontend/next-env.d.ts",
    "frontend/next.config.ts",
    "frontend/**/*.{test,spec}.{ts,tsx}",
    "frontend/test/**",
    "frontend/**/index.ts",
    "frontend/.next/**",
  ],
  // A floor about half a point under the suite's numbers when it was set, so
  // `test:coverage` (and `check:full`) fail when tests are lost. Raise it when
  // coverage has really grown; never lower it to let a change through.
  thresholds: {
    statements: 96,
    branches: 93.5,
    functions: 92.5,
    lines: 97,
  },
}

export default defineConfig({
  resolve: { alias },
  test: {
    setupFiles: ["frontend/test/setup.ts"],
    coverage,
    projects: [
      {
        resolve: { alias },
        test: {
          name: "node",
          environment: "node",
          include: [
            "frontend/**/*.{test,spec}.ts",
            "scripts/**/*.{test,spec}.mjs",
          ],
          setupFiles: ["frontend/test/setup.ts"],
        },
      },
      {
        resolve: { alias },
        test: {
          name: "jsdom",
          environment: "jsdom",
          include: ["frontend/**/*.{test,spec}.tsx"],
          setupFiles: ["frontend/test/setup.ts"],
        },
      },
    ],
  },
})
