---
version: alpha
name: SSH Build
description: A native workstation for Linux remote sessions.
colors:
  primary: "#415F91"
  on-primary: "#FFFFFF"
  surface: "#F8F9FD"
  surface-container: "#EBEFF8"
  on-surface: "#182238"
  on-surface-variant: "#46536A"
  outline: "#626F86"
  terminal: "#101827"
  on-terminal: "#DCE7FC"
  error: "#9D291F"
typography:
  headline: {fontFamily: Segoe UI, fontSize: 24px, fontWeight: 600}
  body: {fontFamily: Segoe UI, fontSize: 14px, lineHeight: 1.45}
  terminal: {fontFamily: monospace, fontSize: 14px, lineHeight: 1.35}
rounded:
  field: 8px
  panel: 16px
  full: 999px
spacing:
  small: 8px
  medium: 16px
  large: 24px
  touch: 48px
components:
  workspace: {backgroundColor: "{colors.surface}", textColor: "{colors.on-surface}", typography: "{typography.headline}"}
  connection-panel: {backgroundColor: "{colors.surface-container}", textColor: "{colors.on-surface-variant}", rounded: "{rounded.panel}"}
  button-primary: {backgroundColor: "{colors.primary}", textColor: "{colors.on-primary}", typography: "{typography.body}", rounded: "{rounded.full}", height: "{spacing.touch}"}
  field: {backgroundColor: "{colors.surface}", textColor: "{colors.on-surface}", rounded: "{rounded.field}"}
  terminal: {backgroundColor: "{colors.terminal}", textColor: "{colors.on-terminal}", typography: "{typography.terminal}", rounded: "{rounded.panel}"}
  focus: {backgroundColor: "{colors.surface}", textColor: "{colors.outline}"}
  error: {backgroundColor: "{colors.surface}", textColor: "{colors.error}"}
---

## Overview

The desktop workspace puts connection setup next to the session. The current connection and its status remain visible during terminal use. [Android design tokens and layout](android/DESIGN.md) cover the Android client.

## Colors

Use blue for the primary connection action. The slate terminal surface separates remote output from local controls. Show connection state and errors in text as well as color.

## Typography

Use Segoe UI on Windows and Roboto on Android for controls and labels. Use Consolas and Android's system monospace family for terminal text. Keep the host key fingerprint selectable and preserve it verbatim.

## Layout

Use a 24-unit outer margin and a 16-unit gap between panels. Stack controls on narrow windows. Android controls have a minimum 48 dp touch target. The terminal takes the remaining space after connection controls.

## Shapes

Use outlined fields, softly rounded panels, and a pill-shaped primary button.

## Components

The connection panel contains host, port, user, and authentication controls, followed by one connect action. Show the terminal input only when useful. A first-contact dialog names the endpoint and displays its SHA-256 fingerprint. A changed key stops the connection before authentication.
