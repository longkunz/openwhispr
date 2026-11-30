const test = require("node:test");
const assert = require("node:assert/strict");
const Module = require("node:module");

const originalLoad = Module._load;
Module._load = function patchedLoad(request, parent, isMain) {
  if (request === "electron") {
    return {
      app: {
        getPath: () => "/tmp",
        getAppPath: () => process.cwd(),
        isReady: () => false,
      },
    };
  }
  if (request === "./windowBroadcast") {
    return {
      broadcastToWindows: () => {},
    };
  }
  return originalLoad.call(this, request, parent, isMain);
};

const CliBridge = require("../../src/helpers/cliBridge.js");

Module._load = originalLoad;

function createBridge(dbMocks = {}) {
  const bridge = new CliBridge({
    databaseManager: {
      getTranscriptions: () => [],
      ...dbMocks,
    },
  });
  bridge.token = "test-token";
  bridge.port = 8200;
  return bridge;
}

class MockResponse {
  constructor() {
    this.statusCode = null;
    this.headers = {};
    this.body = "";
  }
  writeHead(code, headers) {
    this.statusCode = code;
    this.headers = headers;
  }
  end(chunk) {
    if (chunk) this.body += chunk;
  }
}

async function request(bridge, url) {
  const req = {
    socket: { remoteAddress: "127.0.0.1" },
    headers: { authorization: "Bearer test-token" },
    method: "GET",
    url,
  };
  const res = new MockResponse();
  await bridge._handleRequest(req, res);
  const parsed = res.body ? JSON.parse(res.body) : null;
  return { status: res.statusCode, data: parsed };
}

test("GET /v1/transcriptions/list rejects invalid limit with 400", async () => {
  const bridge = createBridge();

  const res = await request(bridge, "/v1/transcriptions/list?limit=zero");
  assert.equal(res.status, 400);
  assert.equal(res.data.error.code, "validation_error");
  assert.match(res.data.error.message, /must be a positive integer/);
});
