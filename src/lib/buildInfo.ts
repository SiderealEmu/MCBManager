// Filled in by vite.config.ts at build time.
declare const __BUILD_INFO__: { version: string; number: string; commit: string; date: string }

export const buildInfo = __BUILD_INFO__

/** e.g. "build 42 (1b022da)", or "dev build (1b022da)" for a local build. */
export function buildLabel(): string {
  const { number, commit } = buildInfo
  if (number) return commit ? `build ${number} (${commit})` : `build ${number}`
  return commit ? `dev build (${commit})` : 'dev build'
}

/** e.g. "v2.0.0 · build 42 (1b022da)". */
export function versionLabel(): string {
  return `v${buildInfo.version} · ${buildLabel()}`
}
