'use strict'

const byId = id => document.getElementById(id)
const checks = [...document.querySelectorAll('.choice input')]
const channel = new MessageChannel()
const port = channel.port1
const origin = new URL(location.href).origin
let serial = 0
let devices = []
let current = null
let page = 0
let busy = false

function request(message, expected) {
  const id = 'gertybox-' + ++serial
  return new Promise((resolve, reject) => {
    const timeout = setTimeout(() => {
      port.removeEventListener('message', receive)
      reject(new Error('LNbits did not respond. Reload the page to reconnect.'))
    }, 20000)
    function receive({data}) {
      if (data?.type !== expected || data.id !== id) return
      clearTimeout(timeout)
      port.removeEventListener('message', receive)
      if (data.ok === false) reject(new Error(data.error || 'Request failed.'))
      else resolve(data.data)
    }
    port.addEventListener('message', receive)
    if (message)
      port.postMessage({type: 'lnbits-extension:request', id, ...message})
    else
      window.parent.postMessage(
        {type: 'lnbits-extension:connect', id},
        origin,
        [channel.port2]
      )
  })
}

function api(path, method = 'GET', body = null) {
  return request(
    {action: 'api', method, path: '/api/v1/ext/gertybox' + path, body},
    'lnbits-extension:response'
  )
}

async function perform(work) {
  if (busy) return
  busy = true
  byId('editor').disabled = true
  byId('status').className = ''
  byId('status').textContent = 'Working…'
  try {
    byId('status').textContent = (await work()) || ''
  } catch (error) {
    byId('status').className = 'error'
    byId('status').textContent = error.message
  } finally {
    busy = false
    byId('editor').disabled = false
  }
}

function fields() {
  byId('currency-field').hidden = !byId('price').checked
  byId('wallet-field').hidden = !byId('history').checked
}

async function select(id) {
  current = devices.find(item => item.id === id)
  const settings = current?.settings
  byId('devices').value = current?.id || ''
  byId('name').value = settings?.name || ''
  byId('profile').value = settings?.profile || 'epaper_960x540'
  byId('refresh').value = settings?.refresh_seconds || 300
  byId('currency').value = settings?.currency || 'USD'
  byId('wallet').value = settings?.wallet_id || ''
  for (const check of checks) {
    check.checked = (settings?.screens || ['fun_satoshi_quotes']).includes(
      check.value
    )
  }
  fields()
  byId('remove').hidden = byId('pairing').hidden = !current
  document.querySelector('details').open = false
  byId('url').value = current?.url || ''
  await preview(0)
}

async function preview(index) {
  byId('image').hidden = true
  byId('image').removeAttribute('src')
  byId('placeholder').hidden = false
  byId('placeholder').textContent = current
    ? 'Loading saved screen…'
    : 'Save a display to preview its screens.'
  const count = current?.settings.screens.length || 0
  byId('pager').hidden = count < 2
  if (!current) return
  page = (index + count) % count
  byId('position').textContent = page + 1 + ' of ' + count
  try {
    const data = await api('/devices/' + current.id + '/preview/' + page)
    byId('image').src = 'data:image/png;base64,' + data.png
    byId('image').hidden = false
    byId('placeholder').hidden = true
  } catch (error) {
    byId('placeholder').textContent = error.message
  }
}

async function load(id) {
  const state = await api('/devices')
  devices = state.devices
  byId('devices').replaceChildren(
    new Option('New display', ''),
    ...devices.map(device => new Option(device.settings.name, device.id))
  )
  byId('wallet').replaceChildren(
    new Option('Choose a wallet', ''),
    ...state.wallets.map(wallet => new Option(wallet.name, wallet.id))
  )
  await select(id || devices[0]?.id)
}

async function save() {
  for (const id of ['name', 'refresh']) {
    if (!byId(id).reportValidity()) return
  }
  const settings = {
    name: byId('name').value.trim(),
    origin,
    profile: byId('profile').value,
    refresh_seconds: Number(byId('refresh').value),
    currency: byId('currency').value,
    screens: checks.filter(item => item.checked).map(item => item.value),
    wallet_id: byId('history').checked ? byId('wallet').value : null
  }
  if (!settings.screens.length) throw new Error('Choose at least one screen.')
  if (settings.wallet_id === '') throw new Error('Select a Lightning wallet.')
  const device = await api('/devices', 'POST', {id: current?.id, settings})
  const changed = current && current.url !== device.url
  await load(device.id)
  return changed
    ? 'Saved. Pair your device with the new URL.'
    : 'Display saved.'
}

function confirmAction(question, work) {
  if (busy) return
  const dialog = byId('confirm')
  byId('question').textContent = question
  byId('continue').onclick = () => {
    dialog.close()
    perform(work)
  }
  dialog.showModal()
}

byId('cancel').onclick = () => byId('confirm').close()
byId('new').onclick = () => perform(() => select(''))
byId('devices').onchange = event => perform(() => select(event.target.value))
byId('price').onchange = byId('history').onchange = fields
byId('save').onclick = () => perform(save)
byId('url').onclick = event => event.target.select()
byId('next').onclick = () => perform(() => preview(page + 1))
byId('previous').onclick = () => perform(() => preview(page - 1))
byId('rotate').onclick = () =>
  confirmAction(
    'Replace the saved display URL? The old link will stop working.',
    async () => {
      await api('/devices', 'POST', {
        id: current.id,
        settings: current.settings,
        rotate: true
      })
      await load(current.id)
      return 'URL replaced. Pair your device again.'
    }
  )
byId('remove').onclick = () =>
  confirmAction(
    'Delete this display and disconnect any devices using it?',
    async () => {
      await api('/devices/' + current.id, 'DELETE')
      await load()
      return 'Display deleted.'
    }
  )

port.start()
perform(async () => {
  await request(null, 'lnbits-extension:connected')
  await load()
})
