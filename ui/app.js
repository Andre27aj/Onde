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
// Modes : un clic règle tout le son (égaliseur, effets et volume).
const FLAT = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
const MODES = {
  'Normal':  { hint: "Son d'origine", eq: FLAT, preamp_db: 0, bass_db: 0, width: 0, ambience: 0, clarity: 0, dynamics: 0, boost_db: 0 },
  'Musique': { hint: 'Basses et aigus relevés', eq: [3, 3, 2, 0, -1, 0, 1, 2, 3, 3], preamp_db: -3, bass_db: 3, width: 0.4, ambience: 0.12, clarity: 0.3, dynamics: 0.2, boost_db: 6 },
  'MacBook': { hint: 'Optimisé haut-parleurs', eq: [-12, -6, 3, 4, 1, 0, 1, 2, 2, 1], preamp_db: -2, bass_db: 0, width: 0.45, ambience: 0.08, clarity: 0.35, dynamics: 0.45, boost_db: 10 },
  'Ampli':   { hint: 'Le plus fort possible', eq: [-6, -2, 2, 2, 1, 1, 2, 2, 1, 0], preamp_db: 0, bass_db: 2, width: 0.3, ambience: 0, clarity: 0.3, dynamics: 0.85, boost_db: 18 },
  'Film':    { hint: 'Voix en avant, 3D', eq: [2, 2, 0, -1, 1, 3, 3, 2, 1, 0], preamp_db: -2, bass_db: 3, width: 0.6, ambience: 0.15, clarity: 0.2, dynamics: 0.6, boost_db: 6 },
};
const MODE_KEYS = ['preamp_db', 'bass_db', 'width', 'ambience', 'clarity', 'dynamics', 'boost_db'];

// Ce qu'un préréglage perso enregistre en plus de l'égaliseur.
const SOUND_KEYS = ['preamp_db', 'bass_db', 'width', 'ambience', 'clarity', 'dynamics'];

const $ = (id) => document.getElementById(id);
let state = null;
let busy = false;
let naming = false;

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

const pct = (v) => `${v} %`;

// ---------------------------------------------------------------- Préréglages

function userPresets() {
  return state.settings.user_presets || [];
}

function matchPreset() {
  const s = state.settings;
  const user = userPresets().find((p) => p.name === s.preset);
  if (user && user.eq.every((v, i) => v === s.eq[i]) && SOUND_KEYS.every((k) => user[k] === s[k])) return user.name;
  for (const [name, values] of Object.entries(PRESETS)) {
    if (values.every((v, i) => v === s.eq[i])) return name;
  }
  return 'Personnalisé';
}

function renderPresets() {
  const box = $('presets');
  box.innerHTML = '';
  const add = (name, cls, onClick) => {
    const b = document.createElement('button');
    b.textContent = name;
    if (cls) b.className = cls;
    b.classList.toggle('active', name === state.settings.preset && !cls?.includes('save'));
    b.onclick = onClick;
    box.appendChild(b);
    return b;
  };

  for (const name of Object.keys(PRESETS)) {
    add(name, '', () => {
      state.settings.eq = [...PRESETS[name]];
      state.settings.preset = name;
      renderAll();
      pushSettings();
    });
  }
  for (const p of userPresets()) {
    const b = add(p.name, 'user', () => {
      state.settings.eq = [...p.eq];
      for (const k of SOUND_KEYS) state.settings[k] = p[k];
      state.settings.preset = p.name;
      renderAll();
      pushSettings();
    });
    const del = document.createElement('span');
    del.className = 'del';
    del.textContent = ' ×';
    del.title = `Supprimer « ${p.name} »`;
    del.onclick = (e) => {
      e.stopPropagation();
      state.settings.user_presets = userPresets().filter((u) => u.name !== p.name);
      if (state.settings.preset === p.name) state.settings.preset = matchPreset();
      renderPresets();
      pushSettings();
    };
    b.appendChild(del);
  }

  if (naming) {
    const input = document.createElement('input');
    input.placeholder = 'Nom du préréglage';
    input.maxLength = 24;
    input.onkeydown = (e) => {
      if (e.key === 'Enter') savePreset(input.value.trim());
      if (e.key === 'Escape') { naming = false; renderPresets(); }
    };
    input.onblur = () => { if (naming) { naming = false; renderPresets(); } };
    box.appendChild(input);
    input.focus();
  } else {
    add('+ Enregistrer', 'save', () => { naming = true; renderPresets(); });
  }
}

function savePreset(name) {
  naming = false;
  if (!name) return renderPresets();
  const s = state.settings;
  const preset = { name, eq: [...s.eq] };
  for (const k of SOUND_KEYS) preset[k] = s[k];
  s.user_presets = [...userPresets().filter((p) => p.name !== name), preset];
  s.preset = name;
  renderPresets();
  pushSettings();
}

// ---------------------------------------------------------------- Modes

function currentMode() {
  const s = state.settings;
  for (const [name, m] of Object.entries(MODES)) {
    if (m.eq.every((v, i) => v === s.eq[i]) && MODE_KEYS.every((k) => m[k] === s[k])) return name;
  }
  return null;
}

function renderModes() {
  const box = $('modes');
  const active = currentMode();
  if (!box.children.length) {
    for (const [name, m] of Object.entries(MODES)) {
      const b = document.createElement('button');
      b.dataset.mode = name;
      b.innerHTML = `<b>${name}</b><small>${m.hint}</small>`;
      b.onclick = () => {
        const s = state.settings;
        s.eq = [...m.eq];
        for (const k of MODE_KEYS) s[k] = m[k];
        s.preset = matchPreset();
        renderAll();
        pushSettings();
      };
      box.appendChild(b);
    }
  }
  for (const b of box.children) b.classList.toggle('active', b.dataset.mode === active);
}

// ---------------------------------------------------------------- Égaliseur

function buildEq() {
  const box = $('eq');
  BANDS.forEach((label, i) => {
    const band = document.createElement('div');
    band.className = 'band';
    band.innerHTML = `<div class="val"></div><div class="slot"><input type="range" min="-12" max="12" step="0.5" aria-label="${label} Hz"></div><div class="hz">${label}</div>`;
    const input = band.querySelector('input');
    input.addEventListener('input', () => {
      state.settings.eq[i] = Number(input.value);
      band.querySelector('.val').textContent = fmtDb(input.value);
      changed();
    });
    input.addEventListener('dblclick', () => {
      input.value = 0;
      input.dispatchEvent(new Event('input'));
    });
    box.appendChild(band);
  });
}

function renderEq() {
  [...$('eq').children].forEach((band, i) => {
    const input = band.querySelector('input');
    input.value = state.settings.eq[i];
    band.querySelector('.val').textContent = fmtDb(input.value);
  });
}

// Un réglage a bougé : le préréglage affiché devient « Personnalisé » si besoin.
function changed() {
  renderModes();
  const before = state.settings.preset;
  state.settings.preset = matchPreset();
  if (state.settings.preset !== before) renderPresets();
  pushSettings();
}

// ---------------------------------------------------------------- Curseurs d'effets

const SLIDERS = {
  boost:    { key: 'boost_db',  toUi: (v) => v, fromUi: (v) => v, fmt: (v) => (Number(v) ? fmtDb(v) : '0 dB') },
  width:    { key: 'width',     toUi: (v) => Math.round(v * 100), fromUi: (v) => v / 100, fmt: pct },
  ambience: { key: 'ambience',  toUi: (v) => Math.round(v * 100), fromUi: (v) => v / 100, fmt: pct },
  bass:     { key: 'bass_db',   toUi: (v) => v, fromUi: (v) => v, fmt: fmtDb },
  clarity:  { key: 'clarity',   toUi: (v) => Math.round(v * 100), fromUi: (v) => v / 100, fmt: pct },
  dynamics: { key: 'dynamics',  toUi: (v) => Math.round(v * 100), fromUi: (v) => v / 100, fmt: pct },
  preamp:   { key: 'preamp_db', toUi: (v) => v, fromUi: (v) => v, fmt: fmtDb },
  balance:  { key: 'balance',   toUi: (v) => Math.round(v * 100), fromUi: (v) => v / 100, fmt: null },
};

function buildSliders() {
  for (const [id, sl] of Object.entries(SLIDERS)) {
    const input = $(id);
    const out = input.parentElement.querySelector('output');
    input.addEventListener('input', () => {
      state.settings[sl.key] = sl.fromUi(Number(input.value));
      if (out && sl.fmt) out.textContent = sl.fmt(input.value);
      fill(input);
      if (id === 'boost' || id === 'balance') { renderModes(); pushSettings(); } // hors préréglages
      else changed();
    });
    input.addEventListener('dblclick', () => {
      input.value = sl.toUi(0);
      input.dispatchEvent(new Event('input'));
    });
  }
  $('mono').addEventListener('change', (e) => {
    state.settings.mono = e.target.checked;
    pushSettings();
  });
}

function renderSliders() {
  for (const [id, sl] of Object.entries(SLIDERS)) {
    const input = $(id);
    input.value = sl.toUi(state.settings[sl.key] ?? 0);
    const out = input.parentElement.querySelector('output');
    if (out && sl.fmt) out.textContent = sl.fmt(input.value);
    fill(input);
  }
  $('mono').checked = !!state.settings.mono;
}

// ---------------------------------------------------------------- État

function renderStatus() {
  document.body.classList.toggle('on', state.running);
  $('power').setAttribute('aria-pressed', String(state.running));
  $('status').textContent = state.running ? `Actif · ${state.output}` : 'Désactivé';
  $('status').title = $('status').textContent;
  $('autostart').checked = !!state.settings.autostart;

  $('error').hidden = !state.error;
  $('error').textContent = state.error || '';
  $('cable').hidden = !(state.platform === 'windows' && state.cable_missing);

  const select = $('outputs');
  const name = $('output-name');
  if (state.platform === 'windows' && state.outputs.length) {
    select.hidden = false;
    name.hidden = true;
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
    select.value = state.settings.output || '';
  } else {
    select.hidden = true;
    name.hidden = false;
    name.textContent = state.output || '—';
    name.title = state.platform === 'mac' ? 'Suit la sortie choisie dans Réglages Système › Son' : '';
  }
}

function renderAll() {
  renderModes();
  renderEq();
  renderSliders();
  renderPresets();
  renderStatus();
}

// ---------------------------------------------------------------- Actions

$('power').addEventListener('click', async () => {
  if (busy) return;
  busy = true;
  $('power').disabled = true;
  try {
    const next = await invoke('power', { on: !state.running });
    Object.assign(state, { running: next.running, output: next.output, error: next.error });
    state.settings.power = next.settings.power;
    renderStatus();
  } finally {
    busy = false;
    $('power').disabled = false;
  }
});

$('outputs').addEventListener('change', async (e) => {
  const next = await invoke('choose_output', { name: e.target.value || null });
  state.settings.output = next.settings.output;
  Object.assign(state, { running: next.running, output: next.output, error: next.error });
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

// ---------------------------------------------------------------- Niveaux

// -60 dBFS → barre vide, 0 dBFS → pleine.
const meterWidth = (db) => `${Math.max(0, Math.min(100, ((db + 60) / 60) * 100))}%`;
let silentSince = null;

async function pollLevels() {
  if (!state || !state.running) {
    $('meters').hidden = true;
    $('silent').hidden = true;
    silentSince = null;
    return;
  }
  try {
    const [input, output] = await invoke('levels');
    $('meters').hidden = false;
    $('m-in').style.width = meterWidth(input);
    $('m-out').style.width = meterWidth(output);
    $('m-out').classList.toggle('hot', output > -1.5);
    // Plus de 8 s de silence total en entrée : probablement l'autorisation qui manque.
    if (input > -100) silentSince = null;
    else silentSince ??= Date.now();
    $('silent').hidden = !(silentSince && Date.now() - silentSince > 8000);
  } catch (e) {
    $('error').hidden = false;
    $('error').textContent = `Niveaux indisponibles : ${e}`;
  }
}

async function init() {
  buildEq();
  buildSliders();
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
  setInterval(pollLevels, 100);
  document.addEventListener('visibilitychange', () => document.hidden || poll());
}

init();
