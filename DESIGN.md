---
name: SearchIt website
description: Scenic Desktop homepage for the SearchIt Windows browser.
colors:
  primary: "#103c3b"
  neutral-bg: "#f9fbf7"
  ink: "#102e37"
typography:
  display:
    fontFamily: "Geist, sans-serif"
    fontSize: "clamp(4rem, 6.45vw, 6rem)"
    fontWeight: 565
    lineHeight: 1.01
  body:
    fontFamily: "Geist, sans-serif"
    fontSize: "1rem"
    fontWeight: 400
    lineHeight: 1.5
rounded:
  snippet: "12px"
  window: "17px"
---

# Design System for the SearchIt website

## Overview
Scenic Desktop is the SearchIt homepage. An interactive travel example shows how Windows users and agents can work in the same browser.

## Colors
Scenic desktop uses dark teal over a painted sky. Preserve the desktop app’s teal and amber icon throughout.

## Typography
Geist carries body copy, navigation and headlines. Scenic uses Source Serif 4 italic for emphasis. Keep PowerShell commands in monospace.

## Layout
Center the introduction and actions above the screenshot gallery. At narrow widths, allow panning across enlarged screenshots, stack setup instructions and collapse site navigation.

## Elevation & Depth
Keep the strongest shadow under the browser window. Use rules to separate setup instructions and questions.

## Shapes
Scenic uses rounded controls.

## Components
Keep the workspace, split view and agent screenshots selectable with the gallery buttons and enlarged viewer arrows. Group client-specific commands with Fast mode and the copy control. Preserve visible keyboard focus, readable text and a fallback for clipboard denial.

## Do's and Don'ts
Keep the demo local. Use the README as the source for installation and MCP commands. Offer direct downloads only when real release assets are available.

The three screenshots are Windows captures of SearchIt running local travel pages in a separate profile. The agent view uses a live MCP connection. The meadow and lake artwork was generated for this site. The SVG is the project's existing icon. Font licenses are included alongside the local font files.
