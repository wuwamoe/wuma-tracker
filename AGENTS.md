# AGENTS.md

How code is written in this repo lives in the wuma-base workspace, not here:

- App (`src-tauri/`, `src/`, `installer/`, `scripts/`):
  `.agents/steering/wuma-tracker.md`
- Kernel driver (`driver/`): `.agents/steering/wuma-tracker-driver.md`

When this repo sits at `repos/wuma-tracker` inside wuma-base, those are
`../../.agents/steering/wuma-tracker.md` and
`../../.agents/steering/wuma-tracker-driver.md`. Read the matching one before
changing code.
