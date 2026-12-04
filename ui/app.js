const { invoke } = window.__TAURI__.core;
const { listen } = window.__TAURI__.event;

const BANDS = ['31', '62', '125', '250', '500', '1k', '2k', '4k', '8k', '16k'];
const PRESETS = {
  'Plat':    [0, 0, 0, 0, 0, 0, 0, 0, 0, 0],
  'Basses':  [6, 5, 4, 2, 0, 0, 0, 0, 0, 0],
  'Voix':    [-2, -2, -1, 0, 2, 3, 3, 2, 0, -1],
  'Clarté':  [0, 0, 0, 0, 0, 1, 2, 3, 4, 4],
  'Rock':    [4, 3, 1, 0, -1, 0, 1, 2, 3, 3],
  'Électro': [5, 4, 1, 0, -1, 1, 0, 1, 3, 4],
  'Cinéma':  [3, 2, 1, 0, 0, 1, 1, 2, 2, 1],
  'Podcast': [-3, -2, 0, 1, 2, 3, 2, 1, 0, -2],
};

const $ = (id) => document.getElementById(id);
let state = null;
let busy = false;

// ---------------------------------------------------------------- Envoi des réglages

let sendTimer = null;
function pushSettings() {
  if (sendTimer) return;
  sendTimer = setTimeout(() => {
    sendTimer = null;
    invoke('update_settings', { settings: state.settings }).catch(console.error);
  }, 40);
}

function fill(input) {
  const { min, max, value } = input;
  input.style.setProperty('--fill', `${((value - min) / (max - min)) * 100}%`);
}

function fmtDb(v) {
  const n = Number(v);
  return `${n > 0 ? '+' : ''}${n % 1 === 0 ? n : n.toFixed(1)} dB`;
}

// ---------------------------------------------------------------- Construction

function buildPresets() {
  const box = $('presets');
  for (const name of Object.keys(PRESETS)) {
    const b = document.createElement('button');
    b.textContent = name;
    b.onclick = () => {
      state.settings.eq = [...PRESETS[name]];
      state.settings.preset = name;
      renderEq();
      pushSettings();
    };
    box.appendChild(b);
  }
}

function buildEq() {
  const box = $('eq');
  BANDS.forEach((label, i) => {
    const band = document.createElement('div');
    band.className = 'band';
    band.innerHTML = `<div class="val"></div><div class="slot"><input type="range" min="-12" max="12" step="0.5" aria-label="${label} Hz"></div><div class="hz">${label}</div>`;
    const input = band.querySelector('input');
    input.addEventListener('input', () => {
      state.settings.eq[i] = Number(input.value);
      state.settings.preset = matchPreset(state.settings.eq);
      band.querySelector('.val').textContent = fmtDb(input.value);
      renderPresets();
      pushSettings();
    });
    input.addEventListener('dblclick', () => {
      input.value = 0;
      input.dispatchEvent(new Event('input'));
    });
    box.appendChild(band);
  });
}

function matchPreset(eq) {
  for (const [name, values] of Object.entries(PRESETS)) {
    if (values.every((v, i) => v === eq[i])) return name;
  }
  return 'Personnalisé';
}

const FX = {
  width:    { key: 'width',     toUi: (v) => Math.round(v * 100), fromUi: (v) => v / 100, fmt: (v) => `${v} %` },
  ambience: { key: 'ambience',  toUi: (v) => Math.round(v * 100), fromUi: (v) => v / 100, fmt: (v) => `${v} %` },
  bass:     { key: 'bass_db',   toUi: (v) => v, fromUi: (v) => v, fmt: fmtDb },
  preamp:   { key: 'preamp_db', toUi: (v) => v, fromUi: (v) => v, fmt: fmtDb },
};

function buildFx() {
  for (const [id, fx] of Object.entries(FX)) {
    const input = $(id);
    const out = input.parentElement.querySelector('output');
    input.addEventListener('input', () => {
      state.settings[fx.key] = fx.fromUi(Number(input.value));
      out.textContent = fx.fmt(input.value);
      fill(input);
      pushSettings();
    });
    input.addEventListener('dblclick', () => {
      input.value = fx.toUi(0);
      input.dispatchEvent(new Event('input'));
    });
  }
}

// ---------------------------------------------------------------- Affichage

function renderPresets() {
  for (const b of $('presets').children) {
    b.classList.toggle('active', b.textContent === state.settings.preset);
  }
}

function renderEq() {
  [...$('eq').children].forEach((band, i) => {
    const input = band.querySelector('input');
    input.value = state.settings.eq[i];
    band.querySelector('.val').textContent = fmtDb(input.value);
  });
  renderPresets();
}

function renderFx() {
  for (const [id, fx] of Object.entries(FX)) {
    const input = $(id);
    input.value = fx.toUi(state.settings[fx.key]);
    input.parentElement.querySelector('output').textContent = fx.fmt(input.value);
    fill(input);
  }
}

function renderStatus() {
  document.body.classList.toggle('on', state.running);
  $('power').setAttribute('aria-pressed', String(state.running));
  $('status').textContent = state.running ? `Actif · ${state.output}` : 'Désactivé';

  $('autostart').checked = !!state.settings.autostart;
  $('error').hidden = !state.error;
  $('error').textContent = state.error || '';
  $('cable').hidden = !(state.platform === 'windows' && state.cable_missing);

  const select = $('outputs');
  const name = $('output-name');
  if (state.platform === 'windows' && state.outputs.length) {
    select.hidden = false;
    name.hidden = true;
    const wanted = state.settings.output || '';
    const options = [['', 'Automatique'], ...state.outputs.map((o) => [o, o])];
    const signature = JSON.stringify(options);
    if (select.dataset.signature !== signature) {
      select.innerHTML = '';
      for (const [value, label] of options) {
        const opt = document.createElement('option');
        opt.value = value;
        opt.textContent = label;
        select.appendChild(opt);
      }
      select.dataset.signature = signature;
    }
    select.value = wanted;
  } else {
    select.hidden = true;
    name.hidden = false;
    name.textContent = state.platform === 'mac'
      ? `${state.output || '—'} (suit Réglages Système › Son)`
      : state.output || '—';
  }
}

function renderAll() {
  renderEq();
  renderFx();
  renderStatus();
}

// ---------------------------------------------------------------- Actions

$('power').addEventListener('click', async () => {
  if (busy) return;
  busy = true;
  $('power').disabled = true;
  try {
    const next = await invoke('power', { on: !state.running });
    state.running = next.running;
    state.output = next.output;
    state.error = next.error;
    state.settings.power = next.settings.power;
    renderStatus();
  } finally {
    busy = false;
    $('power').disabled = false;
  }
});

$('outputs').addEventListener('change', async (e) => {
  const name = e.target.value || null;
  const next = await invoke('choose_output', { name });
  state.settings.output = next.settings.output;
  state.running = next.running;
  state.output = next.output;
  state.error = next.error;
  renderStatus();
});

$('autostart').addEventListener('change', async (e) => {
  const next = await invoke('set_autostart', { on: e.target.checked });
  state.settings.autostart = next.settings.autostart;
  renderStatus();
});

$('install-cable').addEventListener('click', async (e) => {
  const button = e.target;
  busy = true;
  button.disabled = true;
  button.textContent = 'Installation…';
  try {
    const next = await invoke('install_cable');
    Object.assign(state, { running: next.running, output: next.output, outputs: next.outputs, error: next.error, cable_missing: next.cable_missing });
    state.settings.power = next.settings.power;
    renderStatus();
  } finally {
    busy = false;
    button.disabled = false;
    button.textContent = 'Installer VB-CABLE';
  }
});

// Met à jour l'état (sortie qui change, casque branché…) sans écraser les curseurs.
async function poll() {
  if (busy) return;
  try {
    const next = await invoke('get_state');
    Object.assign(state, { running: next.running, output: next.output, outputs: next.outputs, error: next.error, cable_missing: next.cable_missing });
    renderStatus();
  } catch (e) {
    console.error(e);
  }
}

async function init() {
  buildPresets();
  buildEq();
  buildFx();
  // L'état de l'app est prêt juste après le démarrage : on réessaie un court instant.
  for (let i = 0; i < 50 && !state; i++) {
    try {
      state = await invoke('get_state');
    } catch {
      await new Promise((r) => setTimeout(r, 100));
    }
  }
  if (!state) return;
  renderAll();
  listen('state', (e) => {
    state = e.payload;
    renderAll();
  });
  setInterval(poll, 3000);
  document.addEventListener('visibilitychange', () => document.hidden || poll());
}

init();
