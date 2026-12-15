import { buildManifest, IMPOSSIBLE, setupManifest, StartSdk, VersionGraph, VersionInfo } from '@start9labs/start-sdk'

const repo = 'https://github.com/toddsmith456/Todd-s-Cordn-Coordinator-'
const definition = setupManifest({
  id: 'cordn',
  title: 'Cordn Coordinator',
  license: 'MIT',
  packageRepo: repo,
  upstreamRepo: repo,
  marketingUrl: repo,
  donationUrl: null,
  description: {
    short: 'MLS delivery over Nostr relays',
    long: 'Stores key packages, welcomes and encrypted group messages. Connects outbound to Nostr relays; no web interface or incoming port is required.',
  },
  volumes: ['data'],
  images: { cordn: { source: { ociLayout: { path: 'oci' } }, arch: ['x86_64', 'aarch64'] } },
})
const sdk = StartSdk.of().withManifest(definition).build(true)
const versions = VersionGraph.of({
  current: VersionInfo.of({
    version: '0.5.20:0' as const,
    releaseNotes: { en_US: 'Initial StartOS package with persistent identity and SQLite storage.' },
    migrations: { up: async () => {}, down: IMPOSSIBLE },
  }),
  other: [],
})
const dependencies = sdk.Dependencies.of()
export const manifest = buildManifest({ versionGraph: versions, manifest: definition, dependencies, i18n: { defaultLang: 'en_US' } })
export const actions = sdk.Actions.of()
export const { createBackup, restoreInit } = sdk.setupBackups(['data'])
export const init = sdk.setupInit(restoreInit, versions, actions, dependencies)
export const uninit = sdk.setupUninit(versions)
export const main = sdk.setupMain(async ({ effects }) => {
  const container = sdk.SubContainer.of(effects, { imageId: 'cordn' },
    sdk.Mounts.of().mountVolume({ volume: sdk.volumes.data, subpath: null, mountpoint: '/data', readonly: false }), 'cordn')
  return sdk.Daemons.of(effects).addDaemon('coordinator', {
    subcontainer: container,
    exec: { command: ['/usr/local/bin/run.sh'] },
    ready: {
      display: 'Local coordinator',
      fn: () => sdk.healthCheck.runHealthScript(['/bin/sh', '-c',
        'test -s /data/cordn.sqlite && test -s /data/identity.hex && grep -qx cordn-server /proc/[0-9]*/comm'], container,
        { message: () => 'Process and storage present. Relay delivery unverified.' }),
    },
    requires: [],
  })
})
