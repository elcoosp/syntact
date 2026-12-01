//! The playground web UI (roadmap §9.3): one self-contained HTML page
//! served at `GET /`. Inline CSS and JS, no build step, no external
//! assets — the std-only service ships it as a string and any browser
//! renders it offline. The panes consume exactly the wire protocol the
//! parse service already speaks ([`crate::route`]): the pack roster
//! (`GET /packs`) fills the picker, `POST /parse {pack, source}` fills
//! the source, tokens, tree, and status panes — the §9.3 pane set's
//! first slice: *source, tokens, CST (with trivia/error nodes)* plus
//! the recovery status (`ok` flips when the tree carries ERROR nodes,
//! which the tree pane marks) — `POST /query {pack, source, query}`
//! fills the query-matcher pane (§9.3's *"query matcher"*; the pane
//! compiles the query against the pack's own kind space and lists the
//! matches with their named captures and source slices), and
//! `POST /bench {pack, source}` fills the bench pane (§9.3's *"bench
//! button"*; the pane reports the measured medians — parse ns/B and
//! tree-build ns/node over the pasted source — with the losslessness
//! gate marked), `POST /lex {pack, source}` fills the lexer-mode-stack
//! pane (§9.3's *"lexer mode stack"*; the pane renders the pack's
//! mode-lexer timeline — every maximal byte run with its mode name and
//! stack depth, the registry's lex-mode facet carrying the data),
//! `POST /trace {pack, source}` fills the parse-state trace overlay
//! (§9.3's *"parse-state trace overlay"*; the pane renders the pack's
//! registered shadow automaton's positional decision trace — every
//! byte range with the state that consulted it, the verdict, and the
//! expected set named on rejection — the registry's automaton facet
//! carrying the data), and the permalink pair (§9.3's *"shareable
//! permalinks"*) shares the state: the share button mints
//! `POST /permalink {pack, source}` and installs the returned path, a
//! link opened at `GET /p/<segment>` bootstraps the page from
//! `GET /permalink/<segment>` and re-parses — the codec lives in the
//! service ([`crate::wire`]), never re-implemented in the browser.
//!
//! The §9.3 pane list is filled: every pane has the endpoint (or the
//! pane) that feeds it — the recovery half rides the status pane's
//! ERROR verdict, the way the slice notes scoped it.
//!
//! ```no_run
//! use playground_server::{Method, Registry, Request, route};
//!
//! let req = Request {
//!     method: Method::Get,
//!     path: "/".to_owned(),
//!     body: Vec::new(),
//! };
//! let resp = route(&Registry::reference(), 4096, &req);
//! assert_eq!(resp.status, 200);
//! assert_eq!(resp.content_type, playground_server::HTML_CONTENT_TYPE);
//! assert!(resp.body.starts_with("<!DOCTYPE html>"));
//! ```

/// The playground page (`GET /`, also served at `GET /p/<segment>` for
/// opened permalinks): responsive, self-contained, wired to `/packs`,
/// `/parse`, `/query`, `/bench`, `/lex`, and the permalink pair.
pub const PAGE: &str = r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>syntact playground</title>
<style>
  :root {
    --ink: #0f172a;
    --muted: #64748b;
    --line: #cbd5e1;
    --panel: #f8fafc;
    --accent: #3d6cdb;
    --error: #b42318;
    --ok: #067647;
  }
  * { box-sizing: border-box; }
  body {
    margin: 0;
    padding: clamp(0.75rem, 3vw, 2rem);
    font-family: system-ui, sans-serif;
    color: var(--ink);
    background: #eef2f7;
  }
  header h1 {
    margin: 0;
    font-size: clamp(1.25rem, 4vw, 2rem);
  }
  header p { margin: 0.25rem 0 0; color: var(--muted); }
  .controls {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
    align-items: center;
    margin: 1rem 0;
  }
  .controls button {
    padding: 0.45rem 1.1rem;
    border: 0;
    border-radius: 0.4rem;
    background: var(--accent);
    color: #fff;
    font-size: 1rem;
    cursor: pointer;
  }
  select, textarea {
    font: inherit;
    border: 1px solid var(--line);
    border-radius: 0.4rem;
    background: #fff;
  }
  textarea {
    width: 100%;
    min-height: clamp(6rem, 20vh, 14rem);
    padding: 0.6rem;
    resize: vertical;
    font-family: ui-monospace, monospace;
  }
  .panes {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 22rem), 1fr));
    gap: 1rem;
  }
  .pane {
    background: #fff;
    border: 1px solid var(--line);
    border-radius: 0.5rem;
    padding: 0.75rem;
    overflow-x: auto;
  }
  .pane h2 {
    margin: 0 0 0.5rem;
    font-size: 1rem;
    color: var(--muted);
    text-transform: uppercase;
    letter-spacing: 0.05em;
  }
  pre {
    margin: 0;
    font-family: ui-monospace, monospace;
    font-size: 0.85rem;
    white-space: pre-wrap;
    word-break: break-word;
  }
  input[type='text'] {
    font: inherit;
    border: 1px solid var(--line);
    border-radius: 0.4rem;
    background: #fff;
    padding: 0.35rem 0.5rem;
    flex: 1 1 12rem;
    font-family: ui-monospace, monospace;
  }
  .cap { color: var(--accent); }
  ul.tree { margin: 0; padding-left: 1.1rem; }
  ul.tree ul { padding-left: 1.1rem; margin: 0; }
  .err { color: var(--error); font-weight: 600; }
  .tok { color: var(--ink); }
  #status-pane { border-color: var(--line); }
  .ok { color: var(--ok); }
  .bad { color: var(--error); font-weight: 600; }
  .hidden { display: none; }
</style>
</head>
<body>
<header>
  <h1>syntact playground</h1>
  <p>one lossless event protocol, ten packs &mdash; pick a pack, edit the
  source, parse it. Malformed input never fails: recovery keeps it
  lossless and the tree carries ERROR nodes.</p>
</header>

<div class='controls' id='pack-picker'>
  <label for='pack'>pack</label>
  <select id='pack'></select>
  <button id='parse' type='button'>parse</button>
  <button id='bench' type='button'>bench</button>
  <button id='modes' type='button'>modes</button>
  <button id='trace' type='button'>trace</button>
  <button id='share' type='button'>share</button>
</div>

<textarea id='source-pane' spellcheck='false'
  placeholder='type or paste source here'></textarea>

<section class='pane' id='status-pane' aria-live='polite'>
  <h2>status</h2>
  <pre id='status'>pick a pack and parse</pre>
</section>

<div class='panes'>
  <section class='pane'>
    <h2>tokens</h2>
    <pre id='tokens-pane'>-</pre>
  </section>
  <section class='pane'>
    <h2>tree (CST)</h2>
    <pre id='tree-pane'>-</pre>
  </section>
</div>

<section class='pane' id='query-pane'>
  <h2>query matcher</h2>
  <div class='controls'>
    <label for='query-text'>query</label>
    <input id='query-text' type='text' spellcheck='false'
      placeholder='(pair @p) &mdash; kinds are the pack&apos;s own'>
    <button id='match' type='button'>match</button>
  </div>
  <pre id='matches-pane'>parse a document, then match</pre>
</section>

<section class='pane' id='bench-pane'>
  <h2>bench</h2>
  <pre id='bench-report'>parse a document, then bench</pre>
</section>

<section class='pane' id='modes-pane'>
  <h2>lexer modes</h2>
  <pre id='mode-stack'>parse a document, then modes</pre>
</section>

<section class='pane' id='trace-pane'>
  <h2>parse states</h2>
  <pre id='state-trace'>parse a document, then trace</pre>
</section>

<script>
'use strict';
var packSelect = document.getElementById('pack');
var source = document.getElementById('source-pane');
var statusEl = document.getElementById('status');
var tokensEl = document.getElementById('tokens-pane');
var treeEl = document.getElementById('tree-pane');
var queryInput = document.getElementById('query-text');
var matchesEl = document.getElementById('matches-pane');
var benchEl = document.getElementById('bench-report');
var modesEl = document.getElementById('mode-stack');
var traceEl = document.getElementById('state-trace');

function esc(text) {
  return text.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;');
}

function fillPacks() {
  return fetch('/packs').then(function (r) { return r.json(); }).then(function (data) {
    for (var i = 0; i < data.packs.length; i++) {
      var option = document.createElement('option');
      option.value = data.packs[i];
      option.textContent = data.packs[i];
      packSelect.appendChild(option);
    }
    if (data.packs.indexOf('json') >= 0) { packSelect.value = 'json'; }
  }).catch(function () {
    statusEl.textContent = 'pack roster unavailable';
  });
}

function restorePermalink() {
  var path = location.pathname;
  if (path.indexOf('/p/') !== 0) { return; }
  var seg = path.slice('/p/'.length);
  if (!seg) { return; }
  fetch('/permalink/' + seg).then(function (r) { return r.json(); })
    .then(function (data) {
      if (data.error) {
        statusEl.innerHTML = '<span class=\'bad\'>permalink refused:</span> ' +
          esc(data.error);
        return;
      }
      packSelect.value = data.pack;
      if (packSelect.value !== data.pack) {
        statusEl.innerHTML = '<span class=\'bad\'>permalink refused:</span> ' +
          esc('unknown pack: ' + data.pack);
        return;
      }
      source.value = data.source;
      parse();
    }).catch(function () {
      statusEl.textContent = 'permalink unavailable';
    });
}

function share() {
  fetch('/permalink', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ pack: packSelect.value, source: source.value })
  }).then(function (r) { return r.json(); }).then(function (data) {
    if (data.error) {
      statusEl.innerHTML = '<span class=\'bad\'>refused:</span> ' + esc(data.error);
      return;
    }
    history.pushState(null, '', data.permalink);
    statusEl.innerHTML = 'permalink: <span class=\'cap\'>' +
      esc(data.permalink) + '</span> &mdash; share this URL';
  }).catch(function (err) {
    statusEl.textContent = 'request failed: ' + err;
  });
}

function renderTree(value, text) {
  if (value.token) {
    var kind = value.token.kind;
    var range = value.token.range;
    var slice = esc(text.slice(range[0], range[1]));
    return '<li class=\'tok\'>token ' + kind + ' [' + range[0] + ',' +
      range[1] + ') ' + slice + '</li>';
  }
  var node = value.node;
  var label = 'node ' + node.kind;
  if (node.error) { label += ' &mdash; ERROR'; }
  var html = '<li' + (node.error ? ' class=\'err\'' : '') + '>' + label;
  if (node.children && node.children.length) {
    html += '<ul class=\'tree\'>' + node.children.map(function (child) {
      return renderTree(child, text);
    }).join('') + '</ul>';
  }
  return html + '</li>';
}

function parse() {
  statusEl.textContent = 'parsing...';
  tokensEl.textContent = '-';
  treeEl.textContent = '-';
  fetch('/parse', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ pack: packSelect.value, source: source.value })
  }).then(function (r) { return r.json(); }).then(function (data) {
    if (data.error) {
      statusEl.innerHTML = '<span class=\'bad\'>request refused:</span> ' +
        esc(data.error);
      return;
    }
    var verdict = data.ok
      ? '<span class=\'ok\'>lossless parse, no ERROR nodes</span>'
      : '<span class=\'bad\'>recovered &mdash; ERROR nodes in the tree</span>';
    statusEl.innerHTML = 'pack ' + esc(data.pack) + ' &mdash; ' + verdict +
      ' (' + data.tokens.length + ' tokens)';
    var text = source.value;
    tokensEl.innerHTML = data.tokens.map(function (token) {
      var slice = esc(text.slice(token.start, token.end));
      return 'kind ' + token.kind + ' [' + token.start + ',' + token.end +
        ') ' + slice;
    }).join('\n');
    var list = document.createElement('ul');
    list.className = 'tree';
    list.innerHTML = renderTree(data.tree, text);
    treeEl.textContent = '';
    treeEl.appendChild(list);
  }).catch(function (err) {
    statusEl.textContent = 'request failed: ' + err;
  });
}

function runQuery() {
  var text = source.value;
  matchesEl.textContent = 'matching...';
  fetch('/query', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({
      pack: packSelect.value,
      source: text,
      query: queryInput.value
    })
  }).then(function (r) { return r.json(); }).then(function (data) {
    if (data.error) {
      matchesEl.innerHTML = '<span class=\'bad\'>refused:</span> ' + esc(data.error);
      return;
    }
    if (!data.matches.length) {
      matchesEl.textContent = 'no matches (parse ' +
        (data.ok ? 'clean' : 'with recovery') + ')';
      return;
    }
    matchesEl.innerHTML = data.matches.length + ' match(es):<br>' +
      data.matches.map(function (m) {
        var line = 'pattern ' + m.pattern + ' [' + m.start + ',' + m.end +
          ') ' + esc(text.slice(m.start, m.end));
        var caps = m.captures.map(function (c) {
          return '<span class=\'cap\'>' + esc(c.name) + '</span> [' + c.start +
            ',' + c.end + ') ' + esc(text.slice(c.start, c.end));
        }).join('<br>');
        return caps ? line + '<br>' + caps : line;
      }).join('<br>');
  }).catch(function (err) {
    matchesEl.textContent = 'request failed: ' + err;
  });
}

function runBench() {
  benchEl.textContent = 'measuring...';
  fetch('/bench', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ pack: packSelect.value, source: source.value })
  }).then(function (r) { return r.json(); }).then(function (data) {
    if (data.error) {
      benchEl.innerHTML = '<span class=\'bad\'>refused:</span> ' + esc(data.error);
      return;
    }
    var tree = data.tree_ns_per_node === null
      ? 'n/a'
      : data.tree_ns_per_node + ' ns/node';
    var verdict = data.ok ? 'clean' : 'recovered (ERROR nodes)';
    var rows = [
      'pack ' + esc(data.pack) + ' &mdash; ' + data.bytes + ' B, ' +
        data.tokens + ' tokens, ' + data.nodes + ' nodes, ' + verdict,
      'parse ' + data.parse_ns_per_byte + ' ns/B (median of ' +
        data.iters + ' runs)',
      'tree build ' + tree,
      data.lossless
        ? 'lossless: <span class=\'ok\'>yes</span>'
        : '<span class=\'bad\'>NOT LOSSLESS</span>'
    ];
    benchEl.innerHTML = rows.join('<br>');
  }).catch(function (err) {
    benchEl.textContent = 'request failed: ' + err;
  });
}

function runModes() {
  var text = source.value;
  modesEl.textContent = 'lexing modes...';
  fetch('/lex', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ pack: packSelect.value, source: text })
  }).then(function (r) { return r.json(); }).then(function (data) {
    if (data.error) {
      modesEl.innerHTML = '<span class=\'bad\'>refused:</span> ' + esc(data.error);
      return;
    }
    if (!data.spans.length) {
      modesEl.textContent = 'empty source — no mode runs';
      return;
    }
    modesEl.innerHTML = data.spans.length + ' mode run(s):<br>' +
      data.spans.map(function (span) {
        var name = data.modes[span.mode] || ('mode ' + span.mode);
        var indent = '';
        for (var d = 1; d < span.depth; d++) { indent += '  '; }
        return indent + esc(name) + ' (depth ' + span.depth + ') [' +
          span.start + ',' + span.end + ') ' + esc(text.slice(span.start, span.end));
      }).join('<br>');
  }).catch(function (err) {
    modesEl.textContent = 'request failed: ' + err;
  });
}

function runTrace() {
  var text = source.value;
  traceEl.textContent = 'tracing...';
  fetch('/trace', {
    method: 'POST',
    headers: { 'Content-Type': 'application/json' },
    body: JSON.stringify({ pack: packSelect.value, source: text })
  }).then(function (r) { return r.json(); }).then(function (data) {
    if (data.error) {
      traceEl.innerHTML = '<span class=\'bad\'>refused:</span> ' + esc(data.error);
      return;
    }
    var nameOf = function (token) {
      return data.token_names[token] || ('token ' + token);
    };
    var rows = data.steps.map(function (step) {
      var slice = step.start < step.end
        ? ' ' + esc(text.slice(step.start, step.end))
        : ' (end of input)';
      return 'state ' + step.state + ' &mdash; ' + nameOf(step.token) +
        ' [' + step.start + ',' + step.end + ')' + slice;
    });
    var verdict = data.accepted
      ? '<span class=\'ok\'>accepted</span>'
      : '<span class=\'bad\'>rejected</span> at ' + data.rejection.offset +
        ', state ' + data.rejection.state + ' &mdash; expected: ' +
        data.rejection.expected.map(esc).join(', ');
    traceEl.innerHTML = verdict + '<br>' + rows.join('<br>');
  }).catch(function (err) {
    traceEl.textContent = 'request failed: ' + err;
  });
}

document.getElementById('parse').addEventListener('click', parse);
document.getElementById('match').addEventListener('click', runQuery);
document.getElementById('bench').addEventListener('click', runBench);
document.getElementById('modes').addEventListener('click', runModes);
document.getElementById('trace').addEventListener('click', runTrace);
document.getElementById('share').addEventListener('click', share);
fillPacks().then(restorePermalink);
</script>
</body>
</html>
"#;
