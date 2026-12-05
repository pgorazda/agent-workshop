// The key panel of the web page (tools/export.mjs copies this file next to index.html; the Web preset loads it with
// html/head_include). It lists the keys of the demo mode, is open when the page starts, and a "Keys" button opens it again.
// The keys are those of "Run" in godot/README.md: change both together. The colours are those of the bar of the app.
(function () {
  'use strict';

  var GROUPS = [
    ['Scenes', [
      ['D', 'list of scenes (↑ ↓ Enter)'],
      ['Space', 'pause'],
      ['1 2 3', 'speed 1x, 2x, 4x'],
      ['R', 'start again'],
    ]],
    ['Look around', [
      ['Click', 'a penguin, a tab or a card'],
      ['Tab', 'overview of the arenas'],
      ['← →', 'another arena'],
      ['N', 'the arena that needs you'],
      ['F', 'follow: AUTO or MANUAL'],
      ['C', 'hide the bar'],
    ]],
    ['Sound', [
      ['M', 'all sound on or off'],
      ['S', 'sound menu'],
    ]],
  ];

  var CSS = [
    '#aw-keys-button, #aw-keys { position: fixed; z-index: 10; font: 13px/1.4 ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;',
    '  color: #f7f9fc; background: #1b2236; border: 2px solid #34405e; border-radius: 4px; }',
    '#aw-keys-button { top: 8px; right: 8px; padding: 4px 10px; cursor: pointer; }',
    '#aw-keys { top: 8px; right: 8px; width: 290px; max-width: calc(100vw - 16px); max-height: calc(100vh - 16px); overflow: auto;',
    '  padding: 10px 12px; box-sizing: border-box; }',
    '#aw-keys[hidden], #aw-keys-button[hidden] { display: none; }',
    '#aw-keys h2 { margin: 0 0 6px; font-size: 14px; color: #f2c230; }',
    '#aw-keys h3 { margin: 8px 0 2px; font-size: 12px; font-weight: normal; color: #9cc0ee; }',
    '#aw-keys table { border-collapse: collapse; }',
    '#aw-keys td { padding: 1px 0; vertical-align: top; }',
    '#aw-keys td:first-child { width: 6ch; padding-right: 10px; white-space: nowrap; color: #f2c230; }',
    '#aw-keys p { margin: 8px 0 0; font-size: 12px; color: #8b95a8; }',
    '#aw-keys a { color: #9cc0ee; }',
    '#aw-keys-close { position: absolute; top: 4px; right: 6px; padding: 0 4px; font: inherit; font-size: 16px; color: #8b95a8;',
    '  background: none; border: 0; cursor: pointer; }',
  ].join('\n');

  function element(tag, text) {
    var node = document.createElement(tag);
    if (text) node.textContent = text;
    return node;
  }

  function build() {
    var style = element('style', CSS);
    document.head.appendChild(style);

    var panel = element('div');
    panel.id = 'aw-keys';
    panel.setAttribute('role', 'dialog');
    panel.setAttribute('aria-label', 'Keys');
    panel.appendChild(element('h2', 'Keys'));
    GROUPS.forEach(function (group) {
      panel.appendChild(element('h3', group[0]));
      var table = element('table');
      group[1].forEach(function (row) {
        var tr = element('tr');
        tr.appendChild(element('td', row[0]));
        tr.appendChild(element('td', row[1]));
        table.appendChild(tr);
      });
      panel.appendChild(table);
    });
    var note = element('p', 'Made-up sessions, no agent and no bridge. Keys do nothing? Click the picture first. ');
    var link = element('a', 'Agent Workshop on GitHub');
    link.href = 'https://github.com/pgorazda/agent-workshop';
    link.target = '_blank';
    link.rel = 'noopener';
    note.appendChild(link);
    panel.appendChild(note);

    var close = element('button', '×');
    close.id = 'aw-keys-close';
    close.type = 'button';
    close.setAttribute('aria-label', 'Close the keys');
    panel.appendChild(close);

    var open = element('button', 'Keys');
    open.id = 'aw-keys-button';
    open.type = 'button';
    open.hidden = true;

    function show(visible) {
      panel.hidden = !visible;
      open.hidden = visible;
      // the game reads the keys only while its canvas has the focus
      var canvas = document.getElementById('canvas');
      if (canvas) canvas.focus();
    }
    close.addEventListener('click', function () { show(false); });
    open.addEventListener('click', function () { show(true); });

    document.body.appendChild(panel);
    document.body.appendChild(open);
  }

  if (document.readyState === 'loading') document.addEventListener('DOMContentLoaded', build);
  else build();
})();
