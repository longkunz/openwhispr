const test = require("node:test");
const assert = require("node:assert/strict");
const Module = require("node:module");

const handlersModulePath = require.resolve("../../src/helpers/ipcHandlers");
const originalLoad = Module._load;

function createDevicePolicyStub(initialSnapshot) {
  let snapshot = initialSnapshot;
  const listeners = new Set();
  return {
    getSnapshot: () => snapshot,
    subscribe(listener) {
      listeners.add(listener);
      return () => listeners.delete(listener);
    },
    emit(nextSnapshot) {
      snapshot = nextSnapshot;
      for (const listener of listeners) listener(snapshot);
    },
  };
}

test("real IPCHandlers startup device-policy transitions never touch retired stream or reasoning fields", (t) => {
  const sentBroadcasts = [];
  const openWindows = [
    {
      isDestroyed: () => false,
      webContents: {
        id: 42,
        send: (channel, payload) => sentBroadcasts.push({ channel, payload }),
      },
    },
  ];

  const electronStub = {
    app: {
      getPath: () => "/tmp",
      getName: () => "test",
      getVersion: () => "1.12.2",
      isPackaged: false,
      on: () => {},
      requestSingleInstanceLock: () => true,
    },
    ipcMain: {
      handle: () => {},
      on: () => {},
      emit: () => {},
      removeHandler: () => {},
    },
    net: {
      fetch: async () => ({ ok: true, status: 200, json: async () => ({}) }),
    },
    BrowserWindow: class BrowserWindow {
      static getAllWindows() {
        return openWindows;
      }
      static fromWebContents() {
        return null;
      }
    },
    shell: {},
    dialog: {},
    screen: { getPrimaryDisplay: () => ({ workAreaSize: { width: 0, height: 0 } }) },
    systemPreferences: { getMediaAccessStatus: () => "granted" },
    session: {
      defaultSession: { cookies: { get: async () => [] } },
      fromPartition: () => ({}),
    },
    clipboard: {},
    nativeImage: {},
    globalShortcut: {},
    utilityProcess: {},
    MessageChannelMain: class {},
  };

  Module._load = function loadWithElectronStub(request, parent, isMain) {
    if (request === "electron") return electronStub;
    if (parent?.filename === handlersModulePath && request === "./debugLogger") {
      return new Proxy({}, { get: () => () => {} });
    }
    if (parent?.filename === handlersModulePath && request === "./systemDefaultMicrophone") {
      return { resolveSystemDefaultMicrophone: () => {} };
    }
    if (parent?.filename === handlersModulePath && request === "./urlAudioDownloader") {
      return { sweepStaleTempArtifacts: () => {} };
    }
    if (parent?.filename === handlersModulePath && request === "./audioStorageManager") {
      return class AudioStorageManager {};
    }
    if (parent?.filename === handlersModulePath && request === "./productHelp") {
      return {
        registerProductHelpIpc: () => {},
        remoteHelpPolicyState: () => ({}),
      };
    }
    if (parent?.filename === handlersModulePath && request === "./tokenStore") {
      return {
        get: () => null,
        getState: () => ({ token: null, generation: 1 }),
        subscribe: () => () => {},
      };
    }
    if (parent?.filename === handlersModulePath && request === "./accountScopeBinding") {
      return {
        read: () => null,
        subscribe: () => () => {},
      };
    }
    return originalLoad.call(this, request, parent, isMain);
  };

  t.after(() => {
    Module._load = originalLoad;
    delete require.cache[handlersModulePath];
  });

  delete require.cache[handlersModulePath];
  const IPCHandlers = require(handlersModulePath);

  const managedDevicePolicy = createDevicePolicyStub({
    status: "loading",
    deviceReady: false,
    managed: false,
    localOnly: false,
    policy: null,
  });

  const ipcHandlers = new IPCHandlers({
    environmentManager: {
      getAllSettings: () => ({}),
      getNoteFilesEnabled: () => false,
      getNoteFilesDir: () => "",
      getNoteFilesPrompted: () => false,
      getActivationMode: () => "tap",
      getUiLanguage: () => "en",
      getCloudBackupEnabled: () => false,
    },
    databaseManager: {
      activeAccountId: null,
      getAccountScope: () => null,
    },
    clipboardManager: {},
    windowManager: {
      on: () => {},
      hotkeyManager: {},
    },
    windowsKeyManager: null,
    linuxKeyManager: null,
    textEditMonitor: null,
    selectionManager: null,
    getTrayManager: () => null,
    meetingDetectionEngine: null,
    managedMeetingPolicy: null,
    managedDevicePolicy,
    meetingAuditLog: null,
    audioTapManager: null,
    linuxPortalAudioManager: null,
    windowsLoopbackAudioManager: null,
    meetingAecManager: null,
  });

  t.after(() => {
    clearInterval(ipcHandlers._retentionCleanupInterval);
    clearInterval(ipcHandlers._localModelPolicyRefreshTimer);
    ipcHandlers.effectivePolicyManager?.stop();
  });

  // Startup transition: loading -> absent (deviceReady: true) invokes
  // _retireDisallowedProductWork(snapshot) inside effectivePolicyManager broadcast.
  managedDevicePolicy.emit({
    status: "absent",
    deviceReady: true,
    managed: false,
    localOnly: false,
    policy: null,
  });

  const policyEvents = sentBroadcasts.filter((b) => b.channel === "effective-policy-changed");
  assert.equal(policyEvents.at(-1)?.payload.status, "unmanaged");
  assert.equal(policyEvents.at(-1)?.payload.success, true);

  // Transition to localOnly while a window is open invokes _stopRemoteProductWork().
  const retirementSignal = ipcHandlers._remoteProductRetirement.signal;
  managedDevicePolicy.emit({
    status: "enforced",
    deviceReady: true,
    managed: true,
    localOnly: true,
    policy: { localOnly: true },
  });

  assert.equal(retirementSignal.aborted, true);
  assert.equal(
    sentBroadcasts.filter((b) => b.channel === "effective-policy-changed").at(-1)?.payload
      .localOnly,
    true
  );
});
