export type PackType = 'behavior' | 'resource'
export type ConnectionType = 'local' | 'sftp'

export interface Dependency {
  id: string
  version: string
  minecraft: boolean
  beta: boolean
}

export interface Subpack {
  folderName: string
  name: string
  memoryTier: number | null
}

export interface Addon {
  id: string
  uuid: string
  name: string
  description: string
  version: number[]
  packType: PackType
  development: boolean
  path: string
  folderName: string
  iconPath: string | null
  minEngineVersion: number[]
  author: string
  url: string
  license: string
  formatVersion: string
  dependencies: Dependency[]
  subpacks: Subpack[]
  capabilities: string[]
  isDefault: boolean
  compatible: boolean
  missingDependencies: string[]
  betaApiDependencies: string[]
  duplicateOf: string | null
  /** World the pack is stored inside (worlds/<world>/behavior_packs), or null for server-wide packs. */
  world: string | null
}

export interface World {
  name: string
  behavior: string[]
  resource: string[]
  /** Selected subpack folder per pack UUID. */
  subpacks: Record<string, string>
}

export interface Snapshot {
  configured: boolean
  connectionType: ConnectionType
  location: string
  serverFound: boolean
  addons: Addon[]
  worlds: World[]
  warnings: string[]
  properties: Record<string, string>
  serverVersion: string | null
  deleteStates: Record<string, string>
}

export interface Settings {
  connectionType: ConnectionType
  serverPath: string
  sftpHost: string
  sftpPort: number
  sftpUsername: string
  sftpHasPassword: boolean
  sftpKeyFile: string
  sftpRemotePath: string
  sftpTimeout: number
  sftpStatusHost: string
  theme: 'dark' | 'light' | 'system'
  autoEnableAfterImport: boolean
  checkForUpdates: boolean
  defaultPacksDetected: boolean
  defaultPackUuids: string[]
  configured: boolean
  location: string
  configPath: string
}

export interface ConnectionInput {
  connectionType: ConnectionType
  serverPath: string
  sftpHost: string
  sftpPort: number
  sftpUsername: string
  sftpPassword: string | null
  sftpKeyFile: string
  sftpRemotePath: string
  sftpTimeout: number
  sftpStatusHost: string
}

export interface ServerStatus {
  state: 'unconfigured' | 'missing' | 'running' | 'stopped' | ''
  ping: {
    motd: string
    version: string
    players: number
    maxPlayers: number
    levelName: string
    gamemode: string
    latencyMs: number
  } | null
  error: string | null
}

export interface ImportEvent {
  message: string | null
  progress: number
  step: { label: string; current: number; total: number } | null
  log: string | null
}

export interface ImportedPack {
  name: string
  uuid: string
  path: string
  packType: PackType
  development: boolean
  version: number[]
  updatedFrom: number[] | null
  source: string
}

export interface ImportReport {
  imported: ImportedPack[]
  warnings: string[]
  errors: string[]
  log: string[]
}

export interface UpdateInfo {
  currentVersion: string
  latestVersion: string
  releaseUrl: string
  releaseNotes: string
  updateAvailable: boolean
}

export interface AppError {
  code: string
  message: string
}
