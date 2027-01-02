// WebView2 opens the window of chrome.windows.create but returns nothing. Extensions need its id,
// such as Bitwarden for passkeys. This is appended to the service worker of store extensions.
(w => {
  if (!w?.create) return
  const create = w.create.bind(w)
  w.create = (info, done) => {
    const made = (async () => {
      const url = new URL([info.url].flat()[0], chrome.runtime.getURL('')).href
      const old = new Set((await chrome.tabs.query({})).map(t => t.id))
      await create(info)
      for (let i = 0; i < 100; i++) {
        const tab = (await chrome.tabs.query({})).find(t => !old.has(t.id) && (t.pendingUrl || t.url) === url)
        if (tab) {
          const {width, height, left, top} = info
          await w.update(tab.windowId, JSON.parse(JSON.stringify({width, height, left, top}))).catch(() => {})
          return w.get(tab.windowId, {populate: true})
        }
        await new Promise(r => setTimeout(r, 50))
      }
    })()
    if (!done) return made
    made.then(done, () => done())
  }
})(globalThis.chrome?.windows)
