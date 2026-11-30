import type { OpenNoteContext } from "./useChatStreaming";

export interface SourceNote {
  id: number;
  title: string;
  folderId: number | null;
  spaceId: number | null;
  deleted: boolean;
}

interface UseSourceNoteResult {
  sourceNote: SourceNote | null;
  isLoading: boolean;
  openNote?: (maxTranscriptTokens: number) => OpenNoteContext;
}

export function useSourceNote(_noteId: number | null | undefined): UseSourceNoteResult {
  return { sourceNote: null, isLoading: false, openNote: undefined };
}
