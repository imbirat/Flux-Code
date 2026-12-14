import { useCallback, useEffect, useRef, useState } from "react";
import { api, sendMessage, toCommandError } from "./api";
import type {
  AgentEvent,
  AskAnswer,
  AttachmentMeta,
  Block,
  ChatTurnSession,
  InlineImage,
  PermissionDecision,
  PermissionMode,
} from "./types";
import type { UiDraft } from "./types";

type StartInput = {
  chatId: string;
  text: string;
  attachments: AttachmentMeta[];
  images: InlineImage[];
  provider: string;
  model: string;
  effort: string;
  permissionMode: PermissionMode;
  planMode: boolean;
};

type Callbacks = {
  onEvent?: (chatId: string, event: AgentEvent) => void;
  onDone?: (chatId: string, turnId: string | null) => void;
  onFailed?: (chatId: string, message: string) => void;
  onClosed?: (chatId: string) => void;
};

function emptyDraft(): UiDraft {
  return {
    turnId: null,
    startedAt: Date.now(),
    blocks: [],
    status: null,
    permission: null,
    ask: null,
    plan: null,
    stopped: false,
    usage: null,
  };
}

function lastIndexWhere<T>(items: T[], predicate: (item: T) => boolean) {
  for (let index = items.length - 1; index >= 0; index -= 1) {
    if (predicate(items[index])) return index;
  }
  return -1;
}

function appendText(blocks: Block[], text: string): Block[] {
  const index = lastIndexWhere(blocks, (block) => block.type === "text");
  if (index === blocks.length - 1 && blocks[index]?.type === "text") {
    const next = blocks.slice();
    next[index] = { type: "text", text: blocks[index].text + text };
    return next;
  }
  return [...blocks, { type: "text", text }];
}

function appendReasoning(blocks: Block[], text: string): Block[] {
  const last = blocks[blocks.length - 1];
  if (last?.type === "reasoning" && last.durationMs === undefined) {
    const next = blocks.slice();
    next[next.length - 1] = {
      ...last,
      text: last.text + text,
    };
    return next;
  }
  return [...blocks, { type: "reasoning", text }];
}

function applyEvent(session: ChatTurnSession, event: AgentEvent): ChatTurnSession {
  const draft = session.draft;
  switch (event.type) {
    case "turnStart": {
      const pending = session.pending
        ? { ...session.pending, turnId: event.turnId }
        : null;
      return {
        ...session,
        pending,
        draft: {
          ...draft,
          turnId: event.turnId,
          startedAt: Date.now(),
          blocks: [],
          status: null,
        },
      };
    }
    case "status":
      return {
        ...session,
        draft: {
          ...draft,
          status:
            event.kind === "stopped"
              ? null
              : {
                  kind: event.kind,
                  tool: event.tool,
                  detail: event.detail,
                },
        },
      };
    case "textDelta":
      if (!event.text) return session;
      return {
        ...session,
        draft: { ...draft, blocks: appendText(draft.blocks, event.text) },
      };
    case "reasoningDelta":
      if (!event.text) return session;
      return {
        ...session,
        draft: {
          ...draft,
          blocks: appendReasoning(draft.blocks, event.text),
        },
      };
    case "reasoningDone": {
      const index = lastIndexWhere(
        draft.blocks,
        (block) => block.type === "reasoning" && block.durationMs === undefined,
      );
      if (index === -1) return session;
      const blocks = draft.blocks.slice();
      const block = blocks[index];
      if (block.type !== "reasoning") return session;
      blocks[index] = { ...block, durationMs: event.durationMs };
      return { ...session, draft: { ...draft, blocks } };
    }
    case "toolStart": {
      const existing = lastIndexWhere(
        draft.blocks,
        (block) => block.type === "tool" && block.id === event.tool.id,
      );
      const block: Block = {
        type: "tool",
        id: event.tool.id,
        name: event.tool.name,
        args: event.tool.args,
        status: "running",
        result: null,
        error: null,
        diff: event.tool.diff,
        additions: event.tool.additions ?? 0,
        deletions: event.tool.deletions ?? 0,
        durationMs: 0,
      };
      const blocks = draft.blocks.slice();
      if (existing === -1) blocks.push(block);
      else blocks[existing] = block;
      return {
        ...session,
        draft: {
          ...draft,
          blocks,
          status: {
            kind: "tool",
            tool: event.tool.name,
            detail: null,
          },
        },
      };
    }
    case "toolEnd": {
      const index = lastIndexWhere(
        draft.blocks,
        (block) => block.type === "tool" && block.id === event.id,
      );
      if (index === -1) return session;
      const existing = draft.blocks[index];
      if (existing.type !== "tool") return session;
      const blocks = draft.blocks.slice();
      blocks[index] = {
        ...existing,
        status: event.ok ? "ok" : "error",
        result: event.result,
        error: event.error,
        diff: event.diff ?? existing.diff,
        additions: event.additions ?? existing.additions,
        deletions: event.deletions ?? existing.deletions,
        durationMs: event.durationMs,
      };
      return {
        ...session,
        draft: {
          ...draft,
          blocks,
          status: { kind: "thinking", tool: null, detail: null },
        },
      };
    }
    case "permission":
      return {
        ...session,
        draft: {
          ...draft,
          permission: event.request,
          status: { kind: "waiting", tool: null, detail: null },
        },
      };
    case "ask":
      return {
        ...session,
        draft: {
          ...draft,
          ask: event.request,
          status: { kind: "waiting", tool: null, detail: null },
        },
      };
    case "plan": {
      const index = lastIndexWhere(
        draft.blocks,
        (block) => block.type === "text" && block.text.trim() === event.text.trim(),
      );
      let blocks = draft.blocks;
      if (index !== -1) {
        blocks = draft.blocks.slice();
        blocks[index] = { type: "plan", text: event.text };
      } else {
        blocks = [...draft.blocks, { type: "plan", text: event.text }];
      }
      return {
        ...session,
        draft: { ...draft, blocks, plan: event.text },
      };
    }
    case "todo":
    case "change":
      return session;
    case "usage":
      return {
        ...session,
        draft: {
          ...draft,
          usage: {
            inputTokens: event.inputTokens,
            outputTokens: event.outputTokens,
            contextWindow: event.contextWindow,
          },
        },
      };
    case "compacted":
      return {
        ...session,
        draft: {
          ...draft,
          blocks: [
            ...draft.blocks,
            { type: "summary", text: event.summary },
          ],
        },
      };
    case "error":
      return {
        ...session,
        draft: {
          ...draft,
          status: null,
          blocks: [
            ...draft.blocks,
            {
              type: "error",
              code: event.code,
              message: event.message,
              detail: event.detail,
            },
          ],
        },
      };
    case "done":
      return {
        ...session,
        sending: false,
        draft: {
          ...draft,
          status: null,
        },
      };
    default:
      return session;
  }
}

export function useChatTurns(callbacks: Callbacks) {
  const [sessions, setSessions] = useState<Record<string, ChatTurnSession>>({});
  const callbacksRef = useRef(callbacks);
  callbacksRef.current = callbacks;

  const updateSession = useCallback(
    (chatId: string, updater: (session: ChatTurnSession) => ChatTurnSession) => {
      setSessions((current) => {
        const session = current[chatId];
        if (!session) return current;
        const next = updater(session);
        if (next === session) return current;
        return { ...current, [chatId]: next };
      });
    },
    [],
  );

  const handleEvent = useCallback(
    (chatId: string, event: AgentEvent) => {
      updateSession(chatId, (session) => applyEvent(session, event));
      callbacksRef.current.onEvent?.(chatId, event);
      if (event.type === "done") {
        const turnId = event.turnId || null;
        void Promise.resolve(callbacksRef.current.onDone?.(chatId, turnId));
      }
    },
    [updateSession],
  );

  const start = useCallback(
    (input: StartInput) => {
      const blocks: Block[] = [];
      for (const attachment of input.attachments) {
        blocks.push({
          type: "attachment",
          path: attachment.path,
          name: attachment.name,
          kind: attachment.kind,
          size: attachment.size,
        });
      }
      for (const image of input.images) {
        blocks.push({
          type: "attachment",
          path: "",
          name: image.name,
          kind: "image",
          size: 0,
        });
      }
      if (input.text.trim()) {
        blocks.push({ type: "text", text: input.text.trim() });
      }
      const session: ChatTurnSession = {
        chatId: input.chatId,
        sending: true,
        failed: false,
        pending: blocks.length
          ? { blocks, createdAt: Date.now(), turnId: null }
          : null,
        draft: emptyDraft(),
      };
      setSessions((current) => ({ ...current, [input.chatId]: session }));
      void sendMessage(
        {
          chatId: input.chatId,
          text: input.text,
          attachments: input.attachments.map((item) => item.path),
          provider: input.provider,
          model: input.model,
          effort: input.effort,
          permissionMode: input.permissionMode,
          planMode: input.planMode,
          images: input.images,
        },
        (event) => handleEvent(input.chatId, event),
      ).catch((error: unknown) => {
        const parsed = toCommandError(error);
        updateSession(input.chatId, (active) => ({
          ...active,
          sending: false,
          failed: true,
          draft: {
            ...active.draft,
            status: null,
            blocks: [
              ...active.draft.blocks,
              {
                type: "error",
                code: parsed.code,
                message: parsed.message,
                detail: parsed.detail ?? null,
              },
            ],
          },
        }));
        callbacksRef.current.onFailed?.(input.chatId, parsed.message);
      });
    },
    [handleEvent, updateSession],
  );

  const stop = useCallback(async (chatId: string) => {
    await api.stopTurn(chatId);
  }, []);

  const replyPermission = useCallback(
    async (
      chatId: string,
      requestId: string,
      decision: PermissionDecision,
      reason?: string,
    ) => {
      await api.permissionReply(requestId, decision, reason);
      updateSession(chatId, (session) => ({
        ...session,
        draft: {
          ...session.draft,
          permission: null,
          status: { kind: "thinking", tool: null, detail: null },
        },
      }));
    },
    [updateSession],
  );

  const replyAsk = useCallback(
    async (chatId: string, requestId: string, answers: AskAnswer[]) => {
      await api.askReply(requestId, answers);
      updateSession(chatId, (session) => ({
        ...session,
        draft: {
          ...session.draft,
          ask: null,
          status: { kind: "thinking", tool: null, detail: null },
        },
      }));
    },
    [updateSession],
  );

  const clear = useCallback((chatId: string) => {
    setSessions((current) => {
      if (!current[chatId]) return current;
      const next = { ...current };
      delete next[chatId];
      return next;
    });
  }, []);

  const [now, setNow] = useState(Date.now());
  useEffect(() => {
    const hasActive = Object.values(sessions).some(
      (session) => session.sending || session.draft.permission,
    );
    if (!hasActive) return;
    const timer = window.setInterval(() => setNow(Date.now()), 1000);
    return () => window.clearInterval(timer);
  }, [sessions]);

  return {
    sessions,
    now,
    start,
    stop,
    replyPermission,
    replyAsk,
    clear,
    isSending: (chatId: string | null) =>
      !!chatId && !!sessions[chatId]?.sending,
  };
}

export type { StartInput };
