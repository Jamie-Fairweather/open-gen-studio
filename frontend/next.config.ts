import type { NextConfig } from "next"

const nextConfig: NextConfig = {
  output: "export",
  // Memoizes components and hooks at build time, so the code doesn't add useMemo /
  // useCallback by hand (docs/contributing/coding-standards.md).
  reactCompiler: true,
  // `next dev frontend` would otherwise write its own AGENTS.md into frontend/ when a
  // coding agent runs it. The repo-root AGENTS.md already carries Next's docs pointer,
  // and Next never edits that file because it isn't in the project folder.
  agentRules: false,
  experimental: {
    // Since 16.4 an upgrade reminder can stop `next dev` / `next build` when a coding
    // agent runs them. Dependabot already reports Next advisories, so turn it off.
    agentUpgrade: false,
  },
}

export default nextConfig
