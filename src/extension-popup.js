// WebView2 gives every page its own window, so a popup asking for the current tab finds itself.
// Answer with the page behind it, as Edge does.
(behind => {
  if (location.protocol !== 'chrome-extension:') return
  for (const api of new Set([globalThis.chrome?.tabs, globalThis.browser?.tabs])) {
    if (!api?.query) continue
    const query = api.query.bind(api)
    const page = async ({currentWindow, lastFocusedWindow, windowId, ...rest}) => {
      const tabs = (await query(rest)).filter(t => !t.url?.startsWith(location.origin + '/'))
      const near = t => [t.url === behind, t.lastAccessed || 0]
      return tabs.sort((a, b) => near(b)[0] - near(a)[0] || near(b)[1] - near(a)[1]).slice(0, 1)
    }
    api.query = (info, done) => {
      const current = info?.active && (info.currentWindow || info.lastFocusedWindow || info.windowId === -2)
      if (!current) return done ? query(info, done) : query(info)
      const found = page(info)
      if (!done) return found
      found.then(done, () => done([]))
    }
  }
})
