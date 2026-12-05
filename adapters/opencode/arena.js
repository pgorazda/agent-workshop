// OpenCode plugin: forwards the events Agent Workshop needs to the bridge.
//
// Install: copy this file to .opencode/plugins/arena.js in your project (or to
// ~/.config/opencode/plugins/arena.js for all projects). OpenCode loads it at startup.
//
// Written for the v2 events of OpenCode (`@opencode-ai/sdk/v2`, OpenCode 1.19.6). The plugin's
// `event` hook gets every event of the v2 event bus. Sessions run in one of two runtimes, and
// both are forwarded:
//
//   message runtime   message.updated, message.part.updated, session.status, permission.asked
//   event runtime     session.next.* (prompted, reasoning, tool, shell, step, retried), permission.v2.asked
//
// Only the few fields the bridge needs are sent: no message text, tool output, diffs, file
// contents, permission patterns or provider error text. Posting is queued so events keep their
// order, never awaited by OpenCode, and fails open. The bridge maps the events
// (bridge/src/adapters/opencode.rs).
//
// Keep this file to a single default export: OpenCode reads `{ id, server }` from it.

// Tool arguments that say what a call acts on.
const INPUT_KEYS = ['file_path', 'filePath', 'notebook_path', 'command', 'pattern', 'url', 'query', 'description', 'path'];

const text = (value, max = 300) => (typeof value === 'string' ? value.slice(0, max) : undefined);

function slimInput(input) {
  if (input === null || typeof input !== 'object') return undefined;
  const out = {};
  for (const key of INPUT_KEYS) {
    if (typeof input[key] === 'string') out[key] = input[key].slice(0, 300);
  }
  return out;
}

function slimPart(part) {
  if (part?.type === 'tool') {
    return {
      type: 'tool',
      id: part.id,
      sessionID: part.sessionID,
      callID: part.callID,
      tool: part.tool,
      state: { status: part.state?.status, input: slimInput(part.state?.input), error: text(part.state?.error) },
    };
  }
  // Text parts stream token by token and are not needed. Reasoning parts only signal "thinking".
  if (part?.type === 'reasoning') {
    return { type: 'reasoning', id: part.id, sessionID: part.sessionID, time: { end: part.time?.end } };
  }
  return undefined;
}

// The reduced properties of an event, or undefined when Agent Workshop does not need it.
function slimProperties(type, p) {
  switch (type) {
    // Both runtimes. A session with a parentID is a child session (a subagent).
    case 'session.created':
    case 'session.updated':
    case 'session.deleted':
      return { info: { id: p.info?.id, parentID: p.info?.parentID } };
    case 'session.error':
      return { sessionID: p.sessionID, error: { name: text(p.error?.name, 100) } };

    // The message runtime.
    case 'session.idle':
      return { sessionID: p.sessionID };
    case 'session.status':
      return { sessionID: p.sessionID, status: { type: p.status?.type, attempt: p.status?.attempt } };
    case 'message.updated':
      if (p.info?.role !== 'user') return undefined;
      return { info: { id: p.info.id, sessionID: p.info.sessionID, role: 'user' } };
    case 'message.part.updated': {
      const part = slimPart(p.part);
      return part && { part };
    }
    case 'permission.asked':
      return { sessionID: p.sessionID, permission: text(p.permission, 100) };

    // The event runtime.
    case 'session.next.prompted':
      return { sessionID: p.sessionID, messageID: p.messageID };
    case 'session.next.reasoning.started':
      return { sessionID: p.sessionID, reasoningID: p.reasoningID };
    case 'session.next.tool.called':
      return {
        sessionID: p.sessionID,
        callID: p.callID,
        tool: p.tool,
        input: slimInput(p.input),
        provider: { executed: p.provider?.executed === true },
      };
    case 'session.next.tool.success':
      return { sessionID: p.sessionID, callID: p.callID };
    case 'session.next.tool.failed':
      return { sessionID: p.sessionID, callID: p.callID, error: { message: text(p.error?.message) } };
    case 'session.next.shell.started':
      return { sessionID: p.sessionID, callID: p.callID, command: text(p.command) };
    case 'session.next.shell.ended':
      return { sessionID: p.sessionID, callID: p.callID };
    case 'session.next.step.ended':
      return { sessionID: p.sessionID, finish: text(p.finish, 40) };
    case 'session.next.step.failed':
      return { sessionID: p.sessionID };
    case 'session.next.retried':
      return { sessionID: p.sessionID, attempt: p.attempt };
    case 'permission.v2.asked':
      return { sessionID: p.sessionID, action: text(p.action, 100) };
    default:
      return undefined;
  }
}

// Returns the reduced event to forward, or undefined when Agent Workshop does not need it.
function slim(event) {
  if (typeof event?.type !== 'string') return undefined;
  const properties = slimProperties(event.type, event.properties ?? {});
  return properties && { type: event.type, properties };
}

let queue = Promise.resolve();

function post(bridge, event) {
  queue = queue.then(async () => {
    try {
      await fetch(`${bridge}/hook/opencode`, {
        method: 'POST',
        headers: { 'content-type': 'application/json' },
        body: JSON.stringify({ event }),
        signal: AbortSignal.timeout(1000),
      });
    } catch {
      // Bridge not running: ignore.
    }
  });
}

export default {
  id: 'agent-workshop',
  server: async () => {
    const bridge = (process.env.ARENA_BRIDGE_HTTP ?? 'http://127.0.0.1:8787').replace(/\/$/, '');
    return {
      event: async ({ event }) => {
        const reduced = slim(event);
        if (reduced) post(bridge, reduced);
      },
    };
  },
};
