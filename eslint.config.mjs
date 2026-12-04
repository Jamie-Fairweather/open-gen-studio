import { defineConfig, globalIgnores } from "eslint/config"
import nextVitals from "eslint-config-next/core-web-vitals"
import nextTs from "eslint-config-next/typescript"
import jsdoc from "eslint-plugin-jsdoc"
import jsxA11y from "eslint-plugin-jsx-a11y"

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
    // The full jsx-a11y recommended set (eslint-config-next turns on only a handful). The
    // plugin itself is registered by eslint-config-next, so only the rules are added here.
    // `components` lets the rules see through our wrappers to the element they render.
    files: ["frontend/**/*.{ts,tsx}"],
    settings: {
      "jsx-a11y": {
        components: {
          Button: "button",
          Input: "input",
          Textarea: "textarea",
        },
      },
    },
    rules: jsxA11y.flatConfigs.recommended.rules,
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
    // A failed action must show, not vanish as an unhandled rejection: every promise is
    // awaited, returned, or given a rejection handler. `void` alone does not count. A call
    // whose function already shows its own failure ends in `.catch(() => {})` with a note
    // saying so (issues #50, #90).
    files: ["frontend/**/*.{ts,tsx}"],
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
    // An error the host or ComfyUI reported goes through `notifyHostError`: plain words, a
    // next step, Open logs and Copy diagnostics. `notifyError` is for the app's own
    // messages, so it never takes an error's raw text (issue #159).
    files: ["frontend/**/*.{ts,tsx}"],
    ignores: [
      "frontend/**/*.test.{ts,tsx}",
      "frontend/test/**",
      // Its own failures (opening logs, copying diagnostics) can't offer those buttons.
      "frontend/lib/host-error.ts",
    ],
    rules: {
      "no-restricted-syntax": [
        "error",
        {
          selector:
            "CallExpression[callee.name='notifyError'][arguments.0.type='ConditionalExpression']",
          message:
            "Show a caught error with notifyHostError(e, title), not notifyError(e.message).",
        },
        {
          selector:
            "CallExpression[callee.name='notifyError'][arguments.0.property.name='message']",
          message:
            "Show a caught error with notifyHostError(e, title), not notifyError(e.message).",
        },
        {
          selector:
            "CallExpression[callee.name='notifyError'][arguments.0.type='CallExpression'][arguments.0.callee.name=/^(errorMessage|errorText|String)$/]",
          message:
            "Show a caught error with notifyHostError(e, title), not notifyError(errorMessage(e)).",
        },
      ],
    },
  },
  {
    // Layers run one way: screens and the studio store use `lib/`, never the reverse, so
    // `lib/` stays free of React state and can be tested on its own (issue #88). The coss
    // primitives in `components/ui` hold no app state, so `lib/` may use them (the toast).
    files: ["frontend/lib/**/*.{ts,tsx}"],
    ignores: ["frontend/lib/**/*.test.{ts,tsx}"],
    rules: {
      "no-restricted-imports": [
        "error",
        {
          patterns: [
            {
              regex: "^(@/|(\\.\\./)+)components/(?!ui/)",
              message:
                "lib/ must not import screens or the studio store; move the code that needs them into components/.",
            },
          ],
        },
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
