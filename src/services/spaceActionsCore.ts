import { classifyTeamError, type TeamActionError } from "../lib/workspaceErrors";
import type { Team, TeamRole } from "../types/electron";
import { CloudApiError } from "./cloudApi";

const LOST_CREATE_WINDOW_MS = 5 * 60_000;
const UNSETTLED_CREATE_TTL_MS = 60 * 60_000;

export interface TeamDeleteResult {
  success: boolean;
  error?: string;
  failure?: TeamActionError;
}

/** A team delete waiting out its Undo window: the team is out of view and otherwise untouched. */
export interface TeamDeleteHold {
  /** Brings the team back as it was. False once the delete has gone ahead. */
  undo: () => Promise<boolean>;
  /** Sends the delete. Null when there's nothing to report: it was undone, or the account changed. */
  commit: () => Promise<TeamDeleteResult | null>;
  /** Holds it again for a retry, or null when the account that asked has gone. */
  again: () => TeamDeleteHold | null;
}

export interface SpaceActionsDependencies {
  teams: {
    list: (workspaceId: string) => Promise<Team[]>;
    create: (workspaceId: string, input: { name: string; member_ids: string[] }) => Promise<Team>;
    update: (teamId: string, updates: { name: string }) => Promise<Team>;
    addMembers: (
      teamId: string,
      userIds: string[]
    ) => Promise<{ added: string[]; already_members: string[] }>;
    remove: (teamId: string) => Promise<void>;
    setMemberRole: (teamId: string, userId: string, role: TeamRole) => Promise<void>;
    removeMember: (teamId: string, userId: string) => Promise<void>;
  };
  sync: {
    requestSyncAll: (reason: string) => void;
  };
  /** Reads the workspace's people again; the Team column lists each person's teams. */
  refreshWorkspaceRoster: (workspaceId: string) => Promise<void>;
  accountGeneration: () => number;
  teamDeleteHold: {
    hide: (teamId: string) => void;
    release: (teamId: string) => void;
  };
}

function errorMessage(err: unknown): string | undefined {
  return err instanceof Error ? err.message : undefined;
}

function isLostAnswer(err: unknown): boolean {
  return (
    err instanceof CloudApiError &&
    (!err.code || err.code === "SERVER_ERROR") &&
    (!err.status || err.status >= 500)
  );
}

export function createSpaceActions(deps: SpaceActionsDependencies) {
  const openHolds = new Set<{ commit: () => Promise<unknown> }>();
  const unsettledCreates = new Map<string, { triedAt: number; request: string }>();
  const normalizedName = (name: string): string => name.trim().toLowerCase();
  const createKey = (workspaceId: string, name: string): string =>
    `team\0${workspaceId}\0${normalizedName(name)}`;

  async function createSettling<T>(
    key: string,
    attempt: {
      send: () => Promise<T>;
      isNameTaken: (err: unknown) => boolean;
      find: (triedAt: number) => Promise<T | null | undefined>;
    }
  ): Promise<T> {
    const triedAt = Date.now();
    try {
      const created = await attempt.send();
      unsettledCreates.delete(key);
      return created;
    } catch (err) {
      const lastTry = unsettledCreates.get(key);
      const unsettled =
        lastTry !== undefined && triedAt - lastTry.triedAt <= UNSETTLED_CREATE_TTL_MS
          ? lastTry
          : undefined;
      const unsettledAt = unsettled?.triedAt;
      const mayBeOurs =
        isLostAnswer(err) || (unsettledAt !== undefined && attempt.isNameTaken(err));
      if (!mayBeOurs) {
        unsettledCreates.delete(key);
        throw err;
      }
      const found = await attempt.find(unsettledAt ?? triedAt);
      if (found === undefined)
        unsettledCreates.set(key, { triedAt: unsettledAt ?? triedAt, request: "" });
      else unsettledCreates.delete(key);
      if (!found) throw err;
      return found;
    }
  }

  async function findLostTeamCreate(
    workspaceId: string,
    name: string,
    triedAt: number
  ): Promise<Team | null | undefined> {
    const wanted = normalizedName(name);
    try {
      const teams = await deps.teams.list(workspaceId);
      return (
        teams.find(
          (team) =>
            team.workspace_id === workspaceId &&
            normalizedName(team.name) === wanted &&
            team.my_direct_role === "admin" &&
            Math.abs(triedAt - Date.parse(team.created_at)) <= LOST_CREATE_WINDOW_MS
        ) ?? null
      );
    } catch {
      return undefined;
    }
  }

  async function createTeam(
    workspaceId: string,
    input: { name: string; memberIds: string[] }
  ): Promise<Team> {
    const key = createKey(workspaceId, input.name);
    let sent = false;
    let originalTryAt: number | undefined;
    const team = await createSettling(key, {
      send: async () => {
        const created = await deps.teams.create(workspaceId, {
          name: input.name,
          member_ids: input.memberIds,
        });
        sent = true;
        return created;
      },
      isNameTaken: (err) => classifyTeamError(err).kind === "nameTaken",
      find: (triedAt) => {
        originalTryAt = triedAt;
        return findLostTeamCreate(workspaceId, input.name, triedAt);
      },
    });
    if (!sent && input.memberIds.length > 0) {
      try {
        await deps.teams.addMembers(team.id, input.memberIds);
      } catch (err) {
        unsettledCreates.set(key, { triedAt: originalTryAt ?? Date.now(), request: "" });
        throw err;
      }
    }
    return team;
  }

  async function addPeopleToTeam(
    teamId: string,
    userIds: string[]
  ): Promise<{ added: string[]; already_members: string[] }> {
    return deps.teams.addMembers(teamId, userIds);
  }

  async function renameTeam(teamId: string, name: string): Promise<Team> {
    return deps.teams.update(teamId, { name });
  }

  function holdTeamDelete(team: Team): TeamDeleteHold {
    return holdTeamForAccount(team, deps.accountGeneration());
  }

  function holdTeamForAccount(team: Team, accountGeneration: number): TeamDeleteHold {
    const accountChanged = (): boolean => deps.accountGeneration() !== accountGeneration;
    deps.teamDeleteHold.hide(team.id);
    let settled = false;
    const hold: TeamDeleteHold = {
      async undo() {
        if (settled) return false;
        settled = true;
        openHolds.delete(hold);
        deps.teamDeleteHold.release(team.id);
        return true;
      },
      async commit() {
        if (settled) return null;
        settled = true;
        openHolds.delete(hold);
        if (accountChanged()) return null;
        try {
          await deps.teams.remove(team.id);
        } catch (err) {
          const failure = classifyTeamError(err);
          if (failure.kind !== "gone") {
            deps.teamDeleteHold.release(team.id);
            return { success: false, error: errorMessage(err), failure };
          }
        }
        try {
          await deps.refreshWorkspaceRoster(team.workspace_id);
        } catch (err) {
          console.error("Workspace roster refresh failed after a team delete:", err);
        }
        deps.sync.requestSyncAll("manual");
        return { success: true };
      },
      again: () => (accountChanged() ? null : holdTeamForAccount(team, accountGeneration)),
    };
    openHolds.add(hold);
    return hold;
  }

  async function removeTeamMember(teamId: string, userId: string): Promise<void> {
    await deps.teams.removeMember(teamId, userId);
  }

  async function setTeamMemberRole(teamId: string, userId: string, role: TeamRole): Promise<void> {
    await deps.teams.setMemberRole(teamId, userId, role);
  }

  async function leaveTeam(teamId: string, userId: string): Promise<void> {
    try {
      await deps.teams.removeMember(teamId, userId);
    } catch (err) {
      const kind = classifyTeamError(err).kind;
      if (kind !== "memberGone") {
        if (kind === "gone") {
          deps.sync.requestSyncAll("manual");
        }
        throw err;
      }
    }
    deps.sync.requestSyncAll("manual");
  }

  return {
    createTeam,
    addPeopleToTeam,
    renameTeam,
    holdTeamDelete,
    removeTeamMember,
    setTeamMemberRole,
    leaveTeam,
  };
}
