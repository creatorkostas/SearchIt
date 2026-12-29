# SearchIt

<!-- impeccable:product-schema 1 -->

## Platform
Web. The project site introduces SearchIt for Windows.

## Stack
Static HTML, CSS and JavaScript for GitHub Pages.

## Users
Everyday Windows browser users and developers who automate browsing with AI agents have equal priority.

## Product Purpose
Help both groups understand how they can use the same Windows browser and get started with it.

## Capabilities and Constraints
SearchIt uses the installed WebView2 runtime. It supports workspaces, split view, ad and tracker blocking, local data import and an MCP server for Codex and Claude Code. Agent access can be limited to particular sites or read-only actions.

## Evidence on Hand
The Windows app screenshots use local travel pages with sample data. In one warmed debug profile, `node tests/desktop.mjs` measured 11 ms of JavaScript work across 100 synthetic tab selections. This excludes painting and navigation. The release executable completed all 10 local tasks in `tests/tasks.mjs` in 31 MCP calls. These measurements describe individual runs and can vary by machine and profile.

README.md describes features, installation and MCP configuration. The app icon is in assets/searchit.svg and the browser controls are in src/bar.html. Release availability is independent of the packaging scripts.
