// Optional offline regression. Run from the repository root after a candidate build.
// No browser, model endpoint, saved settings or third-party JS modules required.
const fs = require('node:fs');
const path = require('node:path');
const assert = require('node:assert/strict');
const vm = require('node:vm');
const cp = require('node:child_process');
const html = fs.readFileSync('rust/src/console.html', 'utf8');

function part(start, end) {
  const first = html.indexOf(start);
  const last = html.indexOf(end, first);
  assert(first >= 0 && last > first, 'Missing settings function ' + start);
  return html.slice(first, last);
}

// Verify voice routing separately from the selected general-purpose chat model.
async function verifyVoicePreferences() {
  for (const lang of ['zh', 'en']) {
    const fields = { voiceRoute:{replaceChildren(...opts){this.items=opts;}}, voiceRouteHint:{}, voiceRouteLabel:{} };
    const screen = {
      STATE:{prefs:{lang}}, document:{getElementById:id=>fields[id]},
      Option: function(label,value){this.value=value;this.label=label;},
      api: async (url,method,body)=>{
        assert.equal(url,'/api/prefs');
        assert.equal(method,'POST');
        assert.deepEqual(Object.keys(body),['voice_route']);
        return {ok:true,prefs:body};
      },
    };
    const render=part('const voiceEnglish =', 'document.getElementById("prefAutoResume").checked');
    vm.runInNewContext(render + part('document.getElementById("voiceRoute").onchange', 'document.getElementById("prefAutoResume").onchange'),screen);
    assert.equal(fields.voiceRoute.value,'auto');
    assert.match(fields.voiceRoute.items[0].text || fields.voiceRoute.items[0].label,/GPT/);
    assert.deepEqual(fields.voiceRoute.items.map(o=>o.value),['auto','gemini','openai','batch']);
    assert(fields.voiceRouteHint.textContent.includes('Ctrl+Alt+Q'));
    for (const value of ['openai','batch','gemini','auto']) {
      await fields.voiceRoute.onchange({target:{value}});
      assert.equal(screen.STATE.prefs.voice_route,value);
    }
  }
  console.log('Voice channel defaults and independent settings passed');
}

const source = part('const THINKING_LABELS', 'function esc(')
  + part('const labels =', 'function renderAll()')
  + part('function renderThinkingSegs', 'function renderModelTable()');
new vm.Script(part('<script>', '</script>').slice('<script>'.length));
const root = fs.mkdtempSync(path.join(require('node:os').tmpdir(), 'bp-controls-'));
const env = {
  SYSTEMROOT: process.env.SYSTEMROOT,
  LOCALAPPDATA: root,
  BOB_PILOT_STATE_DIR: root,
  BOB_PILOT_MODEL_CATALOG_PATH: path.resolve(process.argv[2] || 'examples/models.example.json'),
};
const catalog = JSON.parse(cp.execFileSync(process.argv[3] || 'dist/bob-pilot-vision-preview.exe', ['catalog'], {
  env, encoding: 'utf8', timeout: 8000, maxBuffer: 16 * 1024 * 1024,
}));
assert.equal(catalog.source, 'local');
const nodes = {};
const document = {
  createElement() {
    return {
      dataset: {}, style: {}, value: '', children: [], querySelectorAll() { return []; },
      appendChild(e) { this.children.push(e); },
      replaceChildren() { this.children = []; },
    };
  },
  getElementById(k) { return nodes[k] ??= this.createElement(); },
};
const ctx = { STATE: { prefs: { lang: 'zh' }, brain: {provider_states: []}, catalog }, document };
vm.runInNewContext(source, ctx);

let count = 0;
for (const model of catalog.models.filter(m => m.supported)) {
  for (const chat of [false, true]) {
    document.getElementById('cfgBaseUrl').value = chat ? 'https://example.org/chat/completions' : '';
    ctx.renderThinkingSegs(model.provider, model.id, 'invalid');
    const levels = chat ? model.chat_levels : model.thinking_levels;
    assert.deepEqual(nodes.thinkingSegs.children.map(b => b.dataset.lv), levels);
    for (const btn of nodes.thinkingSegs.children) {
      btn.onclick();
      assert.equal(ctx.STATE.brain.thinking_level, btn.dataset.lv);
      const previews = chat ? model.chat_previews : model.thinking_previews;
      assert.deepEqual(JSON.parse(nodes.payloadPreview.textContent), previews[btn.dataset.lv]);
      count++;
    }
  }
}
ctx.renderThinkingSegs('demo', 'unknown', 'max');
assert.deepEqual(nodes.thinkingSegs.children.map(b => b.dataset.lv), ['auto']);
assert(count > 0);
if (!fs.readdirSync(root).length) fs.rmdirSync(root);
console.log('Controls and previews checked:', count);

// Run the actual settings page handlers against an isolated mock DOM.
vm.runInNewContext(part('function esc(', 'function toast(') +
  part('function renderModelTable()', 'async function refresh()'), ctx);
ctx.renderCatalogMeta();
const visible = catalog.models.filter(m => m.supported);
const table = document.getElementById('modelTableBody');
for (const mode of ['all', 'vision', 'text', 'unknown']) {
  ctx.CUR_FILTER = mode;
  ctx.renderModelTable();
  const expected = visible.filter(m => mode === 'all' || (mode === 'vision' ? m.vision :
    m.vision_status === (mode === 'text' ? 'unsupported' : 'unknown')));
  assert.equal((table.innerHTML.match(/data-set-main=/g) || []).length, expected.length);
  assert.equal((table.innerHTML.match(/class="catalog-group"/g) || []).length,
    new Set(expected.map(m => m.provider)).size);
}
ctx.CUR_FILTER = 'all';
ctx.STATE.brain.provider = visible[0].provider;
document.getElementById('cfgModel').value = visible[0].id;
document.getElementById('maxSteps').value = '18';
const button = nodes.refreshCatalog;
let requests = 0;
ctx.api = async (url, method) => {
  requests++;
  assert.equal(url, '/api/catalog/refresh');
  assert.equal(method, 'POST');
  return {catalog: {...catalog, refresh_status: 'updated'}};
};
ctx.toast = msg => { ctx.lastMessage = msg; };
(async () => {
  await verifyVoicePreferences();
  await Promise.all([button.onclick(),button.onclick()]);
  assert.equal(requests, 1);
  assert.equal(button.disabled, false);
  assert.equal(ctx.lastMessage, vm.runInNewContext('uiText("updated")', ctx));
  assert.equal(nodes.maxSteps.value, '18');
  ctx.api = async () => { throw Error('offline fixture'); };
  await button.onclick();
  assert.equal(button.disabled, false);
  assert.equal(ctx.lastMessage, vm.runInNewContext('uiText("failed")', ctx));
  assert.equal(ctx.STATE.catalog.models.length, catalog.models.length);
  console.log('Grouping, filters, refresh, duplicate click and failure recovery passed');
})().catch(e => { console.error(e); process.exitCode = 1; });
