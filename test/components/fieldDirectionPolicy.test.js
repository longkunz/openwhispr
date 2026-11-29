const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const React = require("react");
const { renderToStaticMarkup } = require("react-dom/server");
const { createRendererServer } = require("../lib/rendererTestHarness");

const repoRoot = path.join(__dirname, "../..");

function source(relativePath) {
  return fs.readFileSync(path.join(repoRoot, relativePath), "utf8");
}

function componentFiles(directory) {
  return fs.readdirSync(directory, { withFileTypes: true }).flatMap((entry) => {
    const absolutePath = path.join(directory, entry.name);
    if (entry.isDirectory()) return componentFiles(absolutePath);
    return /\.(?:tsx|jsx)$/.test(entry.name) ? [absolutePath] : [];
  });
}

function sharedFieldInventory() {
  return componentFiles(path.join(repoRoot, "src/components")).flatMap((absolutePath) => {
    const text = fs.readFileSync(absolutePath, "utf8");
    return [...text.matchAll(/<(Input|Textarea)\b[\s\S]*?\/>/g)].map((match) => ({
      file: path.relative(repoRoot, absolutePath).split(path.sep).join("/"),
      direction: match[0].match(/\bdir="([^"]+)"/)?.[1] ?? "inherit",
    }));
  });
}

function nativeFieldInventory() {
  const primitiveFiles = new Set(["src/components/ui/input.tsx", "src/components/ui/textarea.tsx"]);

  return componentFiles(path.join(repoRoot, "src/components")).flatMap((absolutePath) => {
    const file = path.relative(repoRoot, absolutePath).split(path.sep).join("/");
    if (primitiveFiles.has(file)) return [];

    const text = fs.readFileSync(absolutePath, "utf8");
    return [...text.matchAll(/<(input|textarea)\b[\s\S]*?\/>/g)].map((match) => ({
      file,
      direction: match[0].match(/\bdir="([^"]+)"/)?.[1] ?? "inherit",
    }));
  });
}

function inventoryByFile(inventory) {
  return inventory.reduce((result, field) => {
    (result[field.file] ??= []).push(field.direction);
    return result;
  }, {});
}

// This is the review record, not just a total. Source order distinguishes
// multiple fields in the same component and makes any new or reclassified
// consumer require an explicit policy decision in this test.
const EXPECTED_SHARED_FIELD_DIRECTIONS = {
  "src/components/CreateWorkspaceDialog.tsx": ["auto"],
  "src/components/CreatorLinkField.tsx": ["ltr"],
  "src/components/EnterpriseProviderConfig.tsx": ["ltr", "ltr", "ltr", "ltr", "ltr", "ltr"],
  "src/components/settings/EnterpriseAudioSettings.tsx": ["ltr"],
  "src/components/settings/EnterpriseCheckoutDialog.tsx": ["inherit"],
  "src/components/settings/WorkspaceDeveloperTab.tsx": ["auto"],
  "src/components/settings/WorkspaceGeneralSection.tsx": ["auto"],
  "src/components/settings/WorkspacePeopleSection.tsx": ["auto"],
  "src/components/ui/ApiKeyInput.tsx": ["ltr"],
  "src/components/ui/CustomModelInput.tsx": ["ltr"],
  "src/components/ui/ProviderCheckField.tsx": ["ltr"],
  "src/components/ui/SearchableModelList.tsx": ["ltr"],
};

const EXPECTED_NATIVE_FIELD_DIRECTIONS = {
  "src/components/CreateTeamDialog.tsx": ["auto"],
  "src/components/CommandSearch.tsx": ["auto"],
  // The agent's typed request: prose in any script.
  "src/components/agent/AgentComposer.tsx": ["auto"],
  "src/components/chat/ChatInput.tsx": ["auto"],
  // An API key, always LTR; a typed answer in any script.
  "src/components/chat/interactions/ApiKeyCard.tsx": ["ltr"],
  "src/components/chat/interactions/QuestionsCard.tsx": ["auto"],
  "src/components/settings/billing/AddSeatsDialog.tsx": ["inherit"],
  "src/components/settings/TeamSettingsDialog.tsx": ["auto"],
  // The workspace icon file picker is hidden.
  "src/components/settings/WorkspaceGeneralSection.tsx": ["inherit"],
  // Email addresses are Latin-script identifiers.
  "src/components/workspace/InvitePeopleView.tsx": ["ltr"],
  "src/components/workspace/SpaceNameField.tsx": ["auto"],
  "src/components/workspace/SpacePeopleField.tsx": ["auto"],
  "src/components/ui/EmojiPicker.tsx": ["auto"],
  "src/components/ui/LanguageSelector.tsx": ["auto"],
  // Find and replace terms are user text in any script.
  "src/components/ui/editorBlocks/FindReplacePanel.tsx": ["auto", "auto"],
};

test("shared field primitives inherit unless a consumer declares its content direction", async (t) => {
  const vite = await createRendererServer(t, {
    cachePrefix: "openwhispr-field-direction-primitives-",
  });
  const { Input } = await vite.ssrLoadModule("/components/ui/input.tsx");
  const { Textarea } = await vite.ssrLoadModule("/components/ui/textarea.tsx");

  const inherited = renderToStaticMarkup(
    React.createElement(Input, { value: "مرحبا OpenWhispr 2.0", readOnly: true })
  );
  assert.doesNotMatch(inherited, /\sdir=/);
  assert.match(inherited, /value="مرحبا OpenWhispr 2.0"/);

  const technicalPassword = renderToStaticMarkup(
    React.createElement(Input, {
      dir: "ltr",
      type: "password",
      value: "سر-sk_ABC/123",
      readOnly: true,
    })
  );
  assert.match(technicalPassword, /\sdir="ltr"/);
  assert.match(technicalPassword, /value="سر-sk_ABC\/123"/);

  const prose = renderToStaticMarkup(
    React.createElement(Textarea, {
      dir: "auto",
      value: "مرحبا OpenWhispr 2.0",
      readOnly: true,
    })
  );
  assert.match(prose, /\sdir="auto"/);
  assert.match(prose, />مرحبا OpenWhispr 2.0<\/textarea>/);
});

test("every shared Input and Textarea consumer has an explicit reviewed classification", () => {
  const inventory = sharedFieldInventory();
  assert.deepEqual(inventoryByFile(inventory), EXPECTED_SHARED_FIELD_DIRECTIONS);
});

test("native text fields use the same reviewed direction policy", () => {
  const inventory = nativeFieldInventory();
  assert.deepEqual(inventoryByFile(inventory), EXPECTED_NATIVE_FIELD_DIRECTIONS);
});

test("representative prose, identity, secret, and rich-editor surfaces keep their policy", () => {
  assert.match(
    source("src/components/ui/ProviderCheckField.tsx"),
    /<Input\s+dir="ltr"\s+\{\.\.\.inputProps\}/
  );
  assert.match(
    source("src/components/ui/ApiKeyInput.tsx"),
    /<span\s+dir="ltr"[\s\S]*?\{maskKey\(apiKey\)\}/
  );
  assert.match(
    source("src/components/ui/ApiKeyInput.tsx"),
    /<Input\s+dir="ltr"[\s\S]*?value=\{draft\}/
  );
  assert.match(source("src/components/ui/CopyableCommand.tsx"), /<div\s+dir="ltr"/);
  assert.match(source("src/components/ui/HotkeyInput.tsx"), /<div\s+dir="ltr"/);
  assert.match(source("src/components/ErrorBoundary.tsx"), /<pre\s+dir="ltr"/);
  assert.match(source("src/components/ui/RichTextEditor.tsx"), /dir: "auto"/);
  assert.match(
    source("src/index.css"),
    /\.rich-text-editor-content \{[\s\S]*?unicode-bidi: plaintext;/
  );
  assert.match(
    source("src/index.css"),
    /\.rich-text-editor-content code,[\s\S]*?direction: ltr;[\s\S]*?unicode-bidi: isolate;/
  );
});
