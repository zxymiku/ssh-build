---
version: alpha
name: SSH Build for Windows
description: A native desktop workspace for connections, terminals, and remote files.
colors:
  primary: "#B6C8FF"
  on-primary: "#16264C"
  primary-container: "#283C65"
  on-primary-container: "#E0E8FF"
  surface: "#10151E"
  surface-container: "#171F2D"
  surface-high: "#202B3C"
  on-surface: "#F2F5FC"
  on-surface-variant: "#B4BED1"
  divider: "#303B51"
  terminal: "#0C111A"
  on-terminal: "#DAEEE7"
  success: "#79DCC0"
  error: "#FFB4AE"
typography:
  heading: {fontFamily: Segoe UI, fontSize: 25px, fontWeight: 600}
  body: {fontFamily: Segoe UI, fontSize: 15px, fontWeight: 400}
  terminal: {fontFamily: Consolas, fontSize: 14px}
rounded:
  control: 10px
  panel: 14px
spacing:
  compact: 8px
  panel: 16px
  gutter: 20px
components:
  workspace: {backgroundColor: "{colors.surface}", textColor: "{colors.on-surface}", typography: "{typography.heading}"}
  panel: {backgroundColor: "{colors.surface-container}", textColor: "{colors.on-surface}", rounded: "{rounded.panel}"}
  button-primary: {backgroundColor: "{colors.primary}", textColor: "{colors.on-primary}", rounded: "{rounded.control}"}
  fields: {backgroundColor: "{colors.surface-high}", textColor: "{colors.on-surface}"}
  selection: {backgroundColor: "{colors.primary-container}", textColor: "{colors.on-primary-container}"}
  terminal: {backgroundColor: "{colors.terminal}", textColor: "{colors.on-terminal}", typography: "{typography.terminal}"}
  supporting-text: {backgroundColor: "{colors.surface-container}", textColor: "{colors.on-surface-variant}"}
  connected: {backgroundColor: "{colors.surface-container}", textColor: "{colors.success}"}
  error: {backgroundColor: "{colors.surface-container}", textColor: "{colors.error}"}
---

## Overview

Keep connection setup and saved hosts in a left panel. Give the active session the remaining window area. The same palette carries over to the [Android workspace](android/DESIGN.md).

## Colors

Use slate for the workspace and blue for the primary action, interactive focus and selection. Reserve near-black for terminal output. Status and errors use text in addition to color.

## Typography

Use Segoe UI for the desktop controls and Consolas for commands and output. Preserve SSH fingerprints verbatim so they can be checked against the server.

## Layout

Use 20 logical pixels around the workspace and 16 between panels. Give the SSH session a keyboard-focused terminal viewport with a visible remote cursor. File sessions use the same workspace for the current path, file list and transfer controls. Size the two columns with the window and scale metrics with the current monitor DPI.

## Shapes

Use softly rounded panels and buttons with clear keyboard focus. Keep native input and file controls.

## Components

The saved-connection list fills the connection form on selection. Show a single active session with a switcher and its status. Keep completion and favorite commands in the session toolbar. The favorites window filters by name and command and inserts the selected command into the active terminal without a Return key. The unused workspace shows how to start a connection. Display host trust confirmation before authentication.
