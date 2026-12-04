import type { NextConfig } from "next"

const nextConfig: NextConfig = {
  output: "export",
  // Memoizes components and hooks at build time, so the code doesn't add useMemo /
  // useCallback by hand (docs/contributing/coding-standards.md).
  reactCompiler: true,
}

export default nextConfig
