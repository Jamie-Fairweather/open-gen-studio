/** Public legal / product links shown in Settings → About. */

export const APP_LEGAL = {
  name: "Open Gen Studio",
  operator: "Jamie Fairweather",
  licenseName: "Elastic License 2.0",
  licenseUrl: "https://www.elastic.co/licensing/elastic-license",
  githubUrl: "https://github.com/Jamie-Fairweather/open-gen-studio",
  /** Deployed marketing site (must match Partner Center privacy URL). */
  siteOrigin: "https://opengen.studio",
  privacyPath: "/privacy",
  termsPath: "/terms",
} as const

export const APP_LEGAL_PRIVACY_URL = `${APP_LEGAL.siteOrigin}${APP_LEGAL.privacyPath}`
export const APP_LEGAL_TERMS_URL = `${APP_LEGAL.siteOrigin}${APP_LEGAL.termsPath}`

/** Shown when Tauri `getVersion` is unavailable (e.g. browser-only tests). */
export const APP_VERSION_FALLBACK = "0.6.0-rc.1"

/** A notice a model's license asks the app to show, word for word (Settings → About). */
export type ModelLicenseNotice = {
  /** The model it is for. */
  model: string
  /** The notice text, exactly as the license gives it. */
  text: string
  /** Where to read more. */
  url: string
}

/** Notices model licenses require. Krea 2's license asks for this one wherever Krea 2 ships. */
export const MODEL_LICENSE_NOTICES: readonly ModelLicenseNotice[] = [
  {
    model: "Krea 2",
    text: "Krea 2 is licensed under the Krea 2 Community License Agreement. For more information, visit https://krea.ai/krea-2-licensing.",
    url: "https://krea.ai/krea-2-licensing",
  },
]
