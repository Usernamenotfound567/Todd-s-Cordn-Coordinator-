'use strict';
const $ = (id) => document.getElementById(id);
let key = '',
  rows = [],
  selected = '',
  editing = false,
  busy = false,
  ticket = '';
let noticeTimer;
function notice(text) {
  $('notice').textContent = text;
  $('notice').hidden = !text;
  clearTimeout(noticeTimer);
  noticeTimer = setTimeout(() => ($('notice').hidden = true), 7500);
}
async function api(path, data) {
  const headers = { 'X-Cordn': 'console', 'X-Cordn-Key': key };
  const options = { headers, redirect: 'error' };
  if (data) {
    options.method = 'POST';
    if (data instanceof FormData) options.body = data;
    else {
      headers['Content-Type'] = 'application/json';
      options.body = JSON.stringify(data);
    }
  }
  const response = await fetch('api/' + path, options);
  if (response.status === 401) {
    $('login').hidden = false;
    $('app').hidden = $('lock').hidden = true;
    const attempted = !!key;
    key = '';
    throw Error(attempted ? 'Incorrect console key.' : '');
  }
  if (!response.ok) throw Error((await response.text()).slice(0, 240) || 'Operation failed');
  return response.json();
}
const current = () => rows.find((r) => r.info.id === selected);
function show(row) {
  selected = row.info.id;
  editing = false;
  $('overview').hidden = false;
  $('settings').hidden = true;
  for (const b of $('list').children)
    b.setAttribute('aria-current', String(b.dataset.id === selected));
  $('title').textContent = row.info.name;
  $('server').textContent = row.config.serverName;
  $('state').textContent = row.running ? 'Running' : row.failed ? 'Start failed' : 'Stopped';
  $('state').classList.toggle('on', row.running);
  $('toggle').textContent = row.running ? 'Stop coordinator' : 'Start coordinator';
  $('connected').textContent =
    `${row.health?.connectedRelays || 0} / ${row.config.relayUrls.length}`;
  $('days').textContent = row.config.maxAgeDays + ' days';
  $('size').textContent =
    row.bytes < 1048576
      ? Math.ceil(row.bytes / 1024) + ' KB'
      : (row.bytes / 1048576).toFixed(1) + ' MB';
  $('health').textContent = row.running
    ? row.health?.criticalTaskFailed
      ? 'A runtime task failed. Stop and restart the coordinator.'
      : 'Local process status only. Relay connections do not confirm delivery.'
    : 'Stop and start controls affect this coordinator only.';
  $('edit').disabled = row.running;
  $('edit').textContent = row.running ? 'Stop to edit' : 'Edit settings';
  $('remove').hidden = row.running || rows.length <= 1;
  if ($('public').value !== row[$('format').value]) $('public').value = row[$('format').value];
  $('relays').replaceChildren(...row.config.relayUrls.map(item));
  $('about').textContent = row.config.serverAbout;
  $('website').textContent = row.config.serverWebsite;
  $('announced').textContent = row.config.isAnnounced
    ? 'Service announcement enabled'
    : 'Service announcement disabled';
}
function item(text) {
  const li = document.createElement('li');
  li.textContent = text;
  return li;
}
function edit(row) {
  editing = true;
  $('overview').hidden = true;
  $('settings').hidden = false;
  $('settings').dataset.id = row?.info.id || '';
  $('context').textContent = row?.info.name || 'New identity';
  $('editorTitle').textContent = row ? 'Edit settings' : 'Create a coordinator';
  $('nameField').hidden = !!row;
  $('name').required = !row;
  $('name').value = row?.info.name || `Coordinator ${rows.length + 1}`;
  const c = row?.config;
  $('serverName').value = c?.serverName || 'cordn-server';
  $('description').value = c?.serverAbout || '';
  $('site').value = c?.serverWebsite || '';
  $('announce').checked = !!c?.isAnnounced;
  $('retention').value = c?.maxAgeDays || 30;
  $('urls').value = c?.relayUrls.join('\n') || 'wss://relay.contextvm.org';
  $('cancel').hidden = !rows.length;
  $('save').textContent = row ? 'Save changes' : 'Create stopped coordinator';
}
async function refresh() {
  const state = await api('status');
  rows = state.instances;
  $('login').hidden = true;
  $('app').hidden = false;
  $('lock').hidden = !key;
  $('count').textContent = `${rows.length} / ${state.max}`;
  $('version').textContent = 'v' + state.version;
  $('add').disabled = rows.length >= state.max || !rows.length;
  $('list').replaceChildren(
    ...rows.map((r) => {
      const b = document.createElement('button'),
        name = document.createElement('span'),
        state = document.createElement('small');
      name.textContent = r.info.name;
      state.textContent = r.running ? 'Running' : r.failed ? 'Start failed' : 'Stopped';
      b.dataset.id = r.info.id;
      b.classList.toggle('on', r.running);
      name.append(state);
      b.append(name);
      b.onclick = () => show(r);
      return b;
    }),
  );
  if (!editing) rows.length ? show(current() || rows[0]) : edit(null);
}
async function perform(fn) {
  if (busy) return;
  busy = true;
  $('app').inert = true;
  $('login').inert = true;
  try {
    await fn();
  } catch (e) {
    notice(e.message);
  } finally {
    busy = false;
    $('app').inert = false;
    $('login').inert = false;
  }
}
function change(data) {
  return perform(async () => {
    const result = await api('command', data);
    selected = result.id || selected;
    editing = false;
    await refresh();
  });
}
$('login').onsubmit = (e) => {
  e.preventDefault();
  key = $('key').value.trim();
  $('key').value = '';
  perform(refresh);
};
$('lock').onclick = () => {
  key = '';
  location.reload();
};
$('add').onclick = () => edit(null);
$('cancel').onclick = () => show(current() || rows[0]);
$('edit').onclick = () => edit(current());
$('toggle').onclick = () => change({ action: current().running ? 'stop' : 'start', id: selected });
$('remove').onclick = () => {
  if (
    confirm(`Permanently delete ${current().info.name}, its private identity and stored messages?`)
  )
    change({ action: 'delete', id: selected });
};
$('format').onchange = () => show(current());
$('copy').onclick = async () => {
  try {
    await navigator.clipboard.writeText($('public').value);
    notice('Public identity copied.');
  } catch {
    $('public').select();
    notice('Copy the selected public identity.');
  }
};
$('settings').onsubmit = (e) => {
  e.preventDefault();
  const id = e.target.dataset.id;
  change({
    action: id ? 'save' : 'add',
    id,
    name: $('name').value.trim(),
    config: {
      serverName: $('serverName').value.trim(),
      relayUrls: $('urls').value.split(/\s+/).filter(Boolean),
      serverAbout: $('description').value.trim() || null,
      serverWebsite: $('site').value.trim() || null,
      maxAgeDays: Number($('retention').value),
      isAnnounced: $('announce').checked,
    },
  });
};
function operation() {
  const exp = $('operation').value === 'export';
  $('fileLabel').hidden = exp;
  $('file').required = !exp;
  $('repeatLabel').hidden = !exp;
  $('repeat').required = exp;
  $('hint').textContent = exp
    ? 'Initialize and stop every coordinator before exporting.'
    : 'All coordinators must fit. Existing data is never replaced.';
  $('submitTransfer').textContent = exp ? 'Download encrypted backup' : 'Verify and preview';
  $('transferMessage').textContent = '';
}
$('operation').onchange = operation;
$('backup').onclick = () => {
  $('operation').value = rows.length ? 'export' : 'import';
  operation();
  $('transfer').showModal();
};
$('close').onclick = () => $('transfer').close();
$('transfer').onclose = () => {
  if (ticket) api('command', { action: 'cancel', ticket }).catch(() => {});
  ticket = '';
  $('transferForm').reset();
  $('transferForm').hidden = false;
  $('preview').hidden = true;
};
$('transfer').oncancel = (e) => {
  if (busy) e.preventDefault();
};
function transfer(fn) {
  perform(async () => {
    $('transferForm').inert = true;
    $('close').disabled = $('confirmImport').disabled = true;
    $('transferMessage').textContent = 'Working…';
    try {
      await fn();
    } catch (e) {
      $('transferMessage').textContent = e.message;
    } finally {
      $('transferForm').inert = false;
      $('close').disabled = $('confirmImport').disabled = false;
    }
  });
}
$('transferForm').onsubmit = (e) => {
  e.preventDefault();
  transfer(async () => {
    const p = $('pass').value,
      exp = $('operation').value === 'export';
    if (exp && p !== $('repeat').value) throw Error('Passphrases do not match.');
    $('pass').value = $('repeat').value = '';
    if (exp) {
      const result = await api('export', { passphrase: p });
      $('ticket').value = result.ticket;
      $('download').submit();
      $('transfer').close();
      return;
    }
    const body = new FormData();
    body.append('passphrase', p);
    body.append('archive', $('file').files[0]);
    const result = await api('inspect', body);
    const m = result.manifest;
    ticket = result.ticket;
    $('names').replaceChildren(...m.instances.map((r) => item(r.name)));
    $('capacity').textContent =
      `${m.count} coordinators from v${m.app}, ${result.free} free slots.`;
    $('transferForm').hidden = true;
    $('preview').hidden = false;
    $('confirmImport').hidden = m.count > result.free;
    $('transferMessage').textContent =
      m.count > result.free
        ? 'Not enough slots. Nothing imported.'
        : 'Preview expires in five minutes.';
  });
};
$('confirmImport').onclick = () =>
  transfer(async () => {
    const r = await api('command', { action: 'confirm', ticket });
    ticket = '';
    selected = r.id;
    editing = false;
    $('transfer').close();
    await refresh();
    notice('Added: ' + r.names.join(', '));
  });
perform(refresh);
setInterval(() => {
  if (!busy && !editing && !$('app').hidden && !$('transfer').open && !document.hidden)
    perform(refresh);
}, 10000);
