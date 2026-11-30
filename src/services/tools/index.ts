import { productHelpTools } from "./productHelpTools";
import { ToolRegistry } from "./ToolRegistry";
import { clipboardTool } from "./clipboardTool";
import { webSearchTool } from "./webSearchTool";
import { createSnippetTool, createUpdateSnippetsTool, type SnippetActions } from "./snippetTool";
import { createInteractionTools, type InteractionToolOptions } from "./interactionTools";

export { ToolRegistry } from "./ToolRegistry";
export type { ToolDefinition, ToolResult } from "./ToolRegistry";

interface ToolRegistrySettings {
  isSignedIn: boolean;
  cloudBackupEnabled: boolean;
  /** Disabled for onboarding demos; supported normal chat surfaces default to enabled. */
  productHelpEnabled?: boolean;
  webSearchEnabled: boolean;
  /** Live snippet access; enables the snippet tools. */
  vocabulary?: SnippetActions;
  /** Present only on surfaces that can show interactions (questions, connect cards). */
  interactions?: InteractionToolOptions;
}

export function createToolRegistry(settings: ToolRegistrySettings): ToolRegistry {
  const registry = new ToolRegistry();
  if (settings.productHelpEnabled !== false)
    for (const tool of productHelpTools) registry.register(tool);

  registry.register(clipboardTool);

  if (settings.vocabulary) {
    const snippets = settings.vocabulary.getSnippets();
    if (snippets.length > 0) registry.register(createSnippetTool(snippets));
    registry.register(createUpdateSnippetsTool(settings.vocabulary));
  }

  if (settings.isSignedIn && settings.webSearchEnabled) {
    registry.register(webSearchTool);
  }

  if (settings.interactions) {
    for (const tool of createInteractionTools(settings.interactions)) registry.register(tool);
  }

  return registry;
}
