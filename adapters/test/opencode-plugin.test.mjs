// The OpenCode plugin (adapters/opencode/arena.js) posts a reduced event stream to the real bridge,
// which maps it to the same canonical events as the raw stream. Both session runtimes of OpenCode
// are covered: the message runtime and the event runtime (session.next.*).
//
//   node --test 'adapters/test/*.test.mjs'        (Node 22 or later; builds the bridge with cargo when needed)

import { test, before } from 'node:test';
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { ensureBridgeBuilt, openClient, startBridge, summarize } from './helpers.mjs';

const example = (name) =>
  readFileSync(new URL(`../../schema/examples/${name}`, import.meta.url), 'utf8')
    .split('\n')
    .filter(Boolean)
    .map((line) => JSON.parse(line));

const MESSAGE_RUNTIME = [
  'session_start',
  'thinking', // user message (the repeated update is ignored)
  'thinking', // reasoning part
  'tool_start:read:app.py', // 'pending' is skipped; 'running' starts the tool
  'tool_end',
  'tool_start:exec:pytest -q',
  'tool_end(fail)',
  'tool_start:delegate:Investigate failure',
  'subagent_start', // child session created
  'thinking', // the prompt of the child session
  'tool_start:search:fixture', // child session activity
  'tool_end',
  'subagent_end', // child session idle
  'tool_end', // the task tool completes
  'tool_start:exec:rm -rf build',
  'waiting_permission',
  'tool_end',
  'done', // root session idle (status idle and session.idle give one "done")
];

const EVENT_RUNTIME = [
  'session_start',
  'thinking', // prompted
  'thinking', // reasoning started
  'tool_start:read:app.py',
  'tool_end',
  'tool_start:exec:pytest -q',
  'tool_end(fail)',
  'error', // retried
  'tool_start:write:app.py',
  'waiting_permission',
  'tool_end',
  'tool_start:web:pytest fixtures',
  'tool_end',
  'done', // a step that called no local tool ends the turn
  'tool_start:exec:git status', // a shell command typed by the user
  'tool_end',
];

// Texts in the examples that must not leave the plugin.
const PRIVATE = [
  'def add(a, b)', // tool output
  'Check the file first', // reasoning text
  'Looking', // text parts and deltas
  'Fix the failing test', // the prompt
  'find out why', // the prompt of the task tool
  'rm *', // permission patterns
  'nothing to commit', // shell output
  'overloaded', // provider error text
  'a + b', // edit contents
  'calm-otter', // session details other than the ids
];

before(() => ensureBridgeBuilt());

test('the plugin is one default export with an id and a server function', async () => {
  const mod = await import('../opencode/arena.js');
  assert.deepEqual(Object.keys(mod), ['default']);
  assert.equal(mod.default.id, 'agent-workshop');
  assert.equal(typeof mod.default.server, 'function');
  const hooks = await mod.default.server({}, {});
  assert.deepEqual(Object.keys(hooks), ['event']);
});

for (const [name, file, expected, session] of [
  ['message runtime', 'opencode-events.jsonl', MESSAGE_RUNTIME, 'ses_root'],
  ['event runtime', 'opencode-next-events.jsonl', EVENT_RUNTIME, 'ses_next'],
]) {
  test(`the plugin forwards a reduced ${name} stream that the bridge maps to the expected events`, async () => {
    const bridge = await startBridge();
    process.env.ARENA_BRIDGE_HTTP = `http://127.0.0.1:${bridge.port}`;
    const posted = [];
    const realFetch = globalThis.fetch;
    globalThis.fetch = (url, init) => {
      posted.push({ url: String(url), body: String(init?.body ?? '') });
      return realFetch(url, init);
    };
    const client = await openClient(bridge.port);
    try {
      const { default: plugin } = await import('../opencode/arena.js');
      const hooks = await plugin.server({}, {});
      const raw = example(file);
      // An assistant message update and file edits are not forwarded.
      raw.push({ type: 'message.updated', properties: { info: { id: 'a', sessionID: session, role: 'assistant' } } });
      raw.push({ type: 'file.edited', properties: { file: '/repo/app.py' } });
      for (const event of raw) await hooks.event({ event });
      const events = await client.waitFor(expected.length);
      await new Promise((r) => setTimeout(r, 100));
      assert.deepEqual(client.events.map(summarize), expected);
      assert.ok(events.every((e) => e.framework === 'opencode' && e.session === session));
      assert.ok(posted.every((p) => p.url.endsWith('/hook/opencode')));
      const forwarded = new Set(posted.map((p) => JSON.parse(p.body).event.type));
      for (const type of ['message.part.delta', 'session.next.reasoning.delta', 'session.next.text.delta', 'file.edited']) {
        assert.ok(!forwarded.has(type), `${type} is not forwarded`);
      }
      const text = JSON.stringify(posted);
      for (const secret of PRIVATE) {
        assert.ok(!text.includes(secret), `"${secret}" is not forwarded`);
      }
    } finally {
      globalThis.fetch = realFetch;
      client.close();
      await bridge.stop();
    }
  });
}
