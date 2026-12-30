// Native SearchIt screenshots show local sample pages in a dedicated travel workspace.
const paths = {
  down: 'M12 4v16m-7-7 7 7 7-7', up: 'M12 20V4m-7 7 7-7 7 7',
  downRight: 'M5 5l14 14m-12 0h12V7', right: 'M4 12h16m-7-7 7 7-7 7',
  left: 'M20 12H4m7-7-7 7 7 7', menu: 'M4 7h16M4 17h16',
  terminal: 'm4 5 7 7-7 7m9 0h7', plus: 'M12 5v14M5 12h14',
  windows: 'M2 2h9v9H2zm11 0h9v9h-9zM2 13h9v9H2zm11 0h9v9h-9z',
  expand: 'M4 10V4h6m4 0h6v6M4 14v6h6m4 0h6v-6',
  close: 'M5 5l14 14M5 19 19 5',
  check: 'm4 12 5 5L20 6', copy: 'M9 9h12v12H9zM5 15H3V3h12v2',
};
function icon(name) {
  return '<svg class="icon ' + name + '" aria-hidden="true" viewBox="0 0 24 24"><path d="' + paths[name] + '"/></svg>';
}
const find = (selector) => document.querySelector(selector);
const menu = find('.menu');
function setMenu(open) {
  menu.setAttribute('aria-expanded', open);
  menu.innerHTML = icon(open ? 'close' : 'menu');
  find('#links').classList.toggle('open', open);
}
menu.addEventListener('click', () => setMenu(menu.getAttribute('aria-expanded') !== 'true'));
document.addEventListener('click', event => {
  if (!event.composedPath().includes(menu) && find('#links.open')) setMenu(false);
});
document.addEventListener('keydown', event => {
  if (event.key === 'Escape' && find('#links.open')) {
    setMenu(false);
    menu.focus();
  }
});
document.querySelector('.mast').addEventListener('focusout', event => {
  if (!event.currentTarget.contains(event.relatedTarget) && find('#links.open')) setMenu(false);
});

const images = [...document.querySelectorAll('.screenshot img')];
const views = [...document.querySelectorAll('[data-view-index]')];
const viewer = find('#viewer');
let current = 0;
function selectView(index) {
  current = (index + images.length) % images.length;
  views.forEach((button, i) => {
    button.setAttribute('aria-pressed', i === current);
    images[i].hidden = i !== current;
  });
  const title = views[current].textContent;
  find('.screenshot').setAttribute('aria-label', 'Enlarge screenshot: ' + title);
  if (viewer.open) {
    find('#viewer-label').textContent = title;
    const pane = find('.enlarged');
    pane.replaceChildren(images[current].cloneNode());
    // On narrow screens, start on the sidebar, the split, or the agent controls.
    const focalPoint = [0, 0.5, 0.59][current];
    pane.scrollLeft = pane.scrollWidth * focalPoint - pane.clientWidth / 2;
  }
}
selectView(0);
views.forEach((button, i) => button.addEventListener('click', () => selectView(i)));
find('.screenshot').addEventListener('click', () => {
  viewer.showModal();
  selectView(current);
});
find('#dismiss').addEventListener('click', () => viewer.close());
viewer.addEventListener('click', event => {
  const button = event.target.closest('[data-step]');
  if (button) selectView(current + Number(button.dataset.step));
  if (event.target === viewer) viewer.close();
});
viewer.addEventListener('keydown', event => {
  if (event.key === 'ArrowLeft') selectView(current - 1);
  if (event.key === 'ArrowRight') selectView(current + 1);
});

const commands = {
  Codex: 'codex mcp add searchit -- $exe --mcp',
  'Claude Code': 'claude mcp add --transport stdio --scope local searchit -- $exe --mcp',
};
function codePanel(id, name) {
  return `<div class="snippet">
    <div><span>PowerShell</span><button aria-label="Copy ${name} commands" data-copy="${id}">${icon('copy')} Copy</button></div>
    <pre><code id="${id}"></code></pre>
    <span class="sr" role="status"></span>
  </div>`;
}
const features = [
  ['Switch tabs from the keyboard', 'Press Ctrl + K to jump to a tab by name. In one local Windows test, SearchIt handled 100 tab selections in 11 ms of JavaScript time. That measures the selection logic alone, excluding screen drawing and page loads.'],
  ['Keep projects separate', 'Give each workspace a color and its own tabs. Pin the pages you need everywhere, or open a container tab to sign into another account.'],
  ['Compare pages side by side', 'Open up to four pages in split view. For a quick look at one link, use Glance to preview it over the page you’re reading.'],
  ['Get back to a page faster', 'SearchIt keeps recently visited pages ready for Back and Forward. It can also start loading a same-site link when you hover over it.'],
  ['Block ads and trackers', 'SearchIt uses uBlock Origin filter lists and scriptlets. Adjust protection per site if a page needs an exception.'],
];
const browserTools = [
  ['Find a detail across open tabs', 'Remember a hotel name but forgot which itinerary mentioned it? Search open tabs looks inside loaded pages across workspaces. Choose a match to switch tabs. Sleeping tabs stay asleep.'],
  ['Preview tabs and resize split views', 'Hover over a tab to see a recent thumbnail when available. Drag a divider to give a map more room, or swap two panes. SearchIt remembers the layout for each workspace.'],
  ['Save a workspace for later', 'Take a session snapshot before starting another project. Restore it in a new workspace with the same tabs, groups, containers and split layout. Your current tabs stay open.'],
  ['See what’s using memory', 'The browser task manager shows CPU and memory use by process. Turn on adaptive sleep in Memory saver to put idle tabs to sleep sooner when RAM runs low. Add exceptions for sites you need to keep awake.'],
  ['Adjust a site and check what’s blocked', 'Restore a single hidden element, apply your own CSS or change zoom and playback speed for a site. The blocking dashboard groups requests stopped by the built-in filters by site, type and destination.'],
  ['Make a new tab your own', 'Choose a background or a photo from your PC, add up to eight shortcuts and show a clock, date or reminder. Use the gear on a new tab to change the layout.'],
];
const faq = [
  ['How efficient is SearchIt for AI agents?', 'An agent can batch up to 20 steps in one MCP call. After a click or edit, SearchIt reports what changed, with a default limit of 95 tokens for the change summary. In our local test, SearchIt completed all 10 sample tasks in 31 calls, including opening each page.'],
  ['What do I need to run SearchIt?', 'The Windows x64 downloads require the Microsoft Edge WebView2 Runtime. WebView2 is the default browser engine.'],
  ['How do I try Servo?', 'Both downloads include Servo. Choose Settings → Web engine to switch. Servo is experimental and has no process sandbox on Windows. Use it only with sites you trust. <a href="https://github.com/creatorkostas/SearchIt#servo-the-second-engine">Read the engine notes</a>.'],
  ['Can I bring my bookmarks with me?', 'Yes. Import bookmarks and history from Chrome, Edge, Firefox, Zen or Helium. You can also import or export bookmarks as an HTML file.'],
  ['Can agents access my signed-in tabs?', 'The standard MCP connection starts in a separate private session. If you enable an agent in your own window, it gets one marked tab with your sign-ins. SearchIt asks before it visits each new site. You can pause or stop it.'],
  ['Does SearchIt collect telemetry?', 'No. The optional debug log stays on your PC. You can switch it off in settings.'],
  ['How do I install SearchIt?', 'Run SearchIt-Setup.exe to install for your Windows account without administrator rights. For a portable copy, extract the entire ZIP into a writable folder and run searchit.exe. Keep the extracted files together so Servo and ad blocking work.'],
];
function questions(rows, expand = false) {
  return rows.map(([title, answer], i) => `<details ${expand && i === 0 ? 'open' : ''}>
    <summary>${title}${icon('plus')}</summary><p>${answer}</p></details>`).join('');
}
find('#guide').innerHTML = `
  <section class="section wrap" id="browser">
    <div><h2>Make room for <em>your tabs.</em></h2>
      <p>Plan a trip in one workspace and keep work in another. SearchIt remembers both when you restart.</p>
      <a class="text-link" href="#preview" id="showSplit">See split view ${icon('up')}</a>
      <a class="text-link" href="#tools">Explore upcoming tools ${icon('down')}</a>
    </div>
    <div>${questions(features, true)}</div>
  </section>
  <section class="section wrap" id="tools">
    <div><h2>Browser tools <em>in development.</em></h2>
      <p>These features are newer than the v0.2.0 downloads. In a development build, open <strong>Menu → Browser tools</strong> or press <kbd>Ctrl</kbd> + <kbd>K</kbd> and type a tool name.</p>
      <a class="text-link" href="https://github.com/creatorkostas/SearchIt#browser-tools">Read the tools guide ${icon('right')}</a>
    </div>
    <div>${questions(browserTools, true)}</div>
  </section>
  <section class="section wrap" id="agents">
    <div><h2>Make every <em>token count.</em></h2>
      <p>Connect Codex or Claude Code through MCP. Your agent can search a page, follow a link and read a table in one call. Short replies tell it what changed after each action.</p>
      <p>Use <code>--read-only</code> to prevent actions like clicks and form submissions. Limit browsing to specific hosts with <code>--allow</code>.</p>
      <a class="text-link" href="#preview" id="showAgent">See the agent tab ${icon('up')}</a>
    </div>
    <div>
      <div class="clients" role="group" aria-label="Choose an MCP client">
        ${Object.keys(commands).map(name => `<button aria-pressed="false">${name}</button>`).join('')}
      </div>
      <p>Run in the folder containing <code>searchit.exe</code>, then restart the client.</p>
      <label class="fast-mode"><input type="checkbox" id="fast"> Use Fast mode for text tasks</label>
      <p class="fast-help">Skips images, media and web fonts. Leave it off for screenshots and video.</p>
      ${codePanel('mcp', 'agent setup')}
    </div>
  </section>
  <section class="section wrap" id="setup">
    <div><h2>Download for <em>Windows.</em></h2>
      <p>Use the <a href="https://github.com/creatorkostas/SearchIt/releases/latest/download/SearchIt-Setup.exe">Windows x64 installer</a> to add SearchIt to your Start menu, or get the <a href="https://github.com/creatorkostas/SearchIt/releases/latest/download/SearchIt-Windows-x64.zip">portable ZIP</a> to run it without installing.</p>
      <p>Both downloads use WebView2 by default and include the experimental Servo engine. Windows may show a warning because the files are unsigned.</p>
      <p><a href="https://github.com/creatorkostas/SearchIt/releases/latest">Release notes</a> · <a href="https://github.com/creatorkostas/SearchIt/releases/latest/download/SHA256SUMS.txt">SHA-256 checksums</a></p>
      <a class="text-link" href="#package" id="packageHelp">See installation steps ${icon('down')}</a>
    </div>
    <div>
      <h3>Build from source</h3>
      <p>Install Git, Rust stable for MSVC, Visual Studio C++ Build Tools, Node.js and the WebView2 Runtime. In PowerShell, run these commands from the folder where you want to keep SearchIt.</p>
      ${codePanel('build', 'build')}
      <p>These commands build the WebView2 version. To include Servo, follow the <a href="https://github.com/creatorkostas/SearchIt#servo-the-second-engine">Servo build instructions</a>.</p>
      <a class="text-link" href="https://github.com/creatorkostas/SearchIt">View SearchIt on GitHub ${icon('right')}</a>
    </div>
  </section>
  <section class="section wrap" id="faq">
    <h2>Common <em>questions.</em></h2>
    <div>${questions(faq)}</div>
  </section>`;
find('#faq details:last-child').id = 'package';
find('#packageHelp').addEventListener('click', () => {find('#package').open = true;});
find('#showSplit').addEventListener('click', () => selectView(1));
find('#showAgent').addEventListener('click', () => selectView(2));
find('#build').textContent = 'git clone https://github.com/creatorkostas/SearchIt.git\ncd SearchIt\n.\\scripts\\get-ubo.ps1\ncargo build --release --locked\n.\\target\\release\\searchit.exe';
const clients = document.querySelectorAll('.clients button');
function selectClient(choice) {
  clients.forEach(button => button.setAttribute('aria-pressed', button === choice));
  find('#mcp').textContent = '$exe = (Resolve-Path .\\searchit.exe).Path\n' + commands[choice.textContent] +
    (find('#fast').checked ? ' --fast' : '');
  resetCopy(find('[data-copy="mcp"]'));
}
clients.forEach(button => button.addEventListener('click', () => selectClient(button)));
find('#fast').addEventListener('change', () => selectClient(find('.clients [aria-pressed=true]')));
selectClient(clients[0]);
function resetCopy(button) {
  clearTimeout(button.timer);
  button.innerHTML = icon('copy') + ' Copy';
  button.closest('.snippet').querySelector('[role=status]').textContent = '';
}
document.querySelectorAll('[data-copy]').forEach(button => {
  button.addEventListener('click', async () => {
    const code = document.getElementById(button.dataset.copy);
    const status = button.closest('.snippet').querySelector('[role=status]');
    resetCopy(button);
    try {
      await navigator.clipboard.writeText(code.textContent);
      button.innerHTML = icon('check') + ' Copied';
      status.textContent = 'Commands copied';
    } catch {
      const selection = window.getSelection();
      selection.selectAllChildren(code);
      button.textContent = 'Press Ctrl + C';
      status.textContent = 'Text selected. Copy it with your keyboard or context menu.';
    }
    button.timer = setTimeout(() => resetCopy(button), 2400);
  });
});
document.querySelectorAll('[data-icon]').forEach(element => {
  element.outerHTML = icon(element.dataset.icon);
});
if (location.hash) {
  const target = document.getElementById(location.hash.slice(1));
  if (target?.tagName === 'DETAILS') target.open = true;
  target?.scrollIntoView();
}
