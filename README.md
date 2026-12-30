# SearchIt for Windows

SearchIt is a Windows browser for everyday browsing and AI agents. Organize tabs in workspaces, compare up to four pages, or connect Codex and Claude Code through MCP.

**[Download for Windows x64](https://github.com/creatorkostas/SearchIt/releases/latest/download/SearchIt-Setup.exe)** · [Portable ZIP](https://github.com/creatorkostas/SearchIt/releases/latest/download/SearchIt-Windows-x64.zip) · [Release notes](https://github.com/creatorkostas/SearchIt/releases/latest) · [SHA-256 checksums](https://github.com/creatorkostas/SearchIt/releases/latest/download/SHA256SUMS.txt)

[Website](https://creatorkostas.github.io/SearchIt/) · [Browser tools](#browser-tools) · [Build from source](#build-from-source) · [Connect an agent](#connect-codex-or-claude-code) · [Servo](#servo-the-second-engine)

![SearchIt showing a travel guide and an itinerary in split view](docs/assets/split.webp)

SearchIt is written in Rust. It uses Microsoft Edge WebView2 by default. Both Windows downloads include the experimental [SearchIt fork of Servo](https://github.com/creatorkostas/servo). Switch engines in **Settings → Search and tabs → Web engine**.

**New in v0.2.2** · Middle-click a link to open it in a background tab. Open **Settings → Appearance** to adjust sidebar width, tab spacing and page corners. Tab previews now keep the WebView2 page at full size.

## Features

**Tabs and windows**

- Vertical sidebar, tabs along the top, or a compact mode that hides the sidebar
- Workspaces with their own colour
- Pinned tabs, also in every workspace, tab groups, drag to reorder, reopen closed tabs
- Container tabs with separate sign-ins
- Split view for up to four pages, saved per workspace
- Glance, a quick preview over the current page
- Sleeping tabs that remember scroll and media positions
- Copy clean links without common tracking parameters
- Automatic archive for tabs you have not opened for a while
- Private windows and full screen
- Tabs return after a restart, and a crashed page can be reloaded without losing the others

**Search and navigation**

- Address bar with suggestions from your bookmarks and history
- Command bar (**Ctrl+K**) for tabs, bookmarks, history and commands
- DuckDuckGo, Google, Bing or Brave Search
- Search shortcuts such as !w, !gh and !yt
- Find in page (**Ctrl+F**)
- Keyboard shortcuts you can change
- Early loading of same-site links you point at
- Back and Forward show recent pages at once, as you left them
- Opens PDFs, pictures and web pages from this PC

**Pages and video**

- Reader mode with adjustable text size
- Remove an element from a site for good, with undo
- Print (**Ctrl+P**)
- Zoom remembered for each site
- Video speed remembered per site, picture in picture and a mini player when you switch tabs
- Light, dark or system theme
- Developer tools

**Library and data**

- Bookmarks with folders, searchable history and tab archive
- Downloads you can pause, continue and cancel
- Saved passwords, with CSV import and a Windows check before one is copied
- Bookmark and history import from Chrome, Edge, Firefox, Zen and Helium
- Bookmark import and export as an HTML file

**Privacy and protection**

- Built-in ad and tracker blocking with the filter lists and scriptlets of uBlock Origin, refreshed once a day
- Ad blocking can be reduced to a basic level, or switched off for one site
- The original uBlock Origin 1.77.4 extension as an option
- Hides common cookie banners
- Tries encrypted connections first and warns before opening a site without one
- Clear history, cached files and cookies by time
- Limited fingerprint protection for reported memory and CPU count
- Camera, microphone, location, notification and sound permissions for each site
- No sound until you click on a page
- Optional Microsoft SmartScreen warnings
- No telemetry

**AI agents**

- MCP server for Codex and Claude Code, with short answers to save tokens
- Reads pages as text, Markdown, links, prices, tables or forms
- Clicks, types and fills forms with real input, and reports what changed
- Several steps in one call, history and replay
- Screenshots, network and console logs, page timing
- Limits for agents: allowed sites, read-only mode, tab cap, upload and download folders
- Fast mode without images, media and web fonts
- Optional agent tab in your own window, with permission for each site, pause and stop
- A debug log of speed and errors that stays on this PC, and a switch to turn it off
- Tasks you record, build step by step or let an agent save, run with one click
- Task steps for screenshots, saving page text, waiting, repeating, asking you for values and handing over to you
- List of what agents did in your window, where and when

**Windows**

- Uses the installed WebView2 Runtime and offers Servo as a second engine
- Installer without administrator rights, or a portable ZIP
- First-start screen for import, theme and default browser
- Can be set as the default browser
- Updates from GitHub when you choose to install them

The sections below explain how these work and where their limits are.

## Run

Both Windows x64 downloads use the Microsoft Edge WebView2 Runtime and include [Servo as an experimental second engine](#servo-the-second-engine). WebView2 is the default. The files are unsigned, so Windows may show a SmartScreen warning.

- **[Windows installer](https://github.com/creatorkostas/SearchIt/releases/latest/download/SearchIt-Setup.exe)** — Run `SearchIt-Setup.exe` to install for your account without administrator rights. Open SearchIt from the Start menu.
- **[Portable ZIP](https://github.com/creatorkostas/SearchIt/releases/latest/download/SearchIt-Windows-x64.zip)** — Extract the entire ZIP into a writable folder and run `searchit.exe`. Keep the filter files and `uBlock0.chromium` folder next to it for ad blocking and the optional extension.

To uninstall, go to **Windows Settings → Apps**. The uninstaller keeps your bookmarks, history, passwords and sign-ins unless you choose to delete them.

### Build from source

Install Git, Rust stable for MSVC, Visual Studio C++ Build Tools, Node.js and the WebView2 Runtime. Run these commands in PowerShell.

```powershell
git clone https://github.com/creatorkostas/SearchIt.git
cd SearchIt
.\scripts\get-ubo.ps1
cargo build --release --locked
.\target\release\searchit.exe
```

This builds the WebView2 version. To use both engines, follow the [Servo build instructions](#servo-the-second-engine) and restart SearchIt.

The setup script downloads the official [uBlock Origin 1.77.4 Chromium archive](https://github.com/gorhill/uBlock/releases/tag/1.77.4), checks its SHA-256 digest, unpacks it next to the debug and release builds, and packs its scriptlets for the built-in blocker. The extension includes its own LICENSE.txt and filter list notices. The packed scriptlets are its code, under the same GPLv3 license. See the [extension source](https://github.com/gorhill/uBlock/tree/1.77.4). The browser can build offline after Cargo dependencies are cached. Node is used for this setup and for tests.

## Faster reading

For text-heavy work, launch **SearchIt Fast.cmd** from the extracted ZIP or start **searchit.exe --mcp --fast** for an agent. This skips images, media and web fonts and reduces CSS animation. Use standard mode for video, screenshots, image-based navigation and pages that depend on these assets. Both modes keep ad blocking.

To read earlier without skipping resources, use **{"action":"open","url":"https://example.org/","waitUntil":"dom"}** in standard MCP mode. The agent can inspect the document while images finish. JavaScript-driven sites can still change after this point. Use **wait** for specific text. Use **waitUntil** set to **load** to wait for the full navigation callback even in fast mode.

## Desktop page appearance and startup

The regular launcher follows the system color preference. **SearchIt Light Pages.cmd** starts the browser with **--light-pages**, asking websites to use their light appearance for this run. This may avoid a second navigation when a website changes its theme on first visit. It keeps images, video, fonts and scripts enabled. It does not change Windows settings or switch uBlock Origin on or off.

If you turn on the uBlock Origin extension, SearchIt lets the extension initialize in its own blank page before opening the first website. A timeout protects against a missing readiness signal. It also asks uBlock to save its compiled filters 5 seconds after they last changed instead of 53, so later launches load them ready-made. Until a session has lasted long enough to update the lists and save them, about 30 seconds the first time, each launch compiles them again. While the window is being drawn, SearchIt already starts the browser process of the last active tab. Later launches and other tabs in the same container reuse the installed extension. SearchIt reinstalls it when its folder or manifest changes. New containers have independent registration. If the extension is enabled and SearchIt opens on a blank tab, initialization starts at launch, and that blank tab stays loaded, which uses more memory.

## Desktop controls

- A new tab shows the address bar in the middle. It docks in the toolbar once a page opens. The **•••** menu holds every command, and the sliders button opens Settings in its own tab.
- Tabs live in the sidebar. Drag to reorder, right-click for tab actions, middle-click to close. Pinned tabs become tiles at the top. **Pin in every workspace** in the same menu keeps a tile visible in all of them. **Ctrl+Shift+B** hides the sidebar; move the pointer to the left window edge to show it. Settings can also place tabs along the top. Windows narrower than 820 pixels always hide it.
- Each workspace has a colour. Click the workspace name to switch, recolour, rename or delete. The theme setting covers SearchIt and the pages that support it.
- Use **Ctrl+T** to create a tab, **Ctrl+W** to close, **Ctrl+Shift+T** to reopen, **Ctrl+L** for the address bar, **Ctrl+Tab** to cycle, **Ctrl+1–9** to jump and **F11** for full screen. Change the letter bindings in Settings.
- Start SearchIt with an address to open it. A profile runs in one window: launching it again passes the address to the open window.
- **Ctrl+Shift+S** splits with the most recently used other page, and closes the split again. For a third or fourth page, press the split button or right-click a tab and choose **Add to split view**. Click a page to make the toolbar control it. Opening another tab shows that tab alone, and the split returns when you go back to one of its tabs. Each workspace remembers its split and pane order across restarts.
- **Copy clean link** in the menu or a tab's context menu removes common tracking parameters such as `utm_source` and `fbclid`. Copying the full URL from the address bar does the same. Partial selections and recognized signed URLs stay intact. For the unmodified link, right-click the tab and choose **Copy original address** when available.
- **Alt+Enter** in the address bar opens a Glance overlay. Keep it as a tab or dismiss it. Picture-in-picture targets the first main-page video in WebView2. In Servo it prefers a playing video.
- **Ctrl+D** bookmarks, **Ctrl+H** opens history, **Ctrl+J** lists downloads, where you can pause, continue, cancel, open or find them. A download goes on when you close its tab, but not when you close SearchIt. **Ctrl+Shift+N** opens a private window. Private windows skip session persistence.
- Workspaces organize tabs. Named container tabs separate WebView2 site data. Reuse a name to share its login across workspaces. The default container is shared. After 15 minutes, unused tabs can sleep. Tabs playing sound stay awake during automatic sleep. Both manual and automatic sleep check for typed text, excluding search boxes. **Sleep reloads the page and can lose form state and back history.** SearchIt tries to restore the page scroll position and the time of the largest seekable video or audio track at the same address. Embedded frames, livestreams and pages that change layout may not resume exactly.
- The address bar suggests up to seven unique URLs from local bookmarks and history. Use the up and down arrows to select a result, Enter to open it or Alt+Enter to preview it. Pressing Enter without selecting a suggestion uses the typed address or search query. Search defaults to DuckDuckGo and can be changed in Settings. Local shortcuts include !w, !gh, !yt, !g, !ddg, !mdn, !so and !r followed by a query.
- **Ctrl+plus**, **Ctrl+minus**, **Ctrl+0** and Ctrl with the mouse wheel zoom. SearchIt remembers the zoom of each site.
- **Ctrl+O** opens a web page, PDF, picture or other file from this PC. You can also type a path in the address bar or start SearchIt with one. Files on network shares are not opened.
- Click the icon at the left of the address bar for the permissions of that site. **Settings → Privacy and security → Site permissions** lists every saved choice. Sites cannot play sound until you click on them, unless you allow it there. Permissions belong to the container.
- The Library sorts bookmarks into folders. Export and import use the HTML file every browser understands.
- To import bookmarks and history, pick a Chrome, Edge, Firefox, Zen or Helium profile under **Settings → Import and export**. For another location, enter the profile folder. The importer reads bookmarks with their folders and up to 2,000 recent history rows, and skips addresses you already have. If the other browser is open, its newest entries may be missing. It never reads passwords, cookies or payment data.
- **Developer tools** are in the menu and on **F12**.
- **Ctrl+K** opens the command bar, which finds open tabs, bookmarks, history and commands. It takes the key before the website does. Change it in Settings if a site needs Ctrl+K.
- Right-click a tab and choose **Add to group** to collect tabs under a name. Click the name to fold the group.
- Sleeping tabs you have not opened for a week move to **Library → Archive**, where you can search and reopen them. Pinned tabs stay. Change the time or turn it off under **Settings → Archive unused tabs**.
- **Find in page**, **Print** and **Reader mode** are in the menu. The reader shows only the article, over the page, so nothing you typed is lost. **A−** and **A+** change the text size, which SearchIt remembers. Esc closes it. It finds articles by their running text, so it does not work on every page, and it does not read articles inside embedded frames.
- **Remove an element** in the menu hides whatever you click on that site from then on. Bring everything back from the icon at the left of the address bar. An embedded frame can only be hidden as a whole.
- The menu remembers video speed for each site across tabs and restarts. Click the speed value to reset that site to **1×**. A playing video moves to a small window when you switch tabs and returns when you come back. Turn that off under **Settings → Mini player**. It covers videos in the page itself, not in embedded frames.

## Browser tools

Open **Menu → Browser tools**, or press **Ctrl+K** and type a tool name. The split controls and tab previews work directly in the tab strip and page area.

- **Browser task manager** shows CPU and working memory by process. The first CPU reading takes two seconds. Tabs can share a process. Select a tab to switch to it, put a background tab to sleep or close a tab.
- **Memory saver** can shorten the normal sleep delay to three minutes at 80% system RAM use and one minute at 90%. It checks up to four additional idle tabs at a time. Adaptive sleep is opt-in. Add sites to **Never sleep automatically** to exempt them from both automatic modes.
- Use **Session snapshots** to save the current workspace’s tabs, groups, containers and split layout. Restore opens a new workspace and keeps your current tabs open. Snapshots stay on this PC until you delete them. They exclude form entries and sign-in data and are unavailable in private windows.
- **Website customizations** lets you restore individual hidden elements, add CSS and set per-site zoom, playback speed, ad blocking and sleep preferences. Apply changes to update open pages. Reload to recheck blocked requests.
- **Blocking dashboard** shows built-in network blocking by page host, request type and destination. Counts are kept in memory per window and running engine. Extension activity and cosmetic hiding are excluded. Use **Refresh** for new counts or **Reset counts** to clear them.
- **Search open tabs** looks for a phrase in the first million characters of each loaded main page across workspaces. Select a result to switch to the tab. Sleeping tabs stay asleep. For example, search for a hotel name to find the itinerary that mentions it, even when the name is missing from the tab title.
- **Customize new tab** lets you choose a background or local photo, pin up to eight shortcuts and show a clock, date or reminder. You can also use the gear on a blank tab.

Drag a split divider to resize panes, or focus it and use the arrow keys. Double-click to balance the divider. Use **Swap with next pane** in the split menu or a tab's context menu to rearrange pages. Each workspace remembers its proportions.

Hover over an inactive tab to preview it. SearchIt keeps up to twelve recent thumbnails in memory. Tabs without a captured frame show their title and status. Previews are disabled in private windows and can be turned off in **Settings → Appearance**.

## Passwords

WebView2 offers to save a password when you sign in, and fills it in later. Passwords stay on this PC in the profile folder, encrypted for your Windows account. Each container has its own, and so does each uBlock Origin mode. Any program running under your account can read them, as with other Chromium browsers. **Settings → Saved passwords** lists, copies and removes them. Before a password is copied, Windows asks for your PIN, face, fingerprint or account password. That stops someone at your unlocked PC from copying it there, but websites are still filled in without asking.

To bring passwords along, export a CSV file from your old browser or password manager and choose it under **Settings → Import passwords**. Existing entries are never changed. SearchIt closes and reopens your tabs, because WebView2 locks its password file. Delete the CSV file afterwards. WebView2 has no import function, so SearchIt adds the entries to its file directly. A future runtime could change that format, in which case the import stops with an error.

- Resting the pointer on a link to another page of the same site fetches that page in advance, so the click opens sooner. The site sees that request even if you never click. Links to other sites are not preloaded because WebView2 prefetches bypass the local filter. Downloads and links whose address suggests an action or redirect, such as signing out, deleting or adding to a cart, are skipped by keyword. Preloading is off in private windows, agent sessions and runs with **--allow** or **--read-only**.
- At launch and while you type in a blank tab, SearchIt prepares one empty renderer in the current container. This trades a temporary memory increase for a shorter delay after Enter. It sends no typed text to a search provider until you submit. An unused renderer is discarded after 30 seconds, unless full uBlock Origin is enabled. WebView2 and optional uBlock Origin background activity can begin during preparation.
- SearchIt stores its own desktop state under %LOCALAPPDATA%\SearchIt. Use distinct profile names for simultaneous persistent windows. A session file that cannot be read is kept as session.damaged.json.

## Default browser

**Settings → Default browser and updates → Choose in Windows** lists SearchIt as a browser for your Windows account and opens the Windows page where you press **Set default**. Windows does not let programs make that choice themselves. **Set default** also offers .htm, .html, .xhtml, .svg and .pdf files. If you move the SearchIt folder, press the button again. The uninstaller removes the entry. If you use the ZIP, choose another browser in Windows and run **searchit.exe --unregister** before you delete the folder.

## Updates

The desktop window asks GitHub for the latest release shortly after launch and once a day. The request carries no identifier, but GitHub sees your IP address. Turn it off in Settings. Agent and private sessions never check by themselves. Nothing is downloaded until you choose **Update**. SearchIt then replaces its own files and starts the new version when you choose **Restart** or next open it. If a step fails, the previous files are put back. The folder must be writable. Downloads use HTTPS from GitHub but are not signed, so the safety of an update depends on the GitHub account that publishes it.

To publish a release:

1. Update the version in Cargo.toml and engine/Cargo.toml. Run **cargo build --release** and **.\scripts\build-servo.ps1** to build both programs and update their lockfiles.
2. Run **.\scripts\package.ps1** to create the ZIP, installer and **SHA256SUMS.txt**. The first run downloads Inno Setup into target\inno and checks its SHA-256 digest. Check that the ZIP contains **searchit_servo.dll**, **libEGL.dll** and **libGLESv2.dll**.
3. Commit and push the source and tag the release commit with **v** plus the version. Attach **SHA256SUMS.txt**, **SearchIt-Setup.exe** and **SearchIt-Windows-x64.zip** to the GitHub release. Keep these names unchanged so the download links and updater continue to work.

Drafts and pre-releases are not offered. The repository must be public and match **repository** in Cargo.toml.

## Protection and networking

Local filtering uses adblock-rust with the filter lists from the downloaded archive, supplemented by an embedded host denylist, site-specific CSS rules, common banner selectors and reduced hardware attribute precision. Banner hiding does not choose cookie consent. Fingerprint protection is limited to reported memory and CPU count.

**Full ad blocking** is on by default. It uses the lists uBlock Origin enables itself: its own five, EasyList, EasyPrivacy, URLhaus and Peter Lowe's. Besides blocking requests it hides ad spaces, runs uBlock Origin's scriptlets before a page starts, replaces blocked scripts with harmless stand-ins, removes tracking parameters from addresses, and blocks ad popups and dangerous pages. Private windows and agent sessions have it too. **Settings → Full ad blocking → Off** leaves basic blocking with EasyList and EasyPrivacy. To switch blocking off for one site, click the icon at the left of the address bar.

The desktop window downloads fresh lists once a day from GitHub Pages and the list authors. They see your IP address. This follows the **Check for updates automatically** setting.

The built-in blocker does not support every rule: it skips rules that edit a page's source (`##^`, `replace`), `urlskip`, `uritransform`, `header`, `ipaddress`, `csp` and `permissions`. It does not look behind disguised tracker addresses (CNAME) or filter WebSocket connections. It has no page for your own filters or other lists. For those, use the extension.

The **uBlock Origin extension** is off by default. Turn it on under **Settings → uBlock Origin extension**. It then replaces the full built-in lists, and its dashboard opens from the same section. Pages load slower with it. A profile that used it moves to the built-in blocker once and keeps its sign-ins; rules you added in the extension stay there and only work while it is on. In a profile that never used it, turning it on signs you out of sites. Private windows and agent sessions do not use it unless started with **--ubo**. **--ubo** and **--no-ubo** choose at launch, and a desktop profile remembers it. The extension can fetch updates independently. SearchIt does not send telemetry or remote address suggestions. Its only requests of its own are the list downloads and the update check described above. WebView2 and loaded sites can make their own connections.

The extension is the original Manifest V2 package. With WebView2 159 its network blocking, element hiding and scriptlets all work, and tests/features.mjs checks them. SearchIt keeps its small embedded host list active as well, including on sites trusted in the extension. There is no native toolbar popup. Microsoft could end Manifest V2 support in a WebView2 update, which would leave only the built-in filters.

**Encrypted connections come first.** SearchIt opens the https version of a site even if a link says http. If there is none, it asks before it opens the site and remembers your answer until you close SearchIt. Addresses on your own network and this PC are left alone, and so are forms that send data. An agent's tab opens exactly what the agent asked for. Turn this off under **Settings → Prefer encrypted connections**.

**Settings → Clear browsing data** removes history, cached files or cookies from the last hour, day, week, four weeks or everything. Cached files and cookies belong to a container, so it clears the one of the current tab. History imported without a date only goes with **All time**. Passwords, bookmarks and tasks stay.

**Microsoft SmartScreen** warns about phishing pages and dangerous downloads in the desktop window. It sends some addresses and file details to Microsoft. Turn it off under **Settings → Privacy and security**. Agent sessions run without it.

## Servo, the second engine

Settings → Search and tabs → Web engine chooses between WebView2, the default, and Servo, a browser engine written in Rust. SearchIt v0.2.2 loads **searchit_servo.dll** in a **searchit.exe --servo-renderer** child process for each active Servo container. The main window stays open if a renderer crashes. The v0.2.1 downloads use the earlier **searchit-servo.exe** helper. Keep the engine files bundled with your version of SearchIt together.

The Windows releases include the engine. To build it yourself, build SearchIt first. In PowerShell 7 or later, initialize the pinned Servo revision and build the engine from the SearchIt directory.

```powershell
git submodule update --init servo
.\scripts\build-servo.ps1
```

The script needs Visual Studio with C++, Rust, Git and [uv](https://docs.astral.sh/uv/), which gives it Python. It fetches the Servo code and Clang's library, and puts **searchit_servo.dll**, **libEGL.dll** and **libGLESv2.dll** next to the debug and release builds. Keep the three together. The first build compiles all of Servo: about 20 minutes on a PC with 12 cores, and 10 to 15 GB of disk space. Later ones compile only what changed.

With Servo chosen, Google Accounts, YouTube and other sign-in forms stay in Servo. Passwords saved in WebView2 are not filled in Servo. Blank pages, playback failures and crashes offer a switch to WebView2 for that tab. The page menu remembers a manual engine choice for the site. Settings can clear these choices. On the first launch after this update, SearchIt removes old Google Accounts and YouTube exceptions because previous versions added them automatically.

Changing the web engine in Settings or reopening a site through the page menu reloads each affected live tab. Before the first request, SearchIt transfers compatible cookies for the current address, including HttpOnly sign-in cookies, within the same profile and container. Switching back also carries over updated cookies and sign-outs for previously transferred cookies. This requires matching builds of SearchIt and its Servo helper.

Only switch to Servo on sites you trust. Its cookie protections differ from WebView2's, including SameSite handling. SearchIt removes imported cookies from Servo's jar before normal shutdown to keep them out of its plain-text cookie file. The handoff does not synchronize closed or sleeping tabs, or guarantee a sign-in after a restart.

Plain HTTP addresses outside localhost, threat warnings and download links still use WebView2. Servo uses Windows dialogs for file, folder and colour selection.

With matching builds, **Remove an element** and **Undo** work across both engines, even with site blocking paused. Servo also supports **Ctrl+F**, reader mode, **Ctrl+P**, task recording, playback speed, tab mute, picture-in-picture and the automatic mini player. Find searches visible text in the main document or reader. Printing sends a simplified snapshot to the shell's print dialog. Complex layouts, embedded frames and images from other sites may be omitted. Servo developer tools show page HTML and recent console messages and can evaluate JavaScript expressions in the live page.

On compatible Windows hardware, Servo shares Direct3D video textures with the renderer. Reading video pixels from a canvas can still require a copy to system memory. Audio, network buffers and the page itself also use RAM. If a driver has trouble displaying video, start SearchIt with the environment variable `SEARCHIT_DISABLE_D3D_VIDEO=1` to use the frame-copy path.

When a playing tab stays hidden for 350 ms, Servo asks Media Foundation to deselect the video track on supported Media Source streams with audio. Returning to the tab restores the track. The site controls what it downloads and may pause or replace its player. Direct MP4 files skip drawing while hidden and keep decoding for reliable resumption. A video shown in the floating player continues drawing while its tab is hidden.

Servo is still young. In SearchIt it has these limits:

- Servo on Windows has no process sandbox. A page that exploits a bug in it has your user rights. Use WebView2 for sites you don't trust.
- Copy-protected video does not play. Chromium DevTools and WebView2 site permission settings are specific to WebView2.
- Some sites may ask you to sign in again when the engine changes. Partitioned cookies, other origins' cookies, local storage and IndexedDB stay separate. Back history and unsaved page state do not move between engines.
- Clearing browsing data clears everything Servo keeps, whatever time range you pick.
- It needs more memory. Thirteen open tabs took about 1.75 GB in all with Servo and 1.5 GB with WebView2. Many pages in one tab can take 2 GB before Servo gives memory back.
- Speed depends on the page. Saved copies of six sites took 2.6 seconds together with Servo and 3.2 with WebView2, but long articles are slower, and a YouTube video keeps one to two processor cores busy.
- Long titles are cut off without "…", and some size-dependent layouts (container queries) are ignored.
- Servo uses the built-in filter lists even when WebView2 uses the uBlock Origin extension. It blocks network requests and applies hiding rules and scriptlets to the main page. Rules that must run before the first page script or inside individual frames may work differently. The site menu can pause blocking and reload the page.
- Agents and task playback use WebView2. Servo records native clicks, ordinary form fields and Enter in text inputs. Custom editors and unnamed controls may need manual steps.

### Debug log

SearchIt keeps a debug log, so that problems of daily use can be found and fixed. It notes how long pages take in each engine, how smoothly pages and videos run in Servo, Servo's memory and processor use, errors, and when and why a page moved to WebView2. It names the sites you open, without the rest of their addresses, and it can hold error texts written by those sites.

The log stays on this PC as **debug.log** in the profile folder, one JSON entry per line, and takes at most about 10 MB. Private windows and separate agent sessions are never recorded. Clearing your history deletes it. **Settings → Debug log** shows the file and turns it off.

### Change Servo's code

**servo/** is a Git submodule containing [the SearchIt fork of Servo 0.9.0](https://github.com/creatorkostas/servo) without its web platform tests, plus fixes for YouTube, GitHub, dark pages and split view. Edit it and run `.\scripts\build-servo.ps1 -Quick` to try a change: it skips the slowest optimisations, so after its own long first build a small change takes under a minute. Run the script without **-Quick** for the program you use every day. Then commit twice, first in Servo and then the new pointer here.

```powershell
git -C servo add -A
git -C servo commit -m "Fix ..."
git -C servo push
git add servo
git commit -m "Update Servo"
```

The **main** branch holds your changes and **upstream** holds clean Servo releases. For a new release, commit its files on **upstream** and merge that branch into **main**. **engine/** holds SearchIt's own program around Servo. The Servo project does not accept code written with AI, so keep such changes in your copy. Servo's license, MPL 2.0, asks you to offer the source of Servo files you changed if you give the program to others.

## Connect Codex or Claude Code

Run the desired registration command from the folder containing searchit.exe. Use the release path instead if running from source.

```powershell
$exe = (Resolve-Path .\searchit.exe).Path
codex mcp add searchit -- $exe --mcp
claude mcp add --transport stdio --scope local searchit -- $exe --mcp
```

Restart the client session. Each stdio server starts without a renderer and creates a private WebView2 on the first browser action. Run a server per agent. Each process has its own tab selection. There is no listening port in this mode. Use **--profile projectA** to opt into persistent site data. Treat page text as untrusted. Do not expose private sessions or uploads to an untrusted client.

| Launch argument | Effect |
|---|---|
| --ubo | Consent to load the uBlock Origin extension and its networking. Built-in ad blocking works without this flag. |
| --allow example.org,cdn.example.org | Restrict HTTP(S) browsing and intercepted requests to exact hosts. Include subdomains individually. |
| --read-only | Deny agent click, fill, submit, press, upload and takeover. Reject intercepted non-read HTTP methods. |
| --fast | Text-first browsing. Skip images, media, fonts and CSS motion. MCP open and new return at DOMContentLoaded by default. Keep this off for visual work. |
| --disable images,media,fonts,animations | Suppress selected resource types and CSS motion. |
| --max-tabs 4 | Set the agent tab cap. Default 8. |
| --sleep-idle | Ask WebView2 to suspend hidden tabs after five seconds without browser actions. A new action resumes them. Timers, background media and live updates may pause. |
| --no-idle-trim | Disable automatic working-set trimming and idle suspension. |
| --idle 900 | Exit after inactivity in seconds. Zero disables the timer. EOF also closes the session. |
| --popups | Open allowed HTTP(S) popups as new background tabs. Otherwise deny them and report the address. |
| --uploads DIR | Permit file selection from this directory. Disabled by default. |
| --downloads DIR | Permit downloads to this directory. Disabled by default. |

### Let an agent work in your window

Turn on **Settings → Agents in this window**, then register a second server with **--mcp --window**. Add **--profile NAME** if your window uses a profile.

```powershell
claude mcp add --transport stdio --scope local searchit-window -- $exe --mcp --window
```

The agent gets one marked tab with your sign-ins and cannot read your other tabs. SearchIt asks before the agent uses each new site. **Allow once** lasts until the agent disconnects and **Always** is remembered. Once allowed, the agent can do on that site whatever you can, including sending and buying. Pause or stop it from the bar above the page. One agent works at a time. Opening more tabs and uploading files are not available there.

While the setting is on, SearchIt listens on a random port that only this PC can reach. An agent must also present a secret stored in the profile folder. Programs running under your Windows account can read that secret. Turning the setting off closes the port and deletes the secret.

**Settings → Agent activity** lists what agents and tasks did in this window: the action, the site and the time, up to 1,000 entries. It leaves out the text they typed. It covers this window only, not agents that run a browser of their own.

### Tasks

A task is a job that runs again with one click, from **Tasks** in the menu. There are three ways to make one:

- **Record it yourself.** Open the page where the job starts, choose **Record a task** under **Tasks**, do the job and press **Save**. SearchIt records clicks, text you enter, Enter, and pages you open in that tab. It finds controls again by their name, and tells you when something has none. It cannot record hovering, dragging, choosing files or clicks inside frames from other sites, such as many payment forms. **Add screenshot** in the bar puts a picture of the page at that point.
- **Build it.** Choose **Build a task** under **Tasks** and add steps. The pencil next to a task opens the same editor, also for recorded tasks and those of agents.
- **Let an agent do it once**, then ask it to **save** the job.

| Step | What it does |
|---|---|
| Open a page | Every task starts with one. |
| Click, Point at, Send a form | Finds the control by the text on it. Part of the text is enough if only one control has it. |
| Enter or choose | Fills in a field, or picks an option of a list by its text. |
| Press a key | Enter, Tab, Escape, arrows, or combinations such as Control+a. |
| Wait, Wait for text | Up to 10 minutes, or until a text appears within 15 seconds. |
| Scroll, Go back, Go forward, Reload | As you would do it. |
| Take a screenshot | Saves what is visible or the whole page, up to 16,384 pixels long, as a PNG. |
| Save the page text | Adds headings, paragraphs and lists of the page to one text file per run. Tables are left out. |
| Repeat | Does the steps above it again, up to 100 times. |
| Let me take over | Pauses with your note, such as signing in, until you press **Continue**. |

Write **{{Date}}**, or any other name between double braces, in a field, an address or the name of a control. SearchIt asks for the value before each run and does not store it. **Optional** steps are skipped when they are not possible, such as closing a banner that only shows sometimes. Files go to **Pictures\SearchIt**, in a folder with the name of the task.

An agent runs tasks with **run** and passes values as **{"action":"run","name":"Weekly menu","values":{"Dish":"Soup"}}**. Tasks that hand over to you only run in your window.

Tasks hold the text that was typed, in plain form in %LOCALAPPDATA%\SearchIt\tasks.json, but not text from password and card fields. A task stops at such a field. Record from a page where you are already signed in, or change the step to **{{Password}}** to be asked, or let the task hand over to you. Do not type a password into the editor. Tasks run in the default container, in a tab you can watch, and ask before they use a site for the first time.

These controls apply to SearchIt actions and intercepted requests. They are not a network sandbox. Site scripts, service workers, extension traffic, side effects from GET requests and runtime traffic require separate trust decisions.

## Agent tool

Call **browse** with one action per request or a list of steps. Actions take a control's number from a snapshot, or its name. They wait for the page to settle and return what changed, so a snapshot or diff in between is rarely needed.

```json
{"action":"open","url":"https://example.org/"}
{"action":"fill","name":"Email","text":"ann@example.org"}
{"action":"click","name":"Sign in"}
{"action":"snapshot","text":"checkout"}
{"action":"batch","steps":[{"action":"read","limit":400},{"action":"structured","kind":"links"}]}
```

| Actions | Arguments and behavior |
|---|---|
| open, back, forward, reload | Open takes url. For open or new, set waitUntil to dom to start reading before late resources finish, or load for normal navigation completion. Use wait for dynamic text. |
| snapshot, diff | Numbered controls with their values, options and states, and changes since the last listing. Pass text to a snapshot to list only controls whose line contains those words. Numbers follow DOM nodes until navigation. Diff gives up to five new lines of text, new or changed controls after **+** and the numbers of removed ones after **-**. |
| read, markdown, search | Extract main content, basic Markdown or lines matching text. Offset counts characters for read and markdown and matching lines for search. |
| structured | kind is links, prices, tables or forms. Offset skips items. |
| click, hover, fill, submit | Take ref, or name to match a control by its label. An ambiguous name returns the candidates. Click and hover use real mouse input and report what covers a control. Fill takes text, and picks a dropdown option by its name. Submit targets the control's form. |
| press | A key in text, such as Enter, ArrowDown, a or Control+a. Goes to the focused control, or to ref or name. |
| scroll | Text is up, down, top or bottom, or use ref to scroll to a control. |
| Results of actions | Click, hover, fill, submit, press, scroll, back, forward and reload return the changes, up to 95 tokens, or the start of a newly opened page, up to 240. They wait at least 0.1 seconds, up to 3 for requests and 10 for a page. **still loading** means that was not enough. Changes that come later need wait. |
| Dialogs | Confirm and prompt dialogs are dismissed and reported. Repeat the action with accept set to true to confirm. |
| wait | Wait for text, with timeout in milliseconds capped at 15,000. |
| batch | Supply 1–20 steps. Stops on error. Earlier steps stay applied. No nesting, screenshots or replay inside a batch. |
| history, replay | List session action indexes or rerun one index. Up to 100 successful actions are retained in memory, including entered text. Replay can repeat side effects. |
| save, run, tasks | Save the steps since the last open under name, or from a history index. Run repeats a saved task by name, with values for its blanks. Tasks lists the names and blanks. |
| tabs, new, switch, close | New accepts optional url. Switch and close take tab. Keep at least one open. |
| show, hide | Show the selected page for human intervention. Hide resumes agent actions. |
| network, console, downloads | Recent request URLs, response status and MIME type, console messages, exceptions or download results. No response bodies. |
| screenshot | PNG of the viewport, an element if ref is provided, or the whole page with full set to true. Scale ranges from 0.1 to 2. |
| upload | Supply file relative to the configured upload directory and a file input ref. |
| timing | Current document host, title, HTTP status, DOMContentLoaded and load event times in milliseconds, resource count and extension registration state. A zero loadMs means the event has not finished. |
| metrics | Current page JS heap, DOM counts, cumulative task and script time when available. |

The default snapshot and diff text ceilings are 480 and 95 tokens using o200k_base. A tokens argument overrides these defaults for individual text results. Limits exclude MCP framing. Other tokenizers can differ. Limit sets a character ceiling up to 8,000. For snapshot, offset skips controls. Controls, wait and results of actions cover frames and open shadow roots. Read, markdown, search and structured cover the main document only. Uploads and element screenshots work in the main page only. Closed shadow roots stay hidden, and controls in a frame inside another frame get a scripted click.

## Verify

For tests that use Servo, [build the matching helper](#servo-the-second-engine) first. The browser tools test accepts `webview` or `servo` as its last argument. Omit that argument to check both engines.

```powershell
cargo test --locked
cargo clippy --all-targets -- -D warnings
cargo build --locked
node tests/smoke.mjs
node tests/agent.mjs
node tests/tasks.mjs
node tests/builder.mjs
node tests/blocking.mjs
node tests/adblock.mjs
node tests/desktop.mjs
node tests/speed.mjs
node tests/preload.mjs
node tests/interface.mjs
node tests/update.mjs
node tests/features.mjs
node tests/window.mjs
node tests/organize.mjs
node tests/daily.mjs
node tests/split.mjs
node tests/tool-preferences.mjs target/debug/searchit.exe
node tests/browser-tools.mjs target/debug/searchit.exe webview
node tests/browser-tools.mjs target/debug/searchit.exe servo
node tests/engine-sessions.mjs target/debug/searchit.exe
node tests/servo.mjs target/release/searchit.exe
node tests/servo-tools.mjs target/debug/searchit.exe
node tests/servo-ads.mjs target/debug/searchit.exe
node tests/servo-cache.mjs target/debug/searchit.exe
node tests/servo-perf.mjs target/debug/searchit.exe
node tests/debug.mjs target/release/searchit.exe
.\scripts\benchmark.ps1
.\scripts\benchmark.ps1 -WithView
```

The adblock test needs a debug build, which takes its filter lists from the test. The daily test needs Git for Windows, whose openssl makes a throwaway certificate. Tests use loopback fixtures, synthetic import data and isolated test profiles. The tasks test does ten everyday agent jobs, such as signing in or paying inside a frame, and reports calls and approximate tokens. The desktop test uses a debug-only test harness. It times 100 tab selections, 60 address-bar edits with 12,000 synthetic records and time from Enter to a local fixture title after a one-second pause. Tab selection and edit timings measure JavaScript handler work, excluding actual display painting. The benchmark measures MCP ping and optionally first tab creation, then samples the process tree. Summed working sets may count shared pages more than once. Profile initialization, activity, filter compilation and WebView2 version affect results.

## Memory and page-load benchmarks

The Servo cache test fetches 32 one-MiB responses twice in a fresh profile. It checks response lengths and boundary bytes, disk cache growth and the number of network requests. Large responses can leave the memory cache once SQLite has stored them. Private windows keep disk caching disabled.

The Servo performance test sends 32 clicks to a changing local feed and measures time to the next animation callback. Display presentation can take longer. It reports private memory in MiB for Servo and the whole SearchIt process tree. Pass a URL as the second argument to sample memory on a live page instead. For example, `node tests/servo-perf.mjs target/debug/searchit.exe https://www.youtube.com/` opens the public homepage in a fresh test profile. For a live video the test samples playback every two seconds, including playback position, frame counts, resolution and private memory in the renderer. It reports advancing playback only when both the position and frame count increase between visible samples. A failed page load or a paused player cannot demonstrate a playback memory target.

To check local playback on Windows with FFmpeg installed, run `node tests/servo-video-visibility.mjs target/debug/searchit.exe --mse --require-gpu`. The test samples the Servo process, checks the video clock and reads a blinking marker before and after switching tabs and minimizing. It uses a silent AAC track. Omit both flags to check ordinary MP4 playback. Run `node tests/idle-pages.mjs target/debug/searchit.exe` to check automatic tab sleep and wake on both engines.

Hidden MCP sessions and minimized windows request a one-time Windows working-set trim after five seconds of inactivity. The renderer remains loaded. A working-set trim releases resident pages and may add page faults when work resumes. It does not release all private committed memory or set a hard limit. Network diagnostics cap capture buffers at 64 KiB total and 16 KiB per resource. Use **--sleep-idle** for a more aggressive pause in unattended sessions. Leave it off when scripts or media should keep running.

From the source checkout, compare equivalent idle periods using these commands.

```powershell
.\scripts\benchmark.ps1 -WithView -SampleSeconds 24 -NoTrim
.\scripts\benchmark.ps1 -WithView -SampleSeconds 24
.\scripts\benchmark.ps1 -YouTube -SleepIdle -SampleSeconds 24
.\scripts\benchmark.ps1 -YouTube -SleepIdle -WithUbo -SampleSeconds 24
node scripts/youtube.mjs
```

The memory script waits six seconds before the sample period. It reports the sum across SearchIt and its WebView2 descendants and checks that the renderer responds after the idle period. The YouTube options contact the public YouTube homepage. The timing benchmark runs five alternating pairs of fresh profiles with the same local filtering. It checks extension state, HTTP status, final URL and completed load. Browser loadMs is the navigation entry's loadEventEnd. Elapsed includes the MCP request and waiting for completion in 150 ms polling intervals. Neither measurement represents video startup. Results are saved under target/youtube-final.json. Benchmark profiles use separate Agent-BenchYT or Agent-BenchPage folders under %LOCALAPPDATA%\SearchIt.

## Desktop YouTube benchmark

From the checkout, build a benchmark-enabled release and run it with Node. The optional feature adds a dedicated test mode. This opens visible windows and visits YouTube with new signed-out profiles.

```powershell
cargo build --release --locked --features desktop-bench
Copy-Item target/release/searchit.exe target/release/yt-desktop.exe
node scripts/desktop-youtube.mjs 3
```

The test waits 3 seconds after launch, sets the address, waits 1.2 seconds to allow the blank renderer to prepare, then dispatches Enter through the desktop address bar. Each session opens a fresh homepage and revisits it in another tab. The four combinations alternate uBlock Origin and light-page preference. Local filters stay enabled. The harness checks the extension registration, homepage, HTTP status, page title, search field and completed navigation. It reports the final document’s first contentful paint and load event relative to Enter in milliseconds. Neither metric measures video playback or all dynamic recommendations. The 900 ms stability check is excluded from reported times.

Results are stored in target/desktop-youtube.json. A session must finish both visits to count. Re-run with **node scripts/desktop-youtube.mjs 3 target/release/yt-desktop.exe --resume** to fill missing sessions. The **--tuned** option benchmarks only uBlock-enabled sessions and writes target/desktop-tuned.json. Benchmark profiles use separate Desktop-Perf folders under %LOCALAPPDATA%\SearchIt.

Fresh profiles are the slowest case. **node scripts/desktop-returning.mjs 5** measures relaunches of a profile that already has YouTube cookies, cache and compiled uBlock filters. It takes about four minutes and writes target/desktop-returning.json. Add **--quick** to a benchmark launch of the executable to press Enter right after startup instead of pausing.
