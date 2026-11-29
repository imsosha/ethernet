const WORD = 'Ethernet';
const STAGE_ORDER = ['prepare', 'download', 'verify', 'extract', 'shortcuts', 'done'];

function invokeTauri(cmd, args) {
  const payload = args || {};
  if (window.__TAURI_INTERNALS__ && typeof window.__TAURI_INTERNALS__.invoke === 'function') {
    return window.__TAURI_INTERNALS__.invoke(cmd, payload);
  }
  if (window.__TAURI__ && window.__TAURI__.core && typeof window.__TAURI__.core.invoke === 'function') {
    return window.__TAURI__.core.invoke(cmd, payload);
  }
  return Promise.reject(new Error('Tauri IPC unavailable'));
}

function listenTauri(event, handler) {
  if (window.__TAURI__ && window.__TAURI__.event && typeof window.__TAURI__.event.listen === 'function') {
    return window.__TAURI__.event.listen(event, handler);
  }
  return Promise.resolve(() => {});
}

// --- Signature Ethernet Gooey Wordmark (1:1 with EthernetAnimatedLogo.tsx) ---
function initAnimatedLogo() {
  const stage = document.getElementById('logo-stage');
  const wordmark = document.getElementById('wordmark');
  const blurNode = document.querySelector('[data-goo-blur="primary"]');
  if (!stage || !wordmark) return;

  const chars = WORD.split('');
  wordmark.innerHTML = '';
  const els = chars.map((ch) => {
    const span = document.createElement('span');
    span.className = 'char';
    span.textContent = ch;
    wordmark.appendChild(span);
    return span;
  });

  const springs = chars.map(() => ({ x: 0, y: 0, vx: 0, vy: 0, rot: 0, vrot: 0, scale: 1, vscale: 0 }));
  const pointer = { x: 0, y: 0, active: false };
  let blurVal = 2.1;
  let blurVel = 0;

  stage.addEventListener('pointermove', (e) => {
    pointer.x = e.clientX;
    pointer.y = e.clientY;
    pointer.active = true;
  });
  stage.addEventListener('pointerleave', () => {
    pointer.active = false;
  });

  function frame(now) {
    const t = now * 0.001;
    let maxProx = 0;
    els.forEach((el, i) => {
      const s = springs[i];
      let tx = Math.sin(t * 1.35 + i * 1.25) * 1.85;
      let ty = Math.cos(t * 1.05 + i * 0.9) * 2.4;
      let trot = Math.sin(t * 0.9 + i * 1.45) * 2.1;
      let tscale = 1 + Math.sin(t * 1.15 + i * 1.1) * 0.022;

      if (pointer.active) {
        const rect = el.getBoundingClientRect();
        const cx = rect.left + rect.width / 2 - s.x;
        const cy = rect.top + rect.height / 2 - s.y;
        const dx = pointer.x - cx;
        const dy = pointer.y - cy;
        const dist = Math.hypot(dx, dy);
        if (dist < 135) {
          const prox = Math.pow(1 - dist / 135, 1.35);
          if (prox > maxProx) maxProx = prox;
          tx += Math.min(9, Math.max(-9, dx * 0.22 * prox));
          ty += Math.min(7, Math.max(-7, dy * 0.2 * prox)) + Math.sin(t * 7.5 + i * 0.9) * 2.2 * prox;
          trot += Math.min(7, Math.max(-7, (dx / 135) * -6.5 * prox));
          tscale += 0.075 * prox;
        }
      }

      s.vx = (s.vx + (tx - s.x) * 0.14) * 0.74;
      s.vy = (s.vy + (ty - s.y) * 0.14) * 0.74;
      s.vrot = (s.vrot + (trot - s.rot) * 0.14) * 0.74;
      s.vscale = (s.vscale + (tscale - s.scale) * 0.14) * 0.74;

      s.x += s.vx;
      s.y += s.vy;
      s.rot += s.vrot;
      s.scale += s.vscale;

      el.style.transform = `translate3d(${s.x.toFixed(2)}px, ${s.y.toFixed(2)}px, 0) rotate(${s.rot.toFixed(2)}deg) scale(${s.scale.toFixed(3)})`;
    });

    const targetBlur = pointer.active ? (2.3 + maxProx * 2.0) : 2.1;
    blurVel = (blurVel + (targetBlur - blurVal) * 0.16) * 0.74;
    blurVal = Math.max(1.2, blurVal + blurVel);
    if (blurNode) {
      blurNode.setAttribute('stdDeviation', blurVal.toFixed(2));
    }
    requestAnimationFrame(frame);
  }
  requestAnimationFrame(frame);
}

// --- Release Notes Sanitizer ---
function formatReleaseNotes(raw) {
  if (!raw || typeof raw !== 'string') return '';
  let text = raw
    .replace(/!\[[^\]]*\]\([^)]*\)/g, '')
    .replace(/<[^>]*>/g, '')
    .replace(/\[([^\]]+)\]\([^)]*\)/g, '$1')
    .replace(/^#{1,6}\s+/gm, '')
    .replace(/(\*\*|__|\*|`|~)/g, '')
    .replace(/\r\n/g, '\n')
    .replace(/\n{3,}/g, '\n\n')
    .trim();
  return text;
}

// --- Installer State & UI ---
let config = null;
let variants = [];
let selectedIndex = -1;
let isDropdownOpen = false;

const views = {
  setup: document.getElementById('view-setup'),
  progress: document.getElementById('view-progress'),
  done: document.getElementById('view-done'),
};

const variantDropdown = document.getElementById('variant-dropdown');
const variantTrigger = document.getElementById('variant-trigger');
const variantTriggerTitle = document.getElementById('variant-trigger-title');
const variantTriggerMeta = document.getElementById('variant-trigger-meta');
const variantMenu = document.getElementById('variant-menu');
const channelPill = document.getElementById('channel-pill');
const releaseNotes = document.getElementById('release-notes');
const installDirInput = document.getElementById('install-dir-input');
const installModePill = document.getElementById('install-mode-pill');
const chkStartMenu = document.getElementById('chk-start-menu');
const chkDesktop = document.getElementById('chk-desktop');
const setupError = document.getElementById('setup-error');
const btnInstall = document.getElementById('btn-install');
const btnRefresh = document.getElementById('btn-refresh');
const btnBrowse = document.getElementById('btn-browse');

const progressTitle = document.getElementById('progress-title');
const progressDetail = document.getElementById('progress-detail');
const progressPct = document.getElementById('progress-pct');
const progressFill = document.getElementById('progress-fill');
const progressBytes = document.getElementById('progress-bytes');
const progressSpeed = document.getElementById('progress-speed');
const progressError = document.getElementById('progress-error');
const progressRetryRow = document.getElementById('progress-retry-row');

function switchView(name) {
  closeDropdown();
  Object.entries(views).forEach(([k, el]) => {
    if (el) el.classList.toggle('active', k === name);
  });
}

function formatBytes(bytes) {
  if (!bytes || bytes <= 0) return '0 МБ';
  const mb = bytes / (1024 * 1024);
  if (mb >= 1) return `${mb.toFixed(1)} МБ`;
  return `${Math.round(bytes / 1024)} КБ`;
}

function formatSpeed(bps) {
  if (!bps || bps <= 0) return '';
  return `${(bps / (1024 * 1024)).toFixed(1)} МБ/с`;
}

function getSelectedVariant() {
  return selectedIndex >= 0 && variants[selectedIndex] ? variants[selectedIndex] : null;
}

function setDropdownOpen(nextOpen) {
  if (variantTrigger.disabled && nextOpen) return;
  isDropdownOpen = Boolean(nextOpen);
  variantDropdown.classList.toggle('open', isDropdownOpen);
  variantTrigger.setAttribute('aria-expanded', isDropdownOpen ? 'true' : 'false');
  variantMenu.hidden = !isDropdownOpen;
}

function closeDropdown() {
  setDropdownOpen(false);
}

function createCheckSvg() {
  const svg = document.createElementNS('http://www.w3.org/2000/svg', 'svg');
  svg.setAttribute('viewBox', '0 0 20 20');
  svg.setAttribute('fill', 'none');
  svg.setAttribute('stroke', 'currentColor');
  svg.setAttribute('stroke-width', '2.2');
  svg.setAttribute('stroke-linecap', 'round');
  svg.setAttribute('stroke-linejoin', 'round');
  svg.setAttribute('class', 'dropdown-item-check');
  const poly = document.createElementNS('http://www.w3.org/2000/svg', 'polyline');
  poly.setAttribute('points', '4.5 10.5 8.5 14.5 15.5 6');
  svg.appendChild(poly);
  return svg;
}

function renderDropdownMenu() {
  variantMenu.innerHTML = '';
  variants.forEach((v, idx) => {
    const item = document.createElement('button');
    item.type = 'button';
    item.className = 'eth-dropdown-item';
    if (idx === selectedIndex) item.classList.add('selected');
    item.setAttribute('role', 'option');
    item.setAttribute('aria-selected', idx === selectedIndex ? 'true' : 'false');

    const main = document.createElement('span');
    main.className = 'dropdown-item-main';

    const title = document.createElement('span');
    title.className = 'dropdown-item-title';
    const pre = v.prerelease ? ' • Pre' : '';
    title.textContent = `${v.tag}${pre} — ${v.label}`;

    const sub = document.createElement('span');
    sub.className = 'dropdown-item-sub';
    const sizeStr = v.size ? formatBytes(v.size) : '';
    sub.textContent = [v.assetName, sizeStr].filter(Boolean).join(' • ');

    main.appendChild(title);
    main.appendChild(sub);
    item.appendChild(main);
    item.appendChild(createCheckSvg());

    item.addEventListener('click', () => {
      selectedIndex = idx;
      renderDropdownMenu();
      refreshInstallButtonAndPills();
      closeDropdown();
    });

    variantMenu.appendChild(item);
  });
}

function refreshInstallButtonAndPills() {
  const v = getSelectedVariant();
  if (!v) {
    channelPill.textContent = 'Нет релизов';
    variantTriggerTitle.textContent = 'Нет доступных релизов';
    variantTriggerMeta.textContent = '';
    releaseNotes.textContent = '';
    releaseNotes.hidden = true;
    btnInstall.disabled = true;
    return;
  }

  const pre = v.prerelease ? ' [Pre]' : '';
  variantTriggerTitle.textContent = `${v.tag}${pre} — ${v.label}`;
  variantTriggerMeta.textContent = v.size ? formatBytes(v.size) : '';

  const chLabel = v.channel === 'stable'
    ? (variants[0]?.id === v.id ? 'Latest' : 'Stable')
    : v.channel.toUpperCase();
  channelPill.textContent = chLabel;

  const cleanedNotes = formatReleaseNotes(v.notes);
  if (cleanedNotes) {
    releaseNotes.textContent = cleanedNotes;
    releaseNotes.hidden = false;
  } else {
    releaseNotes.textContent = '';
    releaseNotes.hidden = true;
  }

  const hasExisting = Boolean(config && config.hasExistingExe);
  const installedVer = config?.installedVersion;
  if (hasExisting) {
    installModePill.textContent = installedVer ? `Обновление v${installedVer} → v${v.version}` : 'Обновление';
    installModePill.className = 'pill pill-update';
    btnInstall.textContent = `Обновить до v${v.version}`;
  } else {
    installModePill.textContent = 'Новая установка';
    installModePill.className = 'pill pill-neutral';
    btnInstall.textContent = `Установить Ethernet v${v.version}`;
  }
  btnInstall.disabled = !installDirInput.value.trim();
}

async function loadReleases() {
  btnRefresh.classList.add('spinning');
  setupError.hidden = true;
  variantTrigger.disabled = true;
  variantTriggerTitle.textContent = 'Поиск релизов на GitHub...';
  variantTriggerMeta.textContent = '';
  closeDropdown();
  btnInstall.disabled = true;
  channelPill.textContent = 'Загрузка...';

  try {
    variants = await invokeTauri('fetch_releases', { repo: config?.repo || 'imsosha/ethernet' });
    selectedIndex = variants.length > 0 ? 0 : -1;
    if (config?.lastVariantId) {
      const savedIdx = variants.findIndex((v) => v.id === config.lastVariantId);
      if (savedIdx >= 0) selectedIndex = savedIdx;
    }
    variantTrigger.disabled = variants.length === 0;
    renderDropdownMenu();
    refreshInstallButtonAndPills();
  } catch (err) {
    const msg = typeof err === 'string' ? err : (err?.message || 'Ошибка загрузки списка релизов');
    setupError.textContent = msg;
    setupError.hidden = false;
    variants = [];
    selectedIndex = -1;
    renderDropdownMenu();
    variantTriggerTitle.textContent = 'Не удалось загрузить релизы';
    variantTriggerMeta.textContent = '';
    channelPill.textContent = 'Ошибка';
    releaseNotes.textContent = '';
    releaseNotes.hidden = true;
  } finally {
    btnRefresh.classList.remove('spinning');
  }
}

function updateStepsVisual(activeStage) {
  const activeIdx = STAGE_ORDER.indexOf(activeStage);
  document.querySelectorAll('#steps-list .step-item').forEach((el) => {
    const st = el.getAttribute('data-stage');
    const idx = STAGE_ORDER.indexOf(st);
    el.classList.remove('active', 'done');
    if (activeStage === 'done' || (activeIdx >= 0 && idx < activeIdx)) {
      el.classList.add('done');
    } else if (idx === activeIdx) {
      el.classList.add('active');
    }
  });
}

async function runInstall() {
  const variant = getSelectedVariant();
  if (!variant) return;

  setupError.hidden = true;
  progressError.hidden = true;
  progressRetryRow.hidden = true;
  progressFill.style.width = '4%';
  progressPct.textContent = '4%';
  progressBytes.textContent = '0 МБ';
  progressSpeed.textContent = '';
  updateStepsVisual('prepare');
  switchView('progress');

  try {
    const updatedCfg = await invokeTauri('start_install', {
      request: {
        installDir: installDirInput.value.trim(),
        version: variant.version,
        variantId: variant.id,
        channel: variant.channel,
        assetName: variant.asset_name || variant.assetName,
        assetKind: variant.asset_kind || variant.assetKind,
        downloadUrl: variant.download_url || variant.downloadUrl,
        checksumUrl: variant.checksum_url || variant.checksumUrl || null,
        createStartMenuShortcut: Boolean(chkStartMenu.checked),
        createDesktopShortcut: Boolean(chkDesktop.checked),
      },
    });
    config = updatedCfg;
    document.getElementById('done-title').textContent = `Ethernet v${variant.version} установлен`;
    document.getElementById('done-sub').textContent = `Папка: ${updatedCfg.installDir}. Пользовательские настройки, темы и плагины сохранены.`;
    switchView('done');
  } catch (err) {
    const msg = typeof err === 'string' ? err : (err?.message || 'Неизвестная ошибка установки');
    progressError.textContent = msg;
    progressError.hidden = false;
    progressRetryRow.hidden = false;
  }
}

async function init() {
  initAnimatedLogo();

  const titlebar = document.getElementById('titlebar');
  titlebar?.addEventListener('pointerdown', (e) => {
    if (e.button !== 0 || e.target.closest('button')) return;
    invokeTauri('window_start_drag').catch(() => {});
  });
  document.getElementById('btn-minimize')?.addEventListener('click', () => {
    invokeTauri('window_minimize').catch(() => {});
  });
  document.getElementById('btn-close')?.addEventListener('click', () => {
    invokeTauri('window_close').catch(() => {});
  });

  variantTrigger.addEventListener('click', (e) => {
    e.stopPropagation();
    setDropdownOpen(!isDropdownOpen);
  });

  document.addEventListener('pointerdown', (e) => {
    if (isDropdownOpen && !variantDropdown.contains(e.target)) {
      closeDropdown();
    }
  });

  document.addEventListener('keydown', (e) => {
    if (!isDropdownOpen) return;
    if (e.key === 'Escape') {
      closeDropdown();
      variantTrigger.focus();
    } else if (e.key === 'ArrowDown' && variants.length > 0) {
      e.preventDefault();
      selectedIndex = (selectedIndex + 1) % variants.length;
      renderDropdownMenu();
      refreshInstallButtonAndPills();
    } else if (e.key === 'ArrowUp' && variants.length > 0) {
      e.preventDefault();
      selectedIndex = (selectedIndex - 1 + variants.length) % variants.length;
      renderDropdownMenu();
      refreshInstallButtonAndPills();
    } else if (e.key === 'Enter') {
      closeDropdown();
    }
  });

  await listenTauri('installer:progress', (ev) => {
    const p = ev?.payload;
    if (!p) return;
    progressTitle.textContent = p.message || '';
    progressDetail.textContent = p.detail || '';
    const pct = Math.max(0, Math.min(100, Math.round(p.percent || 0)));
    progressPct.textContent = `${pct}%`;
    progressFill.style.width = `${pct}%`;
    if (p.totalBytes > 0) {
      progressBytes.textContent = `${formatBytes(p.downloadedBytes)} / ${formatBytes(p.totalBytes)}`;
    } else if (p.downloadedBytes > 0) {
      progressBytes.textContent = formatBytes(p.downloadedBytes);
    }
    progressSpeed.textContent = formatSpeed(p.speedBps);
    updateStepsVisual(p.stage);
  });

  try {
    config = await invokeTauri('get_installer_config');
    installDirInput.value = config.installDir || '';
    chkStartMenu.checked = config.createStartMenuShortcut !== false;
    chkDesktop.checked = Boolean(config.createDesktopShortcut);
  } catch (err) {
    setupError.textContent = 'Не удалось загрузить конфигурацию установщика.';
    setupError.hidden = false;
  }

  btnRefresh.addEventListener('click', loadReleases);

  const persistPrefs = async () => {
    try {
      config = await invokeTauri('save_installer_config', {
        installDir: installDirInput.value.trim(),
        createStartMenuShortcut: Boolean(chkStartMenu.checked),
        createDesktopShortcut: Boolean(chkDesktop.checked),
      });
      refreshInstallButtonAndPills();
    } catch (err) {
      setupError.textContent = typeof err === 'string' ? err : (err?.message || 'Ошибка пути');
      setupError.hidden = false;
    }
  };

  btnBrowse.addEventListener('click', async () => {
    try {
      const picked = await invokeTauri('pick_install_dir', { currentDir: installDirInput.value.trim() });
      if (picked) {
        installDirInput.value = picked;
        setupError.hidden = true;
        await persistPrefs();
      }
    } catch {}
  });
  chkStartMenu.addEventListener('change', persistPrefs);
  chkDesktop.addEventListener('change', persistPrefs);

  btnInstall.addEventListener('click', runInstall);
  document.getElementById('btn-retry')?.addEventListener('click', runInstall);
  document.getElementById('btn-back-setup')?.addEventListener('click', () => {
    switchView('setup');
    refreshInstallButtonAndPills();
  });

  document.getElementById('btn-open-folder')?.addEventListener('click', () => {
    invokeTauri('open_install_dir', { installDir: installDirInput.value.trim() }).catch(() => {});
  });
  document.getElementById('btn-launch')?.addEventListener('click', () => {
    invokeTauri('launch_ethernet', { installDir: installDirInput.value.trim() })
      .then(() => invokeTauri('window_close'))
      .catch((err) => {
        progressError.textContent = typeof err === 'string' ? err : 'Не удалось запустить Ethernet';
        progressError.hidden = false;
      });
  });

  await loadReleases();
}

init();
