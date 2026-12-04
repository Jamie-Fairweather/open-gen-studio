import { defineConfig, globalIgnores } from "eslint/config"
import nextVitals from "eslint-config-next/core-web-vitals"
import nextTs from "eslint-config-next/typescript"
import jsdoc from "eslint-plugin-jsdoc"

const eslintConfig = defineConfig([
  ...nextVitals,
  ...nextTs,
  {
    settings: {
      next: {
        rootDir: "frontend/",
      },
    },
  },
  {
    files: ["frontend/lib/**/*.{ts,tsx}", "frontend/components/**/*.{ts,tsx}"],
    ignores: ["frontend/lib/generated/**", "frontend/components/ui/**"],
    plugins: { jsdoc },
    settings: {
      jsdoc: { mode: "typescript" },
    },
    rules: {
      "jsdoc/require-jsdoc": [
        "error",
        {
          publicOnly: true,
          enableFixer: false,
          require: {
            ArrowFunctionExpression: true,
            ClassDeclaration: true,
            FunctionDeclaration: true,
            FunctionExpression: true,
            MethodDefinition: false,
          },
          contexts: [
            "TSTypeAliasDeclaration",
            "TSInterfaceDeclaration",
            "TSEnumDeclaration",
          ],
        },
      ],
      "jsdoc/require-description": "error",
    },
  },
  {
    // A failed action must show, not vanish as an unhandled rejection: every promise in
    // these files is awaited, returned, or given a rejection handler. `void` alone does
    // not count. Type-aware, so it runs only on the files listed here (issue #50).
    files: [
      "frontend/app/(studio)/settings/page.tsx",
      "frontend/components/studio/bootstrap/startup-hydrate.ts",
      "frontend/components/studio/slices/refine.ts",
      "frontend/components/settings/settings-panel.tsx",
      "frontend/components/dialogs/token-dialog.tsx",
      "frontend/components/dialogs/gpu-vendor-dialog.tsx",
      "frontend/components/tools/tool-model-gate.tsx",
      "frontend/components/tools/tool-result-actions.tsx",
      "frontend/components/jobs/job-queue-expand-dialog.tsx",
      "frontend/components/libraries/downloads-panel.tsx",
    ],
    languageOptions: {
      parserOptions: {
        projectService: true,
        tsconfigRootDir: import.meta.dirname,
      },
    },
    rules: {
      "@typescript-eslint/no-floating-promises": [
        "error",
        { ignoreVoid: false },
      ],
    },
  },
  {
    // Tests often name a mock's parameters only to type it (`vi.fn((_id:
    // string) => ...)`); a leading underscore marks them as unused on purpose.
    files: ["frontend/**/*.test.{ts,tsx}", "frontend/test/**/*.{ts,tsx}"],
    rules: {
      "@typescript-eslint/no-unused-vars": [
        "warn",
        { argsIgnorePattern: "^_" },
      ],
    },
  },
  // Override default ignores of eslint-config-next.
  globalIgnores([
    // Default ignores of eslint-config-next:
    ".next/**",
    "frontend/.next/**",
    "out/**",
    "frontend/out/**",
    "build/**",
    "frontend/next-env.d.ts",
    "backend/**",
    // Specta / tauri-specta generated bindings
    "frontend/lib/generated/**",
    "graphify-out/**",
    ".cursor/**",
    ".github/**",
    ".vscode/**",
    ".husky/**",
    ".impeccable/**",
  ]),
])

export default eslintConfig
