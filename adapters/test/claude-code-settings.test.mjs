// The repository's own .claude/settings.json connects Claude Code to the bridge when it runs in this
// folder. It must hold the same hooks as adapters/claude-code/settings.example.json, which users copy.
//
//   node --test 'adapters/test/*.test.mjs'

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { readFile } from 'node:fs/promises';

const read = async (path) => JSON.parse(await readFile(new URL(path, import.meta.url), 'utf8'));

test('.claude/settings.json has the same hooks as the Claude Code example', async () => {
  const project = await read('../../.claude/settings.json');
  const example = await read('../claude-code/settings.example.json');
  assert.deepEqual(project, example);
});
