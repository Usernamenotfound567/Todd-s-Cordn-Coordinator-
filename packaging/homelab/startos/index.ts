import {
  buildManifest,
  IMPOSSIBLE,
  setupManifest,
  StartSdk,
  VersionGraph,
  VersionInfo,
} from '@start9labs/start-sdk';

const repo = 'https://github.com/toddsmith456/Todd-s-Cordn-Coordinator-';
const definition = setupManifest({
  id: 'cordn',
  title: 'Cordn Coordinator',
  license: 'MIT',
  packageRepo: repo,
  upstreamRepo: repo,
  marketingUrl: repo,
  donationUrl: null,
  description: {
    short: 'Manage MLS delivery coordinators in your browser',
    long: 'Create up to five coordinators, manage relays, copy public identities and transfer encrypted setups from the web console.',
  },
  volumes: ['data'],
  images: { cordn: { source: { ociLayout: { path: 'oci' } }, arch: ['x86_64', 'aarch64'] } },
});
const sdk = StartSdk.of().withManifest(definition).build(true);
const versions = VersionGraph.of({
  current: VersionInfo.of({
    version: '0.5.20:1' as const,
    releaseNotes: {
      en_US: 'Web console, service access key, multi-instance management and encrypted transfers.',
    },
    migrations: { up: async () => {}, down: IMPOSSIBLE },
  }),
  other: [],
});
const dependencies = sdk.Dependencies.of();
export const manifest = buildManifest({
  versionGraph: versions,
  manifest: definition,
  dependencies,
  i18n: { defaultLang: 'en_US' },
});
const ui = sdk.setupInterfaces(async ({ effects }) => {
  const origin = await sdk.MultiHost.of(effects, 'console').bindPort(8080, { protocol: 'http' });
  const consoleUi = sdk.createInterface(effects, {
    name: 'Cordn Console',
    id: 'console',
    type: 'ui',
    description: 'Manage your coordinators',
    masked: false,
    schemeOverride: null,
    username: null,
    path: '/',
    query: {},
  });
  return [await origin.export([consoleUi])];
});
export const actions = sdk.Actions.of().addAction(
  sdk.Action.withoutInput(
    'console-key',
    async () => ({
      name: 'Show console key',
      description: 'Reveal the administrator credential for the Cordn console.',
      warning: null,
      allowedStatuses: 'any',
      group: null,
      visibility: 'enabled',
    }),
    async () => ({
      version: '1',
      title: 'Console key',
      message: 'Use this key only in your trusted Cordn console.',
      result: {
        type: 'single',
        value: String(await sdk.volumes.data.readFile('admin.token', 'utf8')),
        masked: true,
        copyable: true,
        qr: false,
        launchable: false,
      },
    }),
  ),
);
export const { createBackup, restoreInit } = sdk.setupBackups(['data']);
export const init = sdk.setupInit(restoreInit, versions, ui, actions, dependencies);
export const uninit = sdk.setupUninit(versions);
export const main = sdk.setupMain(async ({ effects }) => {
  const container = sdk.SubContainer.of(
    effects,
    { imageId: 'cordn' },
    sdk.Mounts.of().mountVolume({
      volume: sdk.volumes.data,
      subpath: null,
      mountpoint: '/data',
      readonly: false,
    }),
    'cordn',
  );
  return sdk.Daemons.of(effects).addDaemon('coordinator', {
    subcontainer: container,
    exec: { command: ['/usr/local/bin/run.sh'] },
    ready: {
      display: 'Web console',
      fn: () =>
        sdk.healthCheck.checkPortListening(effects, 8080, {
          successMessage: 'Console available. Check coordinator status in the UI.',
          errorMessage: 'Waiting for the Cordn console.',
        }),
    },
    requires: [],
  });
});
