import { TeamsService } from "./TeamsService";
import { syncService } from "./SyncService";
import { holdTeam, releaseTeam } from "../lib/heldTeamDeletes";
import { useWorkspaceStore } from "../stores/workspaceStore";
import { createSpaceActions } from "./spaceActionsCore";

const actions = createSpaceActions({
  teams: TeamsService,
  sync: syncService,
  refreshWorkspaceRoster: async (workspaceId) => {
    const store = useWorkspaceStore.getState();
    if (store.activeWorkspaceId !== workspaceId) return;
    await store.refreshMembers(workspaceId);
  },
  accountGeneration: () => 0,
  teamDeleteHold: { hide: holdTeam, release: releaseTeam },
});

export const {
  createTeam,
  addPeopleToTeam,
  renameTeam,
  holdTeamDelete,
  removeTeamMember,
  setTeamMemberRole,
  leaveTeam,
} = actions;
