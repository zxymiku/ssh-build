---
version: alpha
name: SSH Build for Android
description: A dark native workspace for finding a host, opening a session, and working remotely.
colors:
  primary: "#B6C8FF"
  on-primary: "#16264C"
  primary-container: "#283C65"
  on-primary-container: "#E0E8FF"
  surface: "#10151E"
  surface-container: "#171F2D"
  surface-high: "#202B3C"
  surface-feature: "#1B2943"
  on-surface: "#F2F5FC"
  on-surface-variant: "#B4BED1"
  outline: "#63718A"
  divider: "#303B51"
  terminal: "#0C111A"
  on-terminal: "#DAEEE7"
  success: "#79DCC0"
  error: "#FFB4AE"
typography:
  title: {fontFamily: Roboto, fontSize: 28px, fontWeight: 700}
  section: {fontFamily: Roboto, fontSize: 20px, fontWeight: 600}
  body: {fontFamily: Roboto, fontSize: 15px, lineHeight: 1.45}
  terminal: {fontFamily: monospace, fontSize: 14px, lineHeight: 1.4}
rounded:
  field: 12px
  card: 20px
  pill: 999px
spacing:
  compact: 8px
  normal: 12px
  gutter: 20px
  section: 24px
  touch: 48px
components:
  app: {backgroundColor: "{colors.surface}", textColor: "{colors.on-surface}"}
  connection-card: {backgroundColor: "{colors.surface-feature}", textColor: "{colors.on-surface}", rounded: "{rounded.card}"}
  primary-action: {backgroundColor: "{colors.primary}", textColor: "{colors.on-primary}", rounded: "{rounded.pill}", height: "{spacing.touch}"}
  selected-tab: {backgroundColor: "{colors.primary-container}", textColor: "{colors.on-primary-container}", rounded: "{rounded.pill}"}
  input: {backgroundColor: "{colors.surface-high}", textColor: "{colors.on-surface}", rounded: "{rounded.field}"}
  secondary-text: {backgroundColor: "{colors.surface-container}", textColor: "{colors.on-surface-variant}"}
  connected-status: {backgroundColor: "{colors.surface-container}", textColor: "{colors.success}"}
  error-status: {backgroundColor: "{colors.surface-container}", textColor: "{colors.error}"}
  terminal: {backgroundColor: "{colors.terminal}", textColor: "{colors.on-terminal}", typography: "{typography.terminal}"}
---

## Overview

Show saved connections next to the action for creating one. Give connection setup its own scrollable screen, then open the session workspace as soon as a connection starts.

## Colors

Keep the app chrome dark slate, with one blue primary action per surface. Use the near-black terminal color only for remote output. Connection state and errors have text labels in addition to color.

## Typography

Use system sans serif for controls and details, with a strong title and muted supporting text. Keep host names and paths readable with middle truncation only where editing is available. Use system monospace for terminal output. Display SSH fingerprints without changing their characters.

## Layout

Use 20 dp page gutters, 12 dp between related fields, and 24 dp between sections. Give connection controls a minimum 48 dp touch target. Center the connection list and editor on wider screens. Keep the command composer below the terminal and give scrollable output the available height above the keyboard.

## Components

The connection screen offers protocol, address, user, and authentication in that order. Keep the selected protocol and connection status visible in the session header. SSH sessions show the terminal and command composer. File sessions show the current path, file metadata, and transfer actions.
