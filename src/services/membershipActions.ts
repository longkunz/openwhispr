import { syncService } from "./SyncService";
import { useWorkspaceStore } from "../stores/workspaceStore";

export async function afterWorkspaceJoined(): Promise<void> {
  await useWorkspaceStore.getState().refresh({ fresh: true });
  window.dispatchEvent(new Event("usage-changed"));
  syncService.requestSyncAll("manual");
}
