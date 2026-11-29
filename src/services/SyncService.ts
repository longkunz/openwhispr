export class SyncService {
  canSync(): boolean {
    return false;
  }

  startAutoSync(): void {
    // Cloud account services are retired in this build.
  }

  setNoteOpen(_open: boolean): void {
    // Opening a local note must not register a cloud polling timer.
  }

  private scheduleTeamSpacesRetry(): void {}

  requestSyncAll(_reason = "manual"): void {}

  debouncedPush(_kind: string, _id: number): void {}

  async syncDictionaryNow(): Promise<void> {}

  async syncSnippetsNow(): Promise<void> {}

  async syncSkillsNow(): Promise<void> {}

  async purgeTeamSpacesForSignOut(): Promise<void> {}
}

export const syncService = new SyncService();
