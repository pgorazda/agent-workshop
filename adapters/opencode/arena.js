// OpenCode plugin: forwards the events Agent Workshop needs to the bridge.
//
// Install: copy this file to .opencode/plugins/arena.js in your project (or to
// ~/.config/opencode/plugins/arena.js for all projects). OpenCode loads it at startup.
//
// OpenCode 2 calls setup and streams public events. OpenCode 1.19.6 calls server and
// sends message-runtime and session.next.* events through its event hook.
// Live test: OpenCode 2.4.5 loaded the plugin and the bridge received tool start and end events.
// The OpenCode 1.19.6 path was tested only with fixtures.
//
// Only the few fields the bridge needs are sent: no message text, tool output, diffs, file
// contents, permission patterns or provider error text. Posting is queued so events keep their
// order, never awaited by OpenCode, and fails open. The bridge maps the events
// (bridge/src/adapters/opencode.rs).
//
// Keep this file to a single default export so it can be installed by copying one file.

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

function bridgeUrl() {
  return (process.env.ARENA_BRIDGE_HTTP ?? 'http://127.0.0.1:8787').replace(/\/$/, '');
}

// Use the same reduced wire format for both OpenCode versions.
function isTurnEnd(event) {
  switch (event.type) {
    case 'session.execution.failed':
    case 'session.execution.succeeded':
    case 'session.execution.interrupted':
    case 'session.idle':
      return true;
    case 'session.status':
      return event.data?.status?.type === 'idle';
    default:
      return false;
  }
}

function fromV2(event, names) {
  const p = event.data;
  if (!p?.sessionID) return;
  const sessionID = p.sessionID;
  if (isTurnEnd(event)) {
    const type = event.type === 'session.execution.failed' ? 'session.next.step.failed' : 'session.idle';
    return { type, properties: { sessionID } };
  }
  const callID = JSON.stringify([sessionID, p.assistantMessageID, p.id]);
  switch (event.type) {
    case 'session.created':
    case 'session.deleted':
      return { type: event.type, properties: { info: { id: sessionID, parentID: p.parentID } } };
    case 'session.execution.started':
      return { type: 'session.next.prompted', properties: { sessionID, messageID: event.id } };
    case 'session.reasoning.started':
      return { type: 'session.next.reasoning.started', properties: { sessionID, reasoningID: event.id } };
    case 'session.tool.input.started':
      if (names.size >= 5000) names.delete(names.keys().next().value);
      names.set(callID, p.name);
      return;
    case 'session.tool.called': {
      const tool = names.get(callID);
      names.delete(callID);
      return { type: 'session.next.tool.called', properties: { sessionID, callID, tool, input: slimInput(p.input) } };
    }
    case 'session.tool.success':
      return { type: 'session.next.tool.success', properties: { sessionID, callID } };
    case 'session.tool.failed':
      return { type: 'session.next.tool.failed', properties: { sessionID, callID } };
    case 'session.shell.started':
      return { type: 'session.next.shell.started', properties: { sessionID, callID: p.shell.id, command: text(p.shell.command) } };
    case 'session.shell.ended': {
      const failed = p.shell.status !== 'exited' || p.shell.exit !== 0;
      return { type: failed ? 'session.next.tool.failed' : 'session.next.shell.ended', properties: { sessionID, callID: p.shell.id } };
    }
    case 'permission.asked':
      return { type: 'permission.v2.asked', properties: { sessionID, action: text(p.action, 100) } };
    case 'session.retry.scheduled':
      return { type: 'session.next.retried', properties: { sessionID, attempt: p.attempt } };
  }
}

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
  setup(ctx) {
    const bridge = bridgeUrl();
    const controller = new AbortController();
    const names = new Map();
    const activeSessions = new Set();
    async function forward() {
      for await (const event of ctx.event.subscribe({ signal: controller.signal })) {
        if (controller.signal.aborted) break;
        const sessionID = event.data?.sessionID;
        if (!sessionID) continue;
        if (event.location) {
          if (event.location.directory !== ctx.location.directory ||
              event.location.workspaceID !== ctx.location.workspaceID) {
            activeSessions.delete(sessionID);
            continue;
          }
        } else if (!activeSessions.has(sessionID) || !isTurnEnd(event)) {
          // The public stream also carries events from other projects.
          continue;
        }
        const reduced = fromV2(event, names);
        if (!reduced) continue;
        if (isTurnEnd(event) || event.type === 'session.deleted') activeSessions.delete(sessionID);
        else activeSessions.add(sessionID);
        post(bridge, reduced);
      }
    }
    void forward().catch(() => {
      if (!controller.signal.aborted) console.warn('Agent Workshop: OpenCode event subscription stopped.');
    });
    return () => controller.abort();
  },
  server: async () => {
    const bridge = bridgeUrl();
    return {
      event: async ({ event }) => {
        const reduced = slim(event);
        if (reduced) post(bridge, reduced);
      },
    };
  },
};
